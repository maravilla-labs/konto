//! What an assistant can do. The list is in `tools/` and in the catalogue; this
//! adds what is the same for all tools. `calls` there names the addresses of the
//! API a tool uses.

use serde_json::{Value, json};
use std::sync::LazyLock;

use crate::catalogue;

pub const VIEW: &str = "ui://konto/invoice-preview";
const VIEW_TYPE: &str = "text/html;profile=mcp-app";

/// Those that are written out by hand.
static OWN: LazyLock<Vec<Value>> = LazyLock::new(|| {
    let files = [include_str!("tools/reading.json"), include_str!("tools/writing.json"), include_str!("tools/files.json")];
    files.iter().flat_map(|text| serde_json::from_str::<Vec<Value>>(text).unwrap_or_default()).collect()
});

static TOOLS: LazyLock<Vec<Value>> = LazyLock::new(|| {
    let more: Vec<Value> = serde_json::from_str(include_str!("tools/catalogue.json")).unwrap_or_default();
    let actions = catalogue::all().iter().filter(|action| action.is_tool()).map(catalogue::Action::as_tool);
    OWN.iter().cloned().chain(actions).chain(more).map(|tool| describe(&tool)).collect()
});

pub fn own() -> impl Iterator<Item = &'static Value> {
    OWN.iter()
}

pub fn all() -> &'static [Value] {
    &TOOLS
}

/// An assistant elsewhere cannot name files on the person's computer. Some hand
/// over a file the person added to the chat, as an address to fetch it from.
static REMOTE: LazyLock<Vec<Value>> = LazyLock::new(|| {
    let mut list = TOOLS.clone();
    for tool in &mut list {
        if let Some(properties) = tool["inputSchema"]["properties"].as_object_mut()
            && properties.remove("path").is_some()
        {
            let text = |about: &str| json!({ "type": "string", "description": about });
            properties.insert(HANDED_OVER.into(), json!({
                "type": "object",
                "description": "A file the user added to the chat, if your app can pass it on. Never make this up",
                "properties": { "download_url": text("https"), "file_id": text("Id in the chat"),
                                "mime_type": { "type": "string" }, "file_name": { "type": "string" } },
                "required": ["download_url", "file_id"],
                "additionalProperties": false,
            }));
            tool["_meta"] = json!({ "openai/fileParams": [HANDED_OVER] });
            let about = tool["description"].as_str().unwrap_or_default().split(" Give the full path").next().unwrap_or_default();
            let ways = if tool["name"] == "import_bank_statement" {
                "Ways to hand it over: file, for a file in the chat; xml, for a small one as plain text; else open_in_konto \
                 with page banking gives the user a link to add the file there, and you go on with bank_status."
            } else {
                "Ways to hand it over: file, for a file in the chat; content_base64 with file_name up to 200 KB; else the \
                 user adds it in Konto."
            };
            tool["description"] = json!(format!("{about} {ways}"));
        }
    }
    list
});

/// The argument with a file from the chat.
pub const HANDED_OVER: &str = "file";

/// The tools for an assistant on this computer, or elsewhere.
pub fn offered(local: bool) -> &'static [Value] {
    if local { &TOOLS } else { &REMOTE }
}

/// Whether a file can come with a call of this tool.
pub fn takes_file(name: &str) -> bool {
    find(name).is_some_and(|tool| tool["inputSchema"]["properties"].get("content_base64").is_some())
}

pub fn find(name: &str) -> Option<&'static Value> {
    TOOLS.iter().find(|tool| tool["name"] == name)
}

fn describe(tool: &Value) -> Value {
    let kind = tool["kind"].as_str().unwrap_or_default();
    let properties = match tool["properties"].as_str() {
        Some("invoice") => invoice(),
        Some("run") => json!({
            "action": { "type": "string", "description": "Exact name, from find_actions" },
            "arguments": { "type": "object", "description": "As find_actions describes them for this action" },
        }),
        _ => tool["properties"].clone(),
    };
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
            "destructiveHint": matches!(kind, "replace" | "commit" | "change" | "final" | "send"),
            "idempotentHint": matches!(kind, "read" | "replace" | "show"),
            // Emails reach others, and rates come from the central bank.
            "openWorldHint": matches!(kind, "send" | "fetch"),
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
        assert_eq!((OWN.len(), all().len()), (27, 71));
        let hint = |name: &str, hint: &str| find(name).unwrap()["annotations"][hint].as_bool().unwrap();
        for name in ["issue_invoice", "email_invoice", "record_invoice_payment", "post_journal_entry", "change_action", "final_action"] {
            assert!(hint(name, "destructiveHint") && !hint(name, "readOnlyHint"), "{name}");
        }
        for name in ["create_invoice_draft", "create_contact", "create_expense_draft", "attach_file", "add_action", "log_time"] {
            assert!(!hint(name, "destructiveHint") && !hint(name, "readOnlyHint"), "{name}");
        }
        assert!(hint("report", "readOnlyHint") && hint("read_action", "readOnlyHint"));
        assert!(hint("email_invoice", "openWorldHint") && hint("send_due_reminders", "openWorldHint"));
    }
}
