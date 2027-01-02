//! Carries out a tool call: checks it, then uses the same interface as the
//! screens, as the user the assistant works for. Their role therefore decides
//! what works.

use reqwest::Method;
use rust_decimal::Decimal;
use serde_json::{Value, json};

use super::answer::paged;
use super::api::{Books, Done, picture};
use super::catalogue::{self, Action};
use super::file::File;
use super::tools;
use super::values::{self, number};
use super::{act, arguments};

/// Like `read_file`, but returns just the unchanged file. Not offered as a tool.
pub const ORIGINAL: &str = "original";

const NOT_EMAILED: &str = "The email could not be sent: the mail server cannot be reached or refuses it. The invoice \
stays issued. The user can test the mail server in Konto under Settings > Email.";

pub fn failed(message: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": message }], "isError": true })
}

/// Whether a call of `tool` may change something, even if it ends in an error.
pub fn changes(tool: &str) -> bool {
    let only_reads = |tool: &Value| tool["annotations"]["readOnlyHint"] == true;
    !matches!(tool, ORIGINAL | "open_in_konto") && !tools::find(tool).is_some_and(only_reads)
}

/// The tools that run actions of the catalogue, by what these may do.
fn runs_actions(tool: &str) -> bool {
    matches!(tool, "read_action" | "add_action" | "change_action" | "final_action")
}

/// The action asked for, if this tool may run it: what a tool says about itself
/// must be true for everything it runs.
fn chosen(tool: &str, arguments: &Value) -> Result<&'static Action, String> {
    let name = arguments["action"].as_str().unwrap_or_default();
    let instead = |tool: &str| format!("Nothing was done: use the tool {tool} for \"{name}\".");
    match catalogue::action(name) {
        Some(action) if action.runner() == tool => Ok(action),
        Some(action) => Err(instead(action.runner())),
        None if tools::find(name).is_some() => Err(instead(name)),
        None => Err(format!("Nothing was done: there is no action \"{name}\". Look for it with find_actions.")),
    }
}

/// Checks the arguments and turns amounts and dates into plain values.
pub fn prepare(tool: &str, arguments: &mut Value) -> Result<(), String> {
    if tool == ORIGINAL && let Some(action) = arguments["target"].as_str().and_then(catalogue::file) {
        return act::fill(&action.path, &catalogue::ids(Some(action), &text(&arguments["file_id"]))).map(drop);
    }
    let name = if tool == ORIGINAL { "read_file" } else { tool };
    let schema = &tools::find(name).ok_or("Unknown tool")?["inputSchema"];
    if runs_actions(tool) {
        // Some assistants write an object inside an object as text.
        if let Some(inner) = arguments["arguments"].as_str().and_then(|text| serde_json::from_str(text).ok()) {
            arguments["arguments"] = inner;
        }
        if arguments["arguments"].is_null() && arguments.is_object() {
            arguments["arguments"] = json!({});
        }
        arguments::check(schema, arguments)?;
        let action = chosen(tool, arguments)?;
        arguments::check(&action.input, &arguments["arguments"])
            .map_err(|e| format!("Nothing was done: {e}. find_actions with action \"{}\" shows its arguments.", action.name))?;
        return values::clean(&action.input, &mut arguments["arguments"]);
    }
    arguments::check(schema, arguments)?;
    values::clean(schema, arguments)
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
    /// Looks up whose books these are, which every answer names.
    pub async fn named(mut self) -> Result<Self, String> {
        let company = self.get("/setup/branding", &[]).await?;
        self.company = ["trade_name", "legal_name", "company_name"].iter()
            .find_map(|key| company[key].as_str().filter(|name| !name.is_empty()))
            .unwrap_or("unnamed company").to_string();
        Ok(self)
    }

    /// The arguments must have gone through [`prepare`].
    pub async fn call(&self, tool: &str, arguments: &Value, file: Option<File>) -> Value {
        let done = match tool {
            ORIGINAL => return self.original(arguments).await.unwrap_or_else(|e| failed(&e)),
            "attach_file" => self.attach(arguments, file).await,
            "import_bank_statement" => self.import_statement(arguments, file).await,
            "upload_picture" => self.picture(arguments, file).await,
            "create_expense_draft" => self.create_expense(arguments, file).await,
            "create_journal_draft" => self.create_entry(arguments, file).await,
            "list_files" => self.files(arguments).await,
            "read_file" => self.read_file(arguments).await,
            tool if runs_actions(tool) => match chosen(tool, arguments) {
                Ok(action) => self.act(action, &arguments["arguments"]).await,
                Err(e) => Err(e),
            },
            tool => match catalogue::action(tool).filter(|action| action.is_tool()) {
                Some(action) => self.act(action, arguments).await,
                None => self.run(tool, arguments).await,
            },
        };
        let done = match done {
            Ok(mut done) => {
                if changes(tool) {
                    self.vat_notice(&mut done.data).await;
                }
                Ok(done)
            }
            error => error,
        };
        done.map_or_else(|e| failed(&e), |done| self.present(&done))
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
                let me = self.get("/auth/me", &[]).await?;
                // An employee sees only their own time and expenses.
                let years = self.get("/fiscal-years", &[]).await.unwrap_or_default();
                let overview = self.get("/dashboard/overview", &[("year", year)]).await.unwrap_or_default();
                json!({ "company": self.company, "user": self.user, "user_id": me["id"], "role": me["role"],
                        "today": chrono::Local::now().date_naive(), "fiscal_years": years, "overview": overview })
            }
            "find_actions" => catalogue::find_actions(given)?,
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
                let wanted = given["search"].as_str().unwrap_or_default().to_lowercase();
                let list = self.rows("/accounts", &[]).await?;
                list.into_iter().filter(|a| {
                    format!("{} {}", text(&a["number"]), text(&a["name"])).to_lowercase().contains(&wanted)
                }).collect()
            }
            "account_ledger" => {
                let path = format!("/reports/ledger/{}", id("account_id"));
                match self.get(&path, &query(given, &["from_date", "to_date"])).await? {
                    Value::Array(rows) => paged(rows, given["page"].as_u64().unwrap_or(1)),
                    other => other,
                }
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
            "issue_invoice" => {
                let invoice = self.expect(given, "recipient", "contact_name").await?;
                self.expect_total(given, &invoice["total"])?;
                let body = match &given["exchange_rate"] {
                    Value::Null => json!({}),
                    rate => json!({ "exchange_rate": rate }),
                };
                self.post(&format!("/invoices/{}/send", id("invoice_id")), body).await?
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
            "send_test_email" => {
                let body = without(given, &["invoice_id"]);
                let sent = self.post(&format!("/invoices/{}/test-email", id("invoice_id")), body).await;
                sent.map_err(|e| if e.contains("(500)") { NOT_EMAILED.to_string() } else { e })?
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
            "open_in_konto" => {
                let page = id("page");
                let single = given["id"].as_str().filter(|_| !matches!(page.as_str(), "dashboard" | "reports" | "banking"));
                self.desk.show(single.map_or_else(|| format!("/{page}"), |id| format!("/{page}/{id}")))?
            }
            _ => return Err("Unknown tool".into()),
        };
        let mut done = Done { data, parts };
        if matches!(tool, "find_projects" | "find_expenses") {
            self.add_names(&mut done.data).await;
        }
        Ok(done)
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
