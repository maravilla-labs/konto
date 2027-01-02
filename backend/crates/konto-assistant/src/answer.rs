//! How the answer to an action looks: long lists in pages, names beside ids,
//! files to look at.

use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

use crate::api::{Books, Done, SILENT};
use crate::attachments::Original;
use crate::catalogue::{Action, placeholders};
use crate::run::text;
use crate::tools::FILES;

/// Rows of a list the server gives in one piece.
const ROWS: usize = 100;
/// Most customers or projects looked up for one answer.
const LOOKUPS: usize = 40;
/// Ids whose records are listed in one piece: field, address, what to call it.
const LISTED: [(&str, &str); 7] = [
    ("activity_type_id", "/activity-types"),
    ("vat_rate_id", "/vat-rates"),
    ("currency_id", "/currencies"),
    ("category_id", "/expense-categories"),
    ("account_id", "/accounts"),
    ("bank_account_id", "/bank-accounts"),
    ("rate_function_id", "/rate-functions"),
];
const SINGLE: [(&str, &str); 2] = [("contact_id", "/contacts"), ("project_id", "/projects")];

/// `contact_id` as `contact_name`.
fn beside(field: &str) -> String {
    format!("{}_name", field.trim_end_matches("_id"))
}

fn name(record: &Value) -> Value {
    let plain = ["name1", "name", "code"].iter().map(|key| &record[*key]).find(|name| name.is_string());
    match (plain, record["number"].as_i64()) {
        (Some(name), Some(number)) => json!(format!("{number} {}", text(name))),
        (Some(name), None) => name.clone(),
        _ => Value::Null,
    }
}

/// Calls `visit` for every object inside.
fn each(value: &mut Value, visit: &mut impl FnMut(&mut Map<String, Value>)) {
    match value {
        Value::Array(all) => all.iter_mut().for_each(|one| each(one, visit)),
        Value::Object(all) => {
            visit(all);
            all.values_mut().for_each(|one| each(one, visit));
        }
        _ => {}
    }
}

/// One page of a list, with how many there are.
pub fn paged(rows: Vec<Value>, page: u64) -> Value {
    let (total, page) = (rows.len(), usize::try_from(page.max(1)).unwrap_or(usize::MAX));
    let rows: Vec<Value> = rows.into_iter().skip((page - 1).saturating_mul(ROWS)).take(ROWS).collect();
    json!({ "rows": rows, "total": total, "page": page, "pages": total.div_ceil(ROWS).max(1) })
}

impl Books {
    pub async fn answer(&self, action: &Action, given: &Value, answer: reqwest::Response) -> Result<Done, String> {
        let kind = answer.headers().get("content-type").map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned());
        if kind.as_deref().is_some_and(|kind| !kind.starts_with("application/json")) {
            let file = Original::read(answer).await?;
            let ids: Vec<String> = placeholders(&action.path).map(|name| text(&given[name])).collect();
            let link = (action.kind == "read" && action.method == reqwest::Method::GET)
                .then(|| format!("{FILES}{}/{}", action.name, ids.join("~")));
            return Ok(file.shown(link).await);
        }
        let bytes = answer.bytes().await.map_err(|_| SILENT)?;
        let data = match serde_json::from_slice(&bytes).unwrap_or_default() {
            Value::Array(rows) => paged(rows, given["page"].as_u64().unwrap_or(1)),
            // An address that says nothing has done what it should.
            Value::Null => json!({ "done": true }),
            other => other,
        };
        Ok(Done { data, ..Done::default() })
    }

    /// Ids mean nothing to people. What the user may not look up stays an id.
    pub async fn add_names(&self, data: &mut Value) {
        let mut wanted: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        let fields = || LISTED.iter().chain(&SINGLE);
        each(data, &mut |row| {
            for (field, _) in fields() {
                if let Some(id) = row.get(*field).and_then(Value::as_str) && !row.contains_key(&beside(field)) {
                    let ids = wanted.entry(field).or_default();
                    if !ids.iter().any(|known| known == id) {
                        ids.push(id.into());
                    }
                }
            }
        });
        let mut names: BTreeMap<(&str, String), Value> = BTreeMap::new();
        for (field, path) in LISTED.iter().filter(|(field, _)| wanted.contains_key(field)) {
            for record in self.rows(path, &[]).await.unwrap_or_default() {
                names.insert((field, text(&record["id"])), name(&record));
            }
        }
        for (field, path) in &SINGLE {
            for id in wanted.remove(field).into_iter().flatten().take(LOOKUPS) {
                if let Ok(record) = self.get(&format!("{path}/{id}"), &[]).await {
                    names.insert((field, id), name(&record));
                }
            }
        }
        each(data, &mut |row| {
            for (field, _) in fields() {
                let found = row.get(*field).and_then(Value::as_str).and_then(|id| names.get(&(*field, id.to_string())));
                if let Some(name) = found && !row.contains_key(&beside(field)) {
                    row.insert(beside(field), name.clone());
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lists_come_in_pages() {
        let rows = |n: u64| (0..n).map(|i| json!(i)).collect::<Vec<_>>();
        let last = paged(rows(205), 3);
        assert_eq!((&last["pages"], &last["total"], last["rows"].as_array().unwrap().len()), (&json!(3), &json!(205), 5));
        assert_eq!(paged(rows(0), 1)["pages"], 1);
        assert_eq!(paged(rows(5), u64::MAX)["rows"], json!([]));
    }
}
