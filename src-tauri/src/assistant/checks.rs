//! What is looked up before an assistant's request goes to the server.

use serde_json::{Value, json};

use super::api::Books;
use super::run::{same, text, without};
use super::values::number;

impl Books {
    /// With the recipient's email address, which is where Konto sends it.
    pub async fn invoice(&self, id: &str) -> Result<Value, String> {
        let mut invoice = self.get(&format!("/invoices/{id}"), &[]).await?;
        let contact = self.get(&format!("/contacts/{}", text(&invoice["contact_id"])), &[]).await?;
        invoice["contact_email"] = contact["email"].clone();
        if let Some(number) = invoice["invoice_number"].as_str() {
            invoice["files_sent_by_email"] = json!([format!("{number}.pdf")]);
        }
        Ok(invoice)
    }

    /// Rates for sales and purchases look alike; the wrong one spoils the VAT report.
    pub async fn check_vat(&self, lines: Option<&Vec<Value>>, wanted: &str) -> Result<(), String> {
        let rates = self.get("/vat-rates", &[]).await?;
        let rates = rates.as_array().or(rates["data"].as_array()).cloned().unwrap_or_default();
        for id in lines.into_iter().flatten().map(|line| &line["vat_rate_id"]).filter(|id| !id.is_null()) {
            if !rates.iter().any(|rate| rate["id"] == *id && rate["vat_type"] == wanted) {
                return Err(format!("Nothing was done: {} is no VAT rate with vat_type {wanted}. See booking_options.", text(id)));
            }
        }
        Ok(())
    }

    pub async fn invoice_body(&self, given: &Value) -> Result<Value, String> {
        self.check_vat(given["lines"].as_array(), "output").await?;
        let mut body = without(given, &["invoice_id"]);
        if body["currency_id"].is_null() {
            body["currency_id"] = self.own_currency().await?;
        }
        Ok(body)
    }

    /// Without a currency, a payment into any account would count as foreign.
    async fn own_currency(&self) -> Result<Value, String> {
        let all = self.get("/currencies", &[]).await?;
        let own = all.as_array().into_iter().flatten().find(|currency| currency["is_primary"] == true);
        Ok(own.map_or(Value::Null, |currency| currency["id"].clone()))
    }

    /// The list has only ids of the customers.
    pub async fn with_names(&self, mut list: Value) -> Value {
        let mut names = std::collections::HashMap::new();
        for invoice in list["data"].as_array_mut().into_iter().flatten() {
            let id = text(&invoice["contact_id"]);
            if !names.contains_key(&id) {
                let contact = self.get(&format!("/contacts/{id}"), &[]).await.unwrap_or_default();
                names.insert(id.clone(), contact["name1"].clone());
            }
            invoice["contact_name"] = names[&id].clone();
        }
        list
    }

    /// What the assistant told the user must be what is in the books.
    pub async fn expect(&self, given: &Value, argument: &str, field: &str) -> Result<Value, String> {
        let invoice = self.invoice(&text(&given["invoice_id"])).await?;
        if invoice[field].as_str().is_none_or(str::is_empty) {
            return Err("Nothing was done: the customer has no such entry in Konto (name or email address).".into());
        }
        if !same(&given[argument], &invoice[field]) {
            return Err(format!("Nothing was done: \"{argument}\" is not what this invoice has in Konto. Read it again and ask the user."));
        }
        Ok(invoice)
    }

    pub fn expect_total(&self, given: &Value, actual: &Value) -> Result<(), String> {
        let named = number(&given["total"]);
        if named.is_none() || named != number(actual) {
            return Err("Nothing was done: the total is not the one in Konto. Read it again and ask the user.".into());
        }
        Ok(())
    }
}
