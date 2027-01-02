//! What each address of the API accepts, for the actions of the assistants. It is
//! taken from the API's own description, so that the two cannot drift apart.

use std::collections::BTreeMap;

use konto_assistant::catalogue::route;
use konto_server::openapi::ApiDoc;
use serde_json::{json, Map, Value};
use utoipa::OpenApi;

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../konto-assistant/src/catalogue/schemas.json");
/// Set to write the file anew after a change of the API.
const UPDATE: &str = "UPDATE_ASSISTANT_SCHEMAS";

fn docs() -> Value {
    // So many addresses need more room than a test has.
    let build = || serde_json::to_value(ApiDoc::openapi()).unwrap();
    std::thread::Builder::new().stack_size(64 * 1024 * 1024).spawn(build).unwrap().join().unwrap()
}

/// Without references and without "or null": leaving a field out means the same.
fn plain(docs: &Value, schema: &Value) -> Value {
    inline(docs, schema, &[])
}

/// `inside`: the names around this one, for schemas that contain themselves.
fn inline(docs: &Value, schema: &Value, inside: &[&str]) -> Value {
    if let Some(name) = schema["$ref"].as_str().and_then(|r| r.rsplit('/').next()) {
        if inside.contains(&name) {
            return json!({ "type": "object" });
        }
        return inline(docs, &docs["components"]["schemas"][name], &[inside, &[name]].concat());
    }
    if let Some(all) = schema["allOf"].as_array() {
        // A record with further fields around it.
        let mut whole = json!({ "type": "object", "properties": {}, "required": [], "additionalProperties": false });
        for part in all.iter().map(|part| inline(docs, part, inside)) {
            let fields = part["properties"].as_object().cloned().unwrap_or_default();
            whole["properties"].as_object_mut().unwrap().extend(fields);
            let required = part["required"].as_array().cloned().unwrap_or_default();
            whole["required"].as_array_mut().unwrap().extend(required);
        }
        return whole;
    }
    for key in ["oneOf", "anyOf"] {
        if let Some(one) = schema[key].as_array().and_then(|all| all.iter().find(|s| s["type"] != "null")) {
            return inline(docs, one, inside);
        }
    }
    let mut out = Map::new();
    let kind = match &schema["type"] {
        Value::Array(all) => all.iter().find(|t| **t != "null").cloned().unwrap_or_default(),
        kind => kind.clone(),
    };
    if !kind.is_null() {
        out.insert("type".into(), kind);
    }
    for key in ["enum", "description"] {
        if let Some(value) = schema.get(key) {
            out.insert(key.into(), value.clone());
        }
    }
    if let Some(format) = schema["format"].as_str().filter(|f| f.starts_with("date")) {
        out.insert("format".into(), json!(format));
    }
    if schema["items"].is_object() {
        out.insert("items".into(), inline(docs, &schema["items"], inside));
    }
    if let Some(all) = schema["properties"].as_object() {
        let all: Map<_, _> = all.iter().map(|(name, s)| (name.clone(), inline(docs, s, inside))).collect();
        out.insert("properties".into(), all.into());
        out.insert("required".into(), schema.get("required").cloned().unwrap_or(json!([])));
        out.insert("additionalProperties".into(), json!(false));
    }
    out.into()
}

fn filters(docs: &Value, call: &Value) -> Option<Value> {
    let all: Vec<&Value> = call["parameters"].as_array()?.iter().filter(|p| p["in"] == "query").collect();
    let named = |p: &&Value| {
        let mut schema = plain(docs, &p["schema"]);
        if let Some(about) = p["description"].as_str().filter(|a| !a.is_empty()) {
            schema["description"] = json!(about);
        }
        (p["name"].as_str().unwrap().to_string(), schema)
    };
    let required: Vec<&Value> = all.iter().filter(|p| p["required"] == true).map(|p| &p["name"]).collect();
    (!all.is_empty()).then(|| json!({ "properties": all.iter().map(named).collect::<Map<_, _>>(), "required": required }))
}

fn good(call: &Value) -> &Value {
    let answers = call["responses"].as_object().unwrap();
    let good = answers.iter().find(|(code, _)| code.starts_with('2')).map(|(_, answer)| answer).unwrap();
    &good["content"]["application/json"]["schema"]
}

fn calls(docs: &Value) -> Vec<(String, &Value)> {
    let mut all = vec![];
    for (path, calls) in docs["paths"].as_object().unwrap() {
        for (method, call) in calls.as_object().unwrap().iter().filter(|(m, _)| *m != "parameters") {
            all.push((format!("{} {}", method.to_uppercase(), route(path.trim_start_matches("/api/v1"))), call));
        }
    }
    all
}

/// What each address returns.
pub fn answers() -> BTreeMap<String, Value> {
    let docs = docs();
    calls(&docs).into_iter().map(|(key, call)| (key, plain(&docs, good(call)))).collect()
}

pub fn from_the_api() -> BTreeMap<String, Value> {
    let docs = docs();
    let mut all = BTreeMap::new();
    for (key, call) in calls(&docs) {
        let mut about = Map::new();
        if let Some(query) = filters(&docs, call) {
            about.insert("query".into(), query);
        }
        let body = &call["requestBody"]["content"]["application/json"]["schema"];
        if !body.is_null() {
            about.insert("body".into(), plain(&docs, body));
        }
        if plain(&docs, good(call))["type"] == "array" {
            about.insert("answer".into(), json!("list"));
        }
        all.insert(key, about.into());
    }
    all
}

#[test]
fn the_assistants_know_what_the_api_accepts() {
    let lines: Vec<String> =
        from_the_api().iter().map(|(key, about)| format!("{}: {about}", json!(key))).collect();
    let now = format!("{{\n{}\n}}\n", lines.join(",\n"));
    if std::env::var_os(UPDATE).is_some() {
        std::fs::write(FILE, &now).unwrap();
    }
    let kept = std::fs::read_to_string(FILE).unwrap_or_default();
    assert!(kept == now, "The API has changed. Run this test with {UPDATE}=1 and look at the difference.");
}
