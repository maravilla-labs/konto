//! What assistants can do is complete, and fits the API it uses.

use std::collections::{BTreeMap, BTreeSet};

use konto_assistant::catalogue::{all, closed, placeholders, route};
use konto_assistant::tools;
use konto_server::key_access::NOT_FOR_KEYS;
use serde_json::Value;

use crate::schemas::{answers, from_the_api};

/// Every method of every path in router.rs, as `GET /contacts/{}`.
fn declared() -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for call in include_str!("../../src/router.rs").split(".route(").skip(1) {
        let path = call.split('"').nth(1).unwrap().trim_start_matches("/api/v1");
        let words: Vec<&str> = call.split('(').map(|part| part.rsplit(|c: char| !c.is_alphanumeric()).next().unwrap()).collect();
        let methods: Vec<&&str> = words.iter().filter(|w| ["get", "post", "put", "delete", "patch"].contains(w)).collect();
        assert!(!methods.is_empty(), "{path}");
        found.extend(methods.iter().map(|method| format!("{} {}", method.to_uppercase(), route(path))));
    }
    found
}

/// By which tools and actions an address is reached.
fn covered() -> BTreeMap<String, Vec<String>> {
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for tool in tools::own() {
        for call in tool["calls"].as_array().into_iter().flatten() {
            found.entry(call.as_str().unwrap().into()).or_default().push(tool["name"].to_string());
        }
    }
    for action in all() {
        found.entry(route(action.entry["call"].as_str().unwrap())).or_default().push(action.name.clone());
    }
    found
}

/// Fails when a route is added that no assistant can use and nobody said why.
#[test]
fn assistants_reach_everything_that_is_not_closed() {
    let (declared, covered) = (declared(), covered());
    let closed: BTreeMap<&str, &str> = closed().collect();
    assert!(declared.len() > 250, "{}", declared.len());
    let forgotten: Vec<_> =
        declared.iter().filter(|call| !covered.contains_key(*call) && !closed.contains_key(call.as_str())).collect();
    assert!(forgotten.is_empty(), "add these to a file in konto-assistant/src/catalogue, or with a reason to closed.json: {forgotten:#?}");
    for (call, by) in &covered {
        assert!(declared.contains(call), "{by:?} use {call}, which is not there");
        assert!(!closed.contains_key(call.as_str()), "{call} is closed, but used by {by:?}");
    }
    for (call, why) in &closed {
        assert!(declared.contains(*call) && why.len() > 20, "{call}: {why}");
    }
}

/// An assistant in the app works with the user's own sign-in, not with a key, so
/// the server alone would not stop it.
#[test]
fn what_keys_may_not_do_no_assistant_may() {
    let mut out_of_reach: BTreeSet<String> = NOT_FOR_KEYS.iter().map(|p| route(p.trim_start_matches("/api/v1"))).collect();
    out_of_reach.extend(["/settings/email", "/settings/email/test", "/import/{}/execute"].map(String::from));
    for call in covered().keys() {
        assert!(!out_of_reach.contains(call.split_once(' ').unwrap().1), "{call}");
    }
    let employee = all().iter().find(|a| a.name == "create_employee").unwrap();
    for name in ["create_user", "user_role_id", "user_id"] {
        assert!(employee.input["properties"].get(name).is_none(), "{name}");
    }
}

/// All that is wrong is shown at once.
fn check(wrong: &mut Vec<String>, good: bool, what: String) {
    if !good {
        wrong.push(what);
    }
}

#[test]
fn actions_fit_the_api() {
    let api = from_the_api();
    let mut names = BTreeSet::new();
    let mut wrong = vec![];
    for action in all() {
        let (name, call) = (&action.name, route(action.entry["call"].as_str().unwrap()));
        check(&mut wrong, names.insert(name.clone()), format!("{name} is there twice"));
        check(&mut wrong, action.is_tool() || tools::find(name).is_none(), format!("{name} is also a tool"));
        check(&mut wrong, api.contains_key(&call), format!("{name}: {call} is missing in openapi.rs"));
        check(&mut wrong, action.about().len() > 20, format!("{name}"));
        // Each argument belongs to one part of the request.
        let fields = |part: &str| action.api[part]["properties"].as_object().cloned().unwrap_or_default();
        for own in placeholders(&action.path) {
            check(&mut wrong, !fields("body").contains_key(own) && !fields("query").contains_key(own), format!("{name}: {own}"));
        }
        check(&mut wrong, fields("query").keys().all(|key| !fields("body").contains_key(key)), format!("{name}"));
        // The notes are about arguments that exist.
        let text = action.input.to_string();
        for key in ["fields", "omit"] {
            let noted = &action.entry[key];
            let listed = noted.as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from);
            for field in listed.chain(noted.as_object().into_iter().flat_map(|all| all.keys().cloned())) {
                let all = if key == "omit" { action.api.to_string() } else { text.clone() };
                check(&mut wrong, all.contains(&format!("\"{field}\":")), format!("{name}: {key} {field}"));
            }
        }
        for (field, schema) in action.input["properties"].as_object().unwrap() {
            let clear = field.ends_with("_id") || field.ends_with("_ids");
            check(&mut wrong, !clear || schema.get("description").is_some(), format!("{name}: say where {field} comes from"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A tool must not be able to do more than it says.
#[test]
fn kinds_say_what_an_action_does() {
    // Take away a mark that is easily put back.
    let harmless = ["untag_contact", "retire_vat_rate"];
    // Make something out of what is given and keep nothing.
    let only_read = ["vat_xml", "preview_email_template", "preview_expense_correction", "preview_expense_records"];
    for action in all() {
        let name = action.name.as_str();
        let method = action.method.as_str();
        match action.kind.as_str() {
            "read" => assert!(method == "GET" || only_read.contains(&name), "{name}"),
            "send" | "fetch" => assert!(action.is_tool(), "{name} reaches others and must be a tool of its own"),
            "add" | "change" | "final" => assert!(method != "GET", "{name}"),
            other => panic!("{name}: {other}"),
        }
        assert!(method != "DELETE" || action.kind == "final" || harmless.contains(&name), "{name}");
    }
}

fn field<'a>(schema: &'a Value, path: &str) -> &'a Value {
    path.split('/').fold(schema, |schema, part| &schema["properties"][part])
}

/// A record, or one row of a list.
fn record<'a>(answers: &'a BTreeMap<String, Value>, read: &str) -> &'a Value {
    let schema = &answers[&route(&format!("GET {}", read.split('?').next().unwrap()))];
    let list = if schema["type"] == "array" { schema } else { &schema["properties"]["data"] };
    if list["type"] == "array" { &list["items"] } else { schema }
}

/// What is compared or taken over must be in the record that is read.
#[test]
fn records_have_what_actions_look_for() {
    let answers = answers();
    let mut wrong = vec![];
    for action in all() {
        let entry = &action.entry;
        if let Some(read) = entry["check"]["read"].as_str() {
            for (argument, places) in entry["check"]["args"].as_object().unwrap() {
                for place in places.as_str().unwrap().split(' ') {
                    let found = field(record(&answers, read), place);
                    check(&mut wrong, !found.is_null(), format!("{}: {argument} = {place} is not in {read}", action.name));
                }
            }
        }
        if let Some(read) = entry["merge"].as_str() {
            let record = record(&answers, read);
            for (name, wanted) in action.api["body"]["properties"].as_object().unwrap() {
                let found = field(record, name);
                // Its content is kept in one field without a description.
                if record["properties"].get("template_data").is_some() && found.is_null() {
                    continue;
                }
                // Set by the action itself: the amount it sends includes VAT.
                if entry["special"] == "gross" && name == "amount_includes_vat" {
                    continue;
                }
                check(&mut wrong, !found.is_null(), format!("{}: {name} is not in {read} and would be lost", action.name));
                for inner in wanted["items"]["properties"].as_object().into_iter().flat_map(|all| all.keys()) {
                    check(&mut wrong, !field(&found["items"], inner).is_null(), format!("{}: {name}/{inner} would be lost", action.name));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
