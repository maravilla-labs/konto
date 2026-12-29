//! Carries out a tool call inside the app: checks who asks and which books are
//! meant, then uses the same interface as the screens, as the user who connected
//! the assistant. Their role therefore decides what works.

use konto_common::enums::UserRole;
use reqwest::Method;
use rust_decimal::Decimal;
use serde_json::{Value, json};

use super::api::{Books, Done, picture};
use super::channel::Call;
use super::{pages, store, tools};
use crate::session::{self, State};
use crate::{cloud, commands, server};

/// Like `read_file`, but returns just the unchanged file. Not offered as a tool.
pub const ORIGINAL: &str = "original";

pub const NOT_CONNECTED: &str = "This assistant is not connected to Konto (any more). \
The user can connect it in Konto under Settings > Assistants.";

pub fn failed(message: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": message }], "isError": true })
}

pub async fn call(call: Call) -> Value {
    tracing::info!("{} calls {}", call.kind, call.tool);
    let books = match admit(&call).await {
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
    done.map_or_else(|e| failed(&e), |done| books.present(&done))
}

async fn admit(call: &Call) -> Result<Books, String> {
    let (_, dir) = server::context()?;
    let (State::Running(running), Some(dek)) = (session::state(), session::unlocked_dek()) else {
        return Err("Konto is open but locked or still starting. Ask the user to unlock it, then try again.".into());
    };
    let entry = store::check(dir, &dek, &call.kind, &call.secret).ok_or(NOT_CONNECTED)?;
    // An assistant must not work on other books than those the user looks at.
    if cloud::shows_hosted() || cloud::moved(dir) {
        return Err("Konto shows books in Maravilla Cloud. Assistants work only with the books on this computer, \
                    so nothing was read or changed. The user can switch to them in Konto.".into());
    }
    let name = if call.tool == ORIGINAL { "read_file" } else { &call.tool };
    let tool = tools::find(name).ok_or("Unknown tool")?;
    tools::check(tool, &call.arguments)?;
    // The server looks up the role itself and ignores the one given here.
    let token = running.jwt.create_access_token(&entry.user_id, "", UserRole::Auditor);
    let mut books = Books {
        http: reqwest::Client::builder().no_proxy().build().map_err(|e| e.to_string())?,
        base: format!("http://127.0.0.1:{}/api/v1", commands::local_port()),
        token: token.map_err(|e| e.to_string())?,
        user: entry.user_name,
        company: String::new(),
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

fn amount(value: &Value) -> Option<Decimal> {
    text(value).trim().replace(['\'', '’', ' '], "").parse().ok()
}

fn same(a: &Value, b: &Value) -> bool {
    let plain = |v: &Value| text(v).trim().to_lowercase();
    !plain(a).is_empty() && !a.is_null() && plain(a) == plain(b)
}

fn without(arguments: &Value, names: &[&str]) -> Value {
    let mut body = arguments.clone();
    if let Some(body) = body.as_object_mut() {
        names.iter().for_each(|name| drop(body.remove(*name)));
    }
    body
}

impl Books {
    /// With the recipient's email address, which is where Konto sends it.
    async fn invoice(&self, id: &str) -> Result<Value, String> {
        let mut invoice = self.get(&format!("/invoices/{id}"), &[]).await?;
        let contact = self.get(&format!("/contacts/{}", text(&invoice["contact_id"])), &[]).await?;
        invoice["contact_email"] = contact["email"].clone();
        if let Some(number) = invoice["invoice_number"].as_str() {
            invoice["files_sent_by_email"] = json!([format!("{number}.pdf")]);
        }
        Ok(invoice)
    }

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
            "find_invoices" => self.get("/invoices", &page(&["status", "contact_id", "project_id", "search", "page"])).await?,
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
            "create_invoice_draft" => self.post("/invoices", without(given, &["invoice_id"])).await?,
            "update_invoice_draft" => {
                let path = format!("/invoices/{}", id("invoice_id"));
                self.request(Method::PUT, &path, &[], Some(without(given, &["invoice_id"]))).await?
            }
            "create_expense_draft" => self.post("/expenses", given.clone()).await?,
            "create_journal_draft" => self.post("/journal", given.clone()).await?,
            "issue_invoice" => {
                let invoice = self.expect(given, "recipient", "contact_name").await?;
                self.expect_total(given, &invoice["total"])?;
                self.post(&format!("/invoices/{}/send", id("invoice_id")), json!({})).await?
            }
            "email_invoice" => {
                let invoice = self.expect(given, "to", "contact_email").await?;
                self.expect_total(given, &invoice["total"])?;
                self.post(&format!("/invoices/{}/email", id("invoice_id")), json!({})).await?;
                json!({ "emailed_to": invoice["contact_email"], "invoice_number": invoice["invoice_number"],
                        "total": invoice["total"], "attached": invoice["files_sent_by_email"] })
            }
            "record_invoice_payment" => {
                self.expect(given, "payer", "contact_name").await?;
                let body = without(given, &["invoice_id", "payer"]);
                self.post(&format!("/invoices/{}/payments", id("invoice_id")), body).await?
            }
            "post_journal_entry" => {
                let path = format!("/journal/{}", id("entry_id"));
                let entry = self.get(&path, &[]).await?;
                let debits = entry["lines"].as_array().into_iter().flatten().filter_map(|l| amount(&l["debit_amount"]));
                self.expect_total(given, &json!(debits.sum::<Decimal>().to_string()))?;
                self.post(&format!("{path}/post"), json!({})).await?
            }
            "open_in_konto" => json!({ "shown": pages::show(&id("page"), given["id"].as_str())? }),
            _ => return Err("Unknown tool".into()),
        };
        Ok(Done { data, parts })
    }

    /// What the assistant told the user must be what is in the books.
    async fn expect(&self, given: &Value, argument: &str, field: &str) -> Result<Value, String> {
        let invoice = self.invoice(&text(&given["invoice_id"])).await?;
        if invoice[field].as_str().is_none_or(str::is_empty) {
            return Err("Nothing was done: the customer has no such entry in Konto (name or email address).".into());
        }
        if !same(&given[argument], &invoice[field]) {
            return Err(format!("Nothing was done: \"{argument}\" is not what this invoice has in Konto. Read it again and ask the user."));
        }
        Ok(invoice)
    }

    fn expect_total(&self, given: &Value, actual: &Value) -> Result<(), String> {
        let named = amount(&given["total"]);
        if named.is_none() || named != amount(actual) {
            return Err("Nothing was done: the total is not the one in Konto. Read it again and ask the user.".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::api::compact;
    use super::*;

    #[test]
    fn compares_what_people_mean() {
        assert_eq!(amount(&json!("1'081.00")), amount(&json!("1081")));
        assert_eq!(amount(&json!(10.5)), amount(&json!("10.50")));
        assert_ne!(amount(&json!("1081.05")), amount(&json!("1081")));
        assert!(same(&json!(" Ada@Example.com"), &json!("ada@example.com")));
        assert!(!same(&json!(""), &json!("")) && !same(&Value::Null, &Value::Null));
        assert_eq!(compact(json!({ "a": null, "b": [{ "c": null, "d": 1 }] })), json!({ "b": [{ "d": 1 }] }));
    }
}
