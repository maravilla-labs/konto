//! Carries out a tool call inside the app: checks who asks and which books are
//! meant, then uses the same interface as the screens, as the user who connected
//! the assistant. Their role therefore decides what works.

use konto_common::enums::UserRole;
use reqwest::Method;
use rust_decimal::Decimal;
use serde_json::{Value, json};

use super::api::{Books, Done, picture};
use super::channel::Call;
use super::values::{self, number};
use super::{hosted, pages, store, tools};
use crate::session::{self, State};
use crate::{cloud, commands, server};

/// Like `read_file`, but returns just the unchanged file. Not offered as a tool.
pub const ORIGINAL: &str = "original";

pub const NOT_CONNECTED: &str = "This assistant is not connected to Konto (any more). \
The user can connect it in Konto under Settings > Assistants.";

const NOT_THESE: &str = "This assistant is connected to Konto, but not for the books that are open now, so nothing \
was read or changed. The user can allow it in Konto under Settings > Assistants.";

const NOT_EMAILED: &str = "The email could not be sent: the mail server cannot be reached or refuses it. The invoice \
stays issued. The user can test the mail server in Konto under Settings > Email.";

pub fn failed(message: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": message }], "isError": true })
}

pub async fn call(mut call: Call) -> Value {
    tracing::info!("{} calls {}", call.kind, call.tool);
    let books = match admit(&mut call).await {
        Ok(books) => books,
        Err(e) => return failed(&e),
    };
    let done = match call.tool.as_str() {
        ORIGINAL => return books.original(&call.arguments).await.unwrap_or_else(|e| failed(&e)),
        "attach_file" => books.attach(&call.arguments, call.file).await,
        "import_bank_statement" => books.import_statement(&call.arguments, call.file).await,
        "list_files" => books.files(&call.arguments).await,
        "read_file" => books.read_file(&call.arguments).await,
        tool => books.run(tool, &call.arguments).await,
    };
    // Also after an error: part of it may have been done.
    if tools::find(&call.tool).is_none_or(|tool| !matches!(tool["kind"].as_str(), Some("read" | "show"))) {
        pages::changed();
    }
    done.map_or_else(|e| failed(&e), |done| books.present(&done))
}

async fn admit(call: &mut Call) -> Result<Books, String> {
    let (_, dir) = server::context()?;
    let (State::Running(running), Some(dek)) = (session::state(), session::unlocked_dek()) else {
        return Err("Konto is open but locked or still starting. Ask the user to unlock it, then try again.".into());
    };
    let entry = store::check(dir, &dek, &call.kind, &call.secret).ok_or(NOT_CONNECTED)?;
    let name = if call.tool == ORIGINAL { "read_file" } else { &call.tool };
    let tool = tools::find(name).ok_or("Unknown tool")?;
    tools::check(tool, &call.arguments)?;
    values::clean(&mut call.arguments)?;
    let http = reqwest::Client::builder().no_proxy().build().map_err(|e| e.to_string())?;
    // Always the books the user looks at, and only if allowed for those.
    let shown = cloud::shown();
    let allowed = entry.person(shown.as_deref()).ok_or(NOT_THESE)?;
    let mut books = if shown.is_some() {
        let hosted = hosted::on_screen(&http).await?;
        // Switched meanwhile, or somebody else has signed in.
        if shown.as_ref() != Some(&hosted.handle) || hosted.person.id != allowed.id {
            return Err(NOT_THESE.into());
        }
        let (base, token, user) = (hosted.base, hosted.token, hosted.person.name);
        Books { http, base, token, user, company: String::new(), place: "in Maravilla Cloud" }
    } else if cloud::moved(dir) {
        return Err("The books on this computer were copied to Maravilla Cloud and rest here, so nothing was read \
                    or changed. The user can switch to Maravilla Cloud in Konto.".into());
    } else {
        // The server looks up the role itself and ignores the one given here.
        let token = running.jwt.create_access_token(&allowed.id, "", UserRole::Auditor);
        let (base, token) = (format!("http://127.0.0.1:{}/api/v1", commands::local_port()), token.map_err(|e| e.to_string())?);
        Books { http, base, token, user: allowed.name, company: String::new(), place: "on this computer" }
    };
    let company = books.get("/setup/branding", &[]).await?;
    books.company = ["trade_name", "legal_name", "company_name"].iter()
        .find_map(|key| company[key].as_str().filter(|name| !name.is_empty()))
        .unwrap_or("unnamed company").to_string();
    Ok(books)
}

pub fn text(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), str::to_string)
}

/// The given arguments as part of an address.
fn query<'a>(arguments: &Value, names: &[&'a str]) -> Vec<(&'a str, String)> {
    names.iter().filter(|name| !arguments[**name].is_null()).map(|name| (*name, text(&arguments[*name]))).collect()
}

pub fn same(a: &Value, b: &Value) -> bool {
    let plain = |v: &Value| text(v).trim().to_lowercase();
    !plain(a).is_empty() && !a.is_null() && plain(a) == plain(b)
}

pub fn without(arguments: &Value, names: &[&str]) -> Value {
    let mut body = arguments.clone();
    if let Some(body) = body.as_object_mut() {
        names.iter().for_each(|name| drop(body.remove(*name)));
    }
    body
}

impl Books {
    async fn run(&self, tool: &str, given: &Value) -> Result<Done, String> {
        let id = |name: &str| text(&given[name]);
        let page = |names: &[&'static str]| {
            let mut all = query(given, names);
            all.push(("per_page", "25".into()));
            all
        };
        let mut parts = vec![];
        let data = match tool {
            "company_overview" => {
                let year = given["year"].as_u64().map(|y| y.to_string());
                let year = year.unwrap_or_else(|| chrono::Local::now().format("%Y").to_string());
                let years = self.get("/fiscal-years", &[]).await?;
                let overview = self.get("/dashboard/overview", &[("year", year)]).await?;
                json!({ "company": self.company, "user": self.user, "today": chrono::Local::now().date_naive(),
                        "fiscal_years": years, "overview": overview })
            }
            "find_contacts" => self.get("/contacts", &page(&["search", "page"])).await?,
            "find_projects" => self.get("/projects", &page(&["search", "page"])).await?,
            "project_budget" => {
                let path = format!("/projects/{}", id("project_id"));
                json!({ "project": self.get(&path, &[]).await?,
                        "summary": self.get(&format!("{path}/summary"), &[]).await?,
                        "budget": self.get(&format!("{path}/budget-analytics"), &[]).await? })
            }
            "find_invoices" => {
                let names = ["status", "contact_id", "project_id", "search", "page"];
                self.with_names(self.get("/invoices", &page(&names)).await?).await
            }
            "get_invoice" => self.invoice(&id("invoice_id")).await?,
            "preview_invoice" => {
                let invoice = self.invoice(&id("invoice_id")).await?;
                let mut preview = self.get(&format!("/invoices/{}/preview", id("invoice_id")), &[]).await?;
                if let Value::Array(pages) = preview["pages"].take() {
                    parts = pages.iter().map(|page| picture("image/png", page)).collect();
                }
                json!({ "status": invoice["status"], "invoice_number": invoice["invoice_number"],
                        "recipient": invoice["contact_name"], "email": invoice["contact_email"],
                        "total": invoice["total"], "pages": preview["page_count"], "pages_shown": parts.len() })
            }
            "report" => {
                let (path, names): (_, &[&str]) = match given["report"].as_str().unwrap_or_default() {
                    "trial_balance" => ("trial-balance", &["as_of"]),
                    "balance_sheet" => ("balance-sheet", &["as_of"]),
                    "profit_loss" => ("profit-loss", &["from_date", "to_date"]),
                    "vat" => ("vat", &["from_date", "to_date"]),
                    "cash_flow" => ("cash-flow", &["from_date", "to_date"]),
                    "receivables" => ("ar-aging", &[]),
                    _ => ("ap-aging", &[]),
                };
                if names.len() == 2 && names.iter().any(|name| given[*name].is_null()) {
                    return Err("This report needs from_date and to_date.".into());
                }
                self.get(&format!("/reports/{path}"), &query(given, names)).await?
            }
            "find_accounts" => {
                let accounts = self.get("/accounts", &[]).await?;
                let wanted = given["search"].as_str().unwrap_or_default().to_lowercase();
                let list = accounts.as_array().or(accounts["data"].as_array()).cloned().unwrap_or_default();
                list.into_iter().filter(|a| {
                    format!("{} {}", text(&a["number"]), text(&a["name"])).to_lowercase().contains(&wanted)
                }).collect()
            }
            "account_ledger" => {
                let path = format!("/reports/ledger/{}", id("account_id"));
                self.get(&path, &query(given, &["from_date", "to_date"])).await?
            }
            "booking_options" => json!({
                "vat_rates": self.get("/vat-rates", &[]).await?,
                "currencies": self.get("/currencies", &[]).await?,
                "bank_accounts": self.get("/bank-accounts", &[]).await?,
                "expense_categories": self.get("/expense-categories", &[]).await?,
            }),
            "find_expenses" => self.get("/expenses", &page(&["status", "contact_id", "date_from", "date_to", "page"])).await?,
            "create_contact" => self.post("/contacts", given.clone()).await?,
            "create_invoice_draft" => self.post("/invoices", self.invoice_body(given).await?).await?,
            "update_invoice_draft" => {
                let path = format!("/invoices/{}", id("invoice_id"));
                self.request(Method::PUT, &path, &[], Some(self.invoice_body(given).await?)).await?
            }
            "create_expense_draft" => {
                self.check_vat(Some(&vec![given.clone()]), "input").await?;
                self.post("/expenses", given.clone()).await?
            }
            "create_journal_draft" => self.post("/journal", given.clone()).await?,
            "issue_invoice" => {
                let invoice = self.expect(given, "recipient", "contact_name").await?;
                self.expect_total(given, &invoice["total"])?;
                self.post(&format!("/invoices/{}/send", id("invoice_id")), json!({})).await?
            }
            "email_invoice" => {
                let invoice = self.expect(given, "to", "contact_email").await?;
                self.expect_total(given, &invoice["total"])?;
                let sent = self.post(&format!("/invoices/{}/email", id("invoice_id")), json!({})).await;
                // The server keeps the reason to itself.
                sent.map_err(|e| if e.contains("(500)") { NOT_EMAILED.to_string() } else { e })?;
                json!({ "emailed_to": invoice["contact_email"], "invoice_number": invoice["invoice_number"],
                        "total": invoice["total"], "attached": invoice["files_sent_by_email"] })
            }
            "record_invoice_payment" => {
                let invoice = self.expect(given, "payer", "contact_name").await?;
                values::payable(&given["amount"], &invoice["amount_remaining"])?;
                let body = without(given, &["invoice_id", "payer"]);
                self.post(&format!("/invoices/{}/payments", id("invoice_id")), body).await?
            }
            "post_journal_entry" => {
                let path = format!("/journal/{}", id("entry_id"));
                let entry = self.get(&path, &[]).await?;
                let lines = entry["lines"].as_array().into_iter().flatten();
                // One line that cannot be read makes the total unknown.
                let debits: Option<Decimal> = lines.map(|line| number(&line["debit_amount"])).sum();
                self.expect_total(given, &json!(debits.map(|sum| sum.to_string())))?;
                self.post(&format!("{path}/post"), json!({})).await?
            }
            "open_in_konto" => json!({ "shown": pages::show(&id("page"), given["id"].as_str())? }),
            _ => return Err("Unknown tool".into()),
        };
        Ok(Done { data, parts })
    }
}

#[cfg(test)]
mod tests {
    use super::super::api::compact;
    use super::*;

    #[test]
    fn compares_what_people_mean() {
        assert!(same(&json!(" Ada@Example.com"), &json!("ada@example.com")));
        assert!(!same(&json!(""), &json!("")) && !same(&Value::Null, &Value::Null));
        assert_eq!(compact(json!({ "a": null, "b": [{ "c": null, "d": 1 }] })), json!({ "b": [{ "d": 1 }] }));
    }
}
