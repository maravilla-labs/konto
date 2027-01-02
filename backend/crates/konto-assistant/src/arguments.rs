//! Checks the arguments of a call. A misspelt or missing one is refused: ignoring
//! it would, for example, leave the VAT off an invoice.

use serde_json::{Map, Value};

use crate::values;

pub fn check(schema: &Value, arguments: &Value) -> Result<(), String> {
    object(schema, arguments, "")
}

/// Ids become part of an address.
fn safe(value: &Value) -> bool {
    value.as_str().is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
}

fn object(schema: &Value, value: &Value, at: &str) -> Result<(), String> {
    let empty = Map::new();
    let known = schema["properties"].as_object().unwrap_or(&empty);
    let given = value.as_object().ok_or(format!("{at}an object is expected"))?;
    if let Some(name) = given.keys().find(|name| !known.contains_key(*name)) {
        let names: Vec<&str> = known.keys().map(String::as_str).collect();
        return Err(format!("{at}unknown argument \"{name}\". Known are: {}", names.join(", ")));
    }
    for name in schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if given.get(name).is_none_or(|value| value.is_null() || value == "") {
            return Err(format!("{at}\"{name}\" is missing"));
        }
    }
    given.iter().filter(|(_, value)| !value.is_null()).try_for_each(|(name, value)| one(&known[name], name, value, at))
}

fn one(schema: &Value, name: &str, value: &Value, at: &str) -> Result<(), String> {
    let fits = match schema["type"].as_str() {
        // Amounts often come as numbers; both are understood.
        Some("string") => value.is_string() || (value.is_number() && schema.get("enum").is_none()),
        Some("number") => values::number(value).is_some(),
        Some("integer") => value.as_u64().is_some_and(|n| n >= schema["minimum"].as_u64().unwrap_or(0)),
        Some("boolean") => value.is_boolean(),
        Some("array") => value.is_array(),
        Some("object") => value.is_object(),
        _ => true,
    };
    let allowed = schema["enum"].as_array().is_none_or(|list| list.contains(value));
    let id = name == "id" || name.ends_with("_id") || (name.ends_with("_ids") && !value.is_array());
    if !allowed {
        return Err(format!("{at}\"{name}\" has no valid value. Possible are: {}", schema["enum"]));
    }
    // An empty text empties a text field.
    if value != "" && (!fits || (id && !safe(value))) {
        let kind = schema["type"].as_str().filter(|_| !id).map(|kind| format!(": {kind} expected")).unwrap_or_default();
        return Err(format!("{at}\"{name}\" has no valid value{kind}"));
    }
    if schema["type"] == "object" && schema["properties"].is_object() {
        object(schema, value, &format!("{at}{name}: "))?;
    }
    if schema["type"] == "array" {
        let items = value.as_array().into_iter().flatten();
        if items.clone().count() < schema["minItems"].as_u64().and_then(|n| n.try_into().ok()).unwrap_or(0) {
            return Err(format!("{at}\"{name}\" is empty"));
        }
        for (i, item) in items.enumerate() {
            if schema["items"]["type"] == "object" {
                object(&schema["items"], item, &format!("{at}{name}[{i}]: "))?;
            } else {
                one(&schema["items"], name, item, at)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::find;
    use serde_json::json;

    #[test]
    fn refuses_arguments_that_do_not_fit() {
        let invoice = |line: Value| json!({ "contact_id": "c1", "issue_date": "2027-01-01",
            "due_date": "2027-01-31", "lines": [line] });
        let tool = find("create_invoice_draft").unwrap();
        let line = json!({ "description": "Work", "quantity": 1, "unit_price": "10.50" });
        assert!(check(&tool["inputSchema"], &invoice(line)).is_ok());
        let misspelt = json!({ "description": "Work", "quantity": "1", "unit_price": "1", "vat_rate": "8.1" });
        assert!(check(&tool["inputSchema"], &invoice(misspelt)).unwrap_err().contains("vat_rate"));
        assert!(check(&tool["inputSchema"], &json!({ "contact_id": "c1" })).unwrap_err().contains("missing"));
        let budget = find("project_budget").unwrap();
        assert!(check(&budget["inputSchema"], &json!({ "project_id": "../users" })).is_err());
        assert!(check(&find("report").unwrap()["inputSchema"], &json!({ "report": "salaries" })).is_err());
    }
}
