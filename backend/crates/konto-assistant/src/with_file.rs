//! Records that are created together with their receipt. The record comes first;
//! if the file fails then, the answer says that the record is there.

use serde_json::{Value, json};

use crate::api::{Books, Done};
use crate::file::File;
use crate::run::{text, without};
use crate::values::number;

const OF_FILE: [&str; 4] = ["path", "content_base64", "file_name", "another_one"];

impl Books {
    pub async fn create_expense(&self, given: &Value, file: Option<File>) -> Result<Done, String> {
        self.check_vat(Some(&vec![given.clone()]), "input").await?;
        if given["another_one"] != true {
            self.is_new(given).await?;
        }
        let mut body = without(given, &OF_FILE);
        body["amount_includes_vat"] = json!(true);
        let expense = self.post("/expenses", body).await?;
        let path = format!("/expenses/{}/receipts", text(&expense["id"]));
        Ok(self.with_file(expense, &path, "expense", file).await)
    }

    pub async fn create_entry(&self, given: &Value, file: Option<File>) -> Result<Done, String> {
        self.check_journal_vat(given).await?;
        let created = self.post("/journal", without(given, &OF_FILE)).await?;
        let path = format!("/journal/{}/attachments", text(&created["entry"]["id"]));
        Ok(self.with_file(created, &path, "journal_entry", file).await)
    }

    async fn with_file(&self, mut data: Value, path: &str, target: &str, file: Option<File>) -> Done {
        if let Some(file) = file {
            data["file"] = match self.send_file(path, &file, false, false).await {
                Ok(added) => json!({ "attached": file.from, "file_id": added["id"], "file_name": added["file_name"] }),
                Err(e) => json!({ "not_attached": e, "next": format!(
                    "The {target} above has been created. Do not create it again; add the file with attach_file, target {target}.") }),
            };
        }
        Done { data, ..Done::default() }
    }

    /// Whoever sends the same receipt again gets no second expense.
    async fn is_new(&self, given: &Value) -> Result<(), String> {
        let day = text(&given["expense_date"]);
        let same_day = self.rows("/expenses", &[("date_from", day.clone()), ("date_to", day)]).await?;
        let twin = same_day.iter().find(|expense| {
            expense["status"] != "cancelled" && number(&expense["total"]) == number(&given["amount"])
                && expense["currency_id"] == given["currency_id"]
                && (expense["contact_id"].is_null() || given["contact_id"].is_null() || expense["contact_id"] == given["contact_id"])
        });
        match twin {
            None => Ok(()),
            Some(twin) => Err(format!(
                "Nothing was done: Konto already has an expense of this date and total, {} {} (expense_id {}). Show it to the user. \
                 If its receipt is missing, use attach_file. If this is another purchase, call again with another_one true.",
                text(&twin["expense_number"]), twin["description"], text(&twin["id"]))),
        }
    }
}
