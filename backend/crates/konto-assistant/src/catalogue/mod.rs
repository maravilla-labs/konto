//! Everything else Konto can do, as data: one entry per action in the JSON files
//! beside this one. `schemas.json` holds what each address of the API accepts and
//! is written from the API's own description, see `tests/roles/catalogue.rs`
//! in konto-server. Some actions are offered as tools of their own.

mod search;

pub use search::find_actions;

use reqwest::Method;
use serde_json::{Map, Value, json};
use std::sync::LazyLock;

const MODULES: [(&str, &str); 11] = [
    ("contacts", include_str!("contacts.json")),
    ("sales", include_str!("sales.json")),
    ("expenses", include_str!("expenses.json")),
    ("banking", include_str!("banking.json")),
    ("projects", include_str!("projects.json")),
    ("time", include_str!("time.json")),
    ("journal", include_str!("journal.json")),
    ("reports", include_str!("reports.json")),
    ("payroll", include_str!("payroll.json")),
    ("documents", include_str!("documents.json")),
    ("settings", include_str!("settings.json")),
];

static SCHEMAS: LazyLock<Value> = LazyLock::new(|| read(include_str!("schemas.json")));
static FIELDS: LazyLock<Value> = LazyLock::new(|| read(include_str!("fields.json")));
static CLOSED: LazyLock<Value> = LazyLock::new(|| read(include_str!("closed.json")));
static ACTIONS: LazyLock<Vec<Action>> = LazyLock::new(|| {
    let entries = |(module, text): &(&'static str, &str)| {
        let module = *module;
        read(text).as_array().cloned().unwrap_or_default().into_iter().map(move |entry| Action::new(module, entry))
    };
    MODULES.iter().flat_map(entries).collect()
});

fn read(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_default()
}

pub struct Action {
    pub module: &'static str,
    pub name: String,
    /// `read`, `add`, `change`, `final`; `send` and `fetch` reach others and are
    /// always tools of their own.
    pub kind: String,
    pub method: Method,
    /// With the names of arguments in braces.
    pub path: String,
    pub input: Value,
    /// The entry in the file; its keys are explained in `act.rs`.
    pub entry: Value,
    /// What the address accepts and returns, from `schemas.json`.
    pub api: Value,
}

/// The names in braces.
pub fn placeholders(path: &str) -> impl Iterator<Item = &str> {
    path.split('{').skip(1).filter_map(|part| part.split('}').next())
}

/// `GET /contacts/{contact_id}` as `GET /contacts/{}`: names differ from the router's.
pub fn route(call: &str) -> String {
    call.split('{').enumerate().map(|(i, part)| match part.split_once('}') {
        Some((_, rest)) if i > 0 => format!("{{}}{rest}"),
        _ => part.to_string(),
    }).collect()
}

impl Action {
    fn new(module: &'static str, entry: Value) -> Self {
        let call = entry["call"].as_str().unwrap_or_default();
        let (method, path) = call.split_once(' ').unwrap_or_default();
        let api = SCHEMAS[route(call)].clone();
        let input = input(path, &entry, &api);
        let text = |key: &str| entry[key].as_str().unwrap_or_default().to_string();
        Self {
            module, name: text("action"), kind: text("kind"), input,
            method: method.parse().unwrap_or(Method::GET), path: path.into(), api, entry,
        }
    }

    pub fn is_tool(&self) -> bool {
        self.entry["tool"] == true
    }

    /// The tool that runs it.
    pub fn runner(&self) -> &str {
        match self.kind.as_str() {
            _ if self.is_tool() => &self.name,
            "read" => "read_action",
            "add" => "add_action",
            "change" => "change_action",
            _ => "final_action",
        }
    }

    pub fn about(&self) -> &str {
        self.entry["about"].as_str().unwrap_or_default()
    }

    /// `cancel_invoice` as `Cancel invoice`.
    pub fn title(&self) -> String {
        let words = self.name.replace('_', " ").replace("pdf", "PDF").replace("vat", "VAT").replace("xml", "XML");
        let mut letters = words.chars();
        letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
    }

    /// As one of the entries in `tools/`.
    pub fn as_tool(&self) -> Value {
        json!({ "name": self.name, "title": self.title(), "kind": self.kind, "description": self.about(),
                "properties": self.input["properties"], "required": self.input["required"] })
    }
}

/// The schema of the arguments: parts of the address, filters and content in one.
fn input(path: &str, entry: &Value, api: &Value) -> Value {
    let mut properties = Map::new();
    let mut required: Vec<Value> = vec![];
    for name in placeholders(path) {
        properties.insert(name.into(), json!({ "type": if name == "year" { "integer" } else { "string" } }));
        required.push(json!(name));
    }
    for part in ["query", "body"] {
        for (name, schema) in api[part]["properties"].as_object().into_iter().flatten() {
            let omitted = entry["omit"].as_array().is_some_and(|list| list.contains(&json!(name)));
            // The other format is the same table for a spreadsheet, and only
            // contacts have a category, which their own tool offers.
            let useless = part == "query" && matches!(name.as_str(), "format" | "category");
            if !omitted && !useless {
                properties.insert(name.clone(), schema.clone());
            }
        }
        // What is not given is taken from the record as it is.
        if part == "query" || entry.get("merge").is_none() {
            required.extend(api[part]["required"].as_array().into_iter().flatten().cloned());
        }
    }
    if api["answer"] == "list" {
        properties.entry("page").or_insert(json!({ "type": "integer", "minimum": 1 }));
    }
    required.extend(entry["need"].as_array().into_iter().flatten().cloned());
    // Where to look something up, if the address itself does not say.
    for name in placeholders(entry["check"]["read"].as_str().unwrap_or_default()) {
        if !properties.contains_key(name) {
            properties.insert(name.into(), json!({ "type": "string" }));
            required.push(json!(name));
        }
    }
    for name in entry["check"]["args"].as_object().into_iter().flatten().map(|(name, _)| name) {
        let about = "Must be what Konto has, so that the right record is meant: look it up and tell the user";
        properties.entry(name.as_str()).or_insert(json!({ "type": "string", "description": about }));
        required.push(json!(name));
    }
    if entry["special"] == "correction" {
        let about = "The total after the correction, as the preview shows it";
        properties.insert("new_total".into(), json!({ "type": "string", "description": about }));
        required.push(json!("new_total"));
    }
    if entry["special"] == "document" {
        required.retain(|name| name != "content_json");
    }
    describe(&mut properties, &entry["fields"]);
    required.retain(|name| name.as_str().is_some_and(|name| properties.contains_key(name)));
    json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false })
}

/// Adds the notes of the action, else the usual ones for a name.
fn describe(properties: &mut Map<String, Value>, own: &Value) {
    for (name, schema) in properties.iter_mut() {
        // Not everybody who builds assistants knows formats.
        let format = schema.as_object_mut().and_then(|schema| schema.remove("format"));
        if format.is_some_and(|format| format == "date") {
            schema["description"] = json!("YYYY-MM-DD");
        }
        let note = match &own[name] {
            Value::Null if schema.get("description").is_none() => &FIELDS[name.as_str()],
            own => own,
        };
        match note {
            Value::String(text) => schema["description"] = json!(text),
            Value::Object(more) => more.iter().for_each(|(key, value)| schema[key] = value.clone()),
            _ if schema.get("description").is_none() && crate::values::is_date(name, schema) => {
                schema["description"] = json!("YYYY-MM-DD");
            }
            _ => {}
        }
        if let Some(inner) = schema.pointer_mut("/items/properties").and_then(Value::as_object_mut) {
            describe(inner, own);
        }
    }
}

pub fn all() -> &'static [Action] {
    &ACTIONS
}

pub fn action(name: &str) -> Option<&'static Action> {
    ACTIONS.iter().find(|action| action.name == name)
}

/// The action with this name, if it shows a file that can be fetched again.
pub fn file(name: &str) -> Option<&'static Action> {
    action(name).filter(|action| action.kind == "read" && action.method == Method::GET)
}

/// The ids in the address of such a file, `run~employee`, as arguments.
pub fn ids(action: Option<&Action>, joined: &str) -> Value {
    let names = action.into_iter().flat_map(|action| placeholders(&action.path));
    names.zip(joined.split('~')).map(|(name, id)| (name.to_string(), json!(id))).collect::<Map<_, _>>().into()
}

/// Addresses no assistant reaches, each with the reason.
pub fn closed() -> impl Iterator<Item = (&'static str, &'static str)> {
    CLOSED.as_array().into_iter().flatten().flat_map(|group| {
        let why = group["why"].as_str().unwrap_or_default();
        group["calls"].as_array().into_iter().flatten().filter_map(move |call| Some((call.as_str()?, why)))
    })
}
