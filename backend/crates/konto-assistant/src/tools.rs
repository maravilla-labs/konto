//! What an assistant can do. The list is in `tools.json`; this adds what is the
//! same for all tools and checks the arguments of a call.

use serde_json::{Map, Value, json};
use std::sync::LazyLock;

pub const VIEW: &str = "ui://konto/invoice-preview";
const VIEW_TYPE: &str = "text/html;profile=mcp-app";

static TOOLS: LazyLock<Vec<Value>> = LazyLock::new(|| {
    let list: Vec<Value> = serde_json::from_str(include_str!("tools.json")).unwrap_or_default();
    list.iter().map(describe).collect()
});

#[cfg(test)]
pub fn all() -> &'static [Value] {
    &TOOLS
}

/// An assistant elsewhere cannot name files on the person's computer.
static REMOTE: LazyLock<Vec<Value>> = LazyLock::new(|| {
    let mut list = TOOLS.clone();
    for tool in &mut list {
        if let Some(properties) = tool["inputSchema"]["properties"].as_object_mut()
            && properties.remove("path").is_some()
        {
            tool["inputSchema"]["required"] = match tool["name"].as_str() {
                Some("attach_file") => json!(["target", "target_id", "content_base64", "file_name"]),
                _ => json!(["bank_account_id", "content_base64", "file_name"]),
            };
            properties_text(tool);
        }
    }
    list
});

fn properties_text(tool: &mut Value) {
    let text = tool["description"].as_str().unwrap_or_default();
    let what = text.split(" Give the full path").next().unwrap_or_default();
    tool["description"] = json!(format!("{what} Only small files, up to 200 KB; the user adds larger ones in Konto."));
}

/// The tools for an assistant on this computer, or elsewhere.
pub fn offered(local: bool) -> &'static [Value] {
    if local { &TOOLS } else { &REMOTE }
}

pub fn find(name: &str) -> Option<&'static Value> {
    TOOLS.iter().find(|tool| tool["name"] == name)
}

fn describe(tool: &Value) -> Value {
    let kind = tool["kind"].as_str().unwrap_or_default();
    let properties = if tool["properties"] == "invoice" { invoice() } else { tool["properties"].clone() };
    let mut described = json!({
        "name": tool["name"],
        "title": tool["title"],
        "description": tool["description"],
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": tool.get("required").cloned().unwrap_or(json!([])),
            "additionalProperties": false,
        },
        "annotations": {
            "title": tool["title"],
            "readOnlyHint": kind == "read",
            "destructiveHint": matches!(kind, "replace" | "commit" | "send"),
            "idempotentHint": matches!(kind, "read" | "replace" | "show"),
            // Only an email reaches others.
            "openWorldHint": kind == "send",
        },
    });
    if tool["view"] == true {
        described["_meta"] = json!({ "ui": { "resourceUri": VIEW } });
    }
    described
}

fn invoice() -> Value {
    let text = |about: &str| json!({ "type": "string", "description": about });
    json!({
        "invoice_id": text("Only when changing a draft"),
        "contact_id": text("Customer, from find_contacts"),
        "project_id": text("From find_projects"),
        "issue_date": text("YYYY-MM-DD"),
        "due_date": text("YYYY-MM-DD"),
        "language": { "type": "string", "enum": ["de", "en", "fr", "it"] },
        "currency_id": text("From booking_options; default: the company's currency"),
        "bank_account_id": text("Where the customer pays to; default: the company's"),
        "header_text": text("Above the lines"),
        "footer_text": text("Below the lines"),
        "payment_terms": text("For example: 30 days net"),
        "lines": { "type": "array", "minItems": 1, "items": {
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "description": { "type": "string" },
                "quantity": text("For example 7.5"),
                "unit_price": text("Without VAT, for example 120.00"),
                "vat_rate_id": text("From booking_options. Without it the line has no VAT"),
                "account_id": text("Revenue account, from find_accounts; default: the usual one"),
                "discount_percent": { "type": "string" },
            },
            "required": ["description", "quantity", "unit_price"],
        } },
    })
}

/// The preview inside the assistant (MCP Apps).
pub fn view(content: bool) -> Value {
    let mut view = json!({ "uri": VIEW, "mimeType": VIEW_TYPE, "_meta": { "ui": { "prefersBorder": true } } });
    if content {
        view["text"] = json!(include_str!("view.html"));
    } else {
        view["name"] = json!("invoice-preview");
        view["title"] = json!("Invoice preview");
    }
    view
}

/// Files of the books: `konto://<target>/<file id>`.
pub const FILES: &str = "konto://";

pub fn file_template() -> Value {
    json!({ "uriTemplate": "konto://{target}/{file_id}", "name": "file", "title": "File from the books",
            "description": "The original of what read_file shows" })
}

/// A misspelt or missing argument is refused: ignoring it would, for example,
/// leave the VAT off an invoice.
pub fn check(tool: &Value, arguments: &Value) -> Result<(), String> {
    check_object(&tool["inputSchema"], arguments, "")
}

fn check_object(schema: &Value, value: &Value, at: &str) -> Result<(), String> {
    let empty = Map::new();
    let known = schema["properties"].as_object().unwrap_or(&empty);
    let given = value.as_object().ok_or(format!("{at}an object is expected"))?;
    if let Some(name) = given.keys().find(|name| !known.contains_key(*name)) {
        return Err(format!("{at}unknown argument \"{name}\""));
    }
    for name in schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if given.get(name).is_none_or(Value::is_null) {
            return Err(format!("{at}\"{name}\" is missing"));
        }
    }
    for (name, value) in given.iter().filter(|(_, value)| !value.is_null()) {
        let schema = &known[name];
        let fits = match schema["type"].as_str() {
            // Amounts often come as numbers; both are understood.
            Some("string") => value.is_string() || (value.is_number() && schema.get("enum").is_none()),
            Some("integer") => value.is_u64(),
            Some("array") => value.is_array(),
            _ => true,
        };
        let allowed = schema["enum"].as_array().is_none_or(|list| list.contains(value));
        // Ids become part of an address.
        let id = name == "id" || name.ends_with("_id");
        let safe = !id || value.as_str().is_some_and(|v| {
            !v.is_empty() && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        });
        if !fits || !allowed || !safe {
            return Err(format!("{at}\"{name}\" has no valid value"));
        }
        for (i, item) in value.as_array().into_iter().flatten().enumerate() {
            check_object(&schema["items"], item, &format!("{name}[{i}]: "))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gemini and Codex understand less of JSON Schema than Claude does.
    #[test]
    fn schemas_are_plain() {
        fn plain(schema: &Value) {
            for (key, value) in schema.as_object().unwrap() {
                match key.as_str() {
                    "type" => assert!(value.is_string(), "{schema}"),
                    "enum" => assert!(value.as_array().unwrap().iter().all(Value::is_string), "{schema}"),
                    "properties" => value.as_object().unwrap().values().for_each(plain),
                    "items" => plain(value),
                    "description" | "required" | "additionalProperties" | "minimum" | "minItems" => {}
                    _ => panic!("{key} in {schema}"),
                }
            }
        }
        all().iter().for_each(|tool| plain(&tool["inputSchema"]));
    }

    #[test]
    fn elsewhere_files_come_as_content() {
        for tool in offered(false) {
            assert!(tool["inputSchema"]["properties"].get("path").is_none());
            assert!(!tool["description"].as_str().unwrap().contains("path"), "{tool}");
        }
        assert_eq!(offered(false).len(), all().len());
    }

    #[test]
    fn describes_what_tools_do() {
        assert_eq!(all().len(), 26);
        let hint = |name: &str, hint: &str| find(name).unwrap()["annotations"][hint].as_bool().unwrap();
        for name in ["issue_invoice", "email_invoice", "record_invoice_payment", "post_journal_entry"] {
            assert!(hint(name, "destructiveHint") && !hint(name, "readOnlyHint"), "{name}");
        }
        for name in ["create_invoice_draft", "create_contact", "create_expense_draft", "attach_file"] {
            assert!(!hint(name, "destructiveHint") && !hint(name, "readOnlyHint"), "{name}");
        }
        assert!(hint("report", "readOnlyHint") && hint("email_invoice", "openWorldHint"));
    }

    #[test]
    fn refuses_arguments_that_do_not_fit() {
        let invoice = |line: Value| json!({ "contact_id": "c1", "issue_date": "2027-01-01",
            "due_date": "2027-01-31", "lines": [line] });
        let tool = find("create_invoice_draft").unwrap();
        let line = json!({ "description": "Work", "quantity": 1, "unit_price": "10.50" });
        assert!(check(tool, &invoice(line)).is_ok());
        let misspelt = json!({ "description": "Work", "quantity": "1", "unit_price": "1", "vat_rate": "8.1" });
        assert!(check(tool, &invoice(misspelt)).unwrap_err().contains("vat_rate"));
        assert!(check(tool, &json!({ "contact_id": "c1" })).unwrap_err().contains("missing"));
        let budget = find("project_budget").unwrap();
        assert!(check(budget, &json!({ "project_id": "../users" })).is_err());
        assert!(check(find("report").unwrap(), &json!({ "report": "salaries" })).is_err());
    }
}
