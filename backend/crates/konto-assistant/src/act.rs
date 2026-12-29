//! Runs an action of the catalogue. An entry there says what to call, and with
//! these keys what belongs around the call:
//! `check`: what the assistant must name correctly, compared with a record first;
//! `merge`: the record that fills in what was not given, because the address
//! replaces all of it; `vat`: which kind of VAT rate fits; `also`: more to read;
//! `special`: a rule of its own, below.

use reqwest::Method;
use serde_json::{Map, Value, json};

use crate::api::{Books, Done, SILENT};
use crate::catalogue::{Action, placeholders};
use crate::run::{same, text};
use crate::values::number;

/// Puts arguments into an address. They may not lead anywhere else.
pub fn fill(path: &str, given: &Value) -> Result<String, String> {
    let mut filled = path.to_string();
    for name in placeholders(path) {
        let value = text(&given[name]);
        if value.is_empty() || !value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
            return Err(format!("\"{name}\" has no valid value"));
        }
        filled = filled.replace(&format!("{{{name}}}"), &value);
    }
    Ok(filled)
}

/// What a record says at `place`: a field, a path with `/`, or two fields with a
/// space between them, such as the parts of a name.
fn at(record: &Value, place: &str) -> Value {
    let parts = place.split(' ').map(|part| record.pointer(&format!("/{part}")).cloned().unwrap_or_default());
    let mut found: Vec<Value> = parts.filter(|part| !part.is_null()).collect();
    match found.len() {
        0 => Value::Null,
        1 => found.remove(0),
        _ => json!(found.iter().map(text).collect::<Vec<_>>().join(" ")),
    }
}

/// The part of a record that an address accepts, in the types it wants.
fn fit(schema: &Value, value: &Value) -> Value {
    if value.is_null() {
        return Value::Null;
    }
    match (schema["type"].as_str(), value) {
        (Some("object"), Value::Object(all)) if schema["properties"].is_object() => all.iter()
            .filter_map(|(name, value)| Some((name.clone(), fit(schema["properties"].get(name)?, value))))
            .filter(|(_, value)| !value.is_null()).collect(),
        (Some("array"), Value::Array(all)) => all.iter().map(|item| fit(&schema["items"], item)).collect(),
        (Some("string"), Value::Number(_)) => json!(text(value)),
        (Some("number"), Value::String(text)) => text.parse::<f64>().map_or(Value::Null, |n| json!(n)),
        _ => value.clone(),
    }
}

/// The given arguments that belong to one part of the request.
fn part(schema: &Value, given: &Value) -> Map<String, Value> {
    let known = schema["properties"].as_object();
    let given = given.as_object().into_iter().flatten();
    given.filter(|(name, value)| !value.is_null() && known.is_some_and(|known| known.contains_key(*name)))
        .map(|(name, value)| (name.clone(), value.clone())).collect()
}

impl Books {
    pub async fn act(&self, action: &Action, given: &Value) -> Result<Done, String> {
        self.checked(action, given).await?;
        match action.entry["special"].as_str() {
            Some("match") => self.pays_exactly(given).await?,
            Some("document") if given["content_json"].is_null() => {
                let mut given = given.clone();
                given["content_json"] = self.document_text(&given).await?;
                return self.go(action, &given).await;
            }
            _ => {}
        }
        self.go(action, given).await
    }

    async fn go(&self, action: &Action, given: &Value) -> Result<Done, String> {
        let path = fill(&action.path, given)?;
        let mut body = part(&action.api["body"], given);
        if let Some(record) = action.entry["merge"].as_str() {
            let mut whole = self.current(action, record, given).await?;
            whole.append(&mut body);
            body = whole;
        }
        if let Some(wanted) = action.entry["vat"].as_str() {
            let lines = body.get("lines").and_then(Value::as_array).cloned().unwrap_or_else(|| vec![json!(body)]);
            self.check_vat(Some(&lines), wanted).await?;
        }
        let mut query = part(&action.api["query"], given);
        if action.api["query"]["properties"].get("per_page").is_some() {
            let rows = query.get("per_page").and_then(Value::as_u64).unwrap_or(25).clamp(1, 100);
            query.insert("per_page".into(), json!(rows));
        }
        let query: Vec<(&str, String)> = query.iter().map(|(name, value)| (name.as_str(), text(value))).collect();
        let mut request = self.start(action.method.clone(), &path).query(&query);
        if !action.api["body"].is_null() {
            request = request.json(&body);
        } else if action.method != Method::GET {
            request = request.json(&json!({}));
        }
        let answer = self.accepted(request.send().await.map_err(|_| SILENT)?).await?;
        let mut done = self.answer(action, given, answer).await?;
        for (name, more) in action.entry["also"].as_object().into_iter().flatten() {
            // Not everybody who may see a record may see all that belongs to it.
            if let Ok(found) = self.get(&fill(more.as_str().unwrap_or_default(), given)?, &[]).await {
                done.data[name.as_str()] = found;
            }
        }
        if action.kind == "read" {
            self.add_names(&mut done.data).await;
        }
        Ok(done)
    }

    /// A record, or the row of a list that the last part of the address names.
    async fn record(&self, action: &Action, path: &str, given: &Value) -> Result<Value, String> {
        let path = fill(path, given)?;
        let found = self.get(&path, &[]).await?;
        if !found.is_array() && !found["data"].is_array() {
            return Ok(found);
        }
        let rows = self.rows(&path, &[]).await?;
        let key = action.entry["row"].as_str().unwrap_or("id");
        let wanted = placeholders(&action.path).last().map(|name| text(&given[name])).unwrap_or_default();
        rows.iter().find(|row| text(&row[key]) == wanted).cloned()
            .ok_or_else(|| format!("Nothing was done: there is no \"{wanted}\"."))
    }

    async fn current(&self, action: &Action, path: &str, given: &Value) -> Result<Map<String, Value>, String> {
        let mut record = self.record(action, path, given).await?;
        // A repeating invoice keeps its content in one field.
        if let Value::Object(inner) = record["template_data"].take() {
            inner.into_iter().filter(|(name, _)| record[name.as_str()].is_null()).collect::<Vec<_>>()
                .into_iter().for_each(|(name, value)| record[name.as_str()] = value);
        }
        match fit(&action.api["body"], &record) {
            Value::Object(whole) => Ok(whole),
            _ => Err("Nothing was done: the record could not be read.".into()),
        }
    }

    /// What the assistant told the user must be what is in the books.
    async fn checked(&self, action: &Action, given: &Value) -> Result<(), String> {
        let check = &action.entry["check"];
        let Some(path) = check["read"].as_str() else { return Ok(()) };
        let record = self.record(action, path, given).await?;
        for (argument, place) in check["args"].as_object().into_iter().flatten() {
            let (named, actual) = (&given[argument.as_str()], at(&record, place.as_str().unwrap_or_default()));
            let amounts = number(named).is_some() && number(named) == number(&actual);
            if !amounts && !same(named, &actual) {
                return Err(format!("Nothing was done: \"{argument}\" is not what this record has in Konto. Read it again and ask the user."));
            }
        }
        Ok(())
    }

    /// The server books the whole invoice or bill, whatever the bank line says.
    async fn pays_exactly(&self, given: &Value) -> Result<(), String> {
        let wanted = &given["transaction_id"];
        let open = self.rows("/bank-transactions", &[("status", "unmatched".into())]).await?;
        let line = open.iter().find(|row| row["id"] == *wanted);
        let line = line.ok_or("Nothing was done: there is no unmatched bank line with this id.")?;
        let invoice = given["target_type"] == "invoice";
        let id = text(&given["target_id"]);
        let target = self.get(&if invoice { format!("/invoices/{id}") } else { format!("/expenses/{id}") }, &[]).await?;
        let paid = number(&line["amount"]).map(|amount| if invoice { amount } else { -amount });
        let total = number(&target["total"]);
        // Something was paid before.
        let started = invoice && number(&target["amount_remaining"]) != total;
        if paid.is_none() || paid != total || started {
            return Err("Nothing was done: the bank line and the total differ, and matching would book the full total. For a \
                        part payment of an invoice use record_invoice_payment.".into());
        }
        let list = self.rows("/currencies", &[]).await?;
        let id = &target["currency_id"];
        let own = list.iter().find(|c| if id.is_null() { c["is_primary"] == true } else { c["id"] == *id });
        if own.is_none_or(|currency| currency["code"] != line["currency"]) {
            return Err("Nothing was done: the bank line is in another currency. Record the payment with its actual_base_amount instead.".into());
        }
        Ok(())
    }

    /// The text of the template, else a title and the prices.
    async fn document_text(&self, given: &Value) -> Result<Value, String> {
        if let Some(id) = given["template_id"].as_str() {
            return Ok(self.get(&format!("/templates/{id}"), &[]).await?["content_json"].clone());
        }
        let row = |line: &Value| {
            let cell = |name: &str| line[name].as_str().unwrap_or_default().to_string();
            let numbers = (number(&line["quantity"]), number(&line["unit_price"]));
            let off = number(&line["discount_pct"]).unwrap_or_default() / rust_decimal::Decimal::from(100);
            let total = numbers.0.zip(numbers.1).map(|(count, price)| {
                let total = count * price;
                format!("{:.2}", (total - total * off).round_dp(2))
            });
            let discount = if line["discount_pct"].is_null() { "0".into() } else { cell("discount_pct") };
            json!([cell("description"), cell("quantity"), cell("unit"), cell("unit_price"), discount, total.unwrap_or_default()])
        };
        let rows: Vec<Value> = given["lines"].as_array().into_iter().flatten().map(row).collect();
        let look = json!({ "fontSize": null, "align": "left", "lineHeight": 1.5, "font": "system",
                           "keepWithNext": false, "locked": false, "pageBreakBefore": false });
        let mut blocks = vec![json!({ "id": "title", "type": "h1", "data": { "text": given["title"], "_html": "" }, "meta": look })];
        if !rows.is_empty() {
            // The headings the editor knows a price table by.
            let table = json!({ "mode": "invoice", "headers": ["Description", "Qty", "Unit", "Price", "Disc%", "Total"], "rows": rows });
            blocks.push(json!({ "id": "prices", "type": "table", "data": table, "meta": look }));
        }
        let page = json!({ "format": "a4", "orientation": "portrait", "headerHeight": 30, "footerHeight": 25,
                           "margins": { "top": 20, "right": 20, "bottom": 20, "left": 20 } });
        Ok(json!(json!({ "id": "document", "blocks": blocks, "pageSetup": page, "header": [], "footer": [] }).to_string()))
    }
}
