//! Roles, read-only keys and the closed parts hold for every tool, also for
//! what is only in the catalogue.

use axum::http::Method;
use konto_assistant::catalogue::{all, placeholders};
use serde_json::{json, Map, Value};

use crate::harness::*;
use crate::mcp::{assistants, Assistant};

/// Arguments that are accepted, for a record that is not there.
fn anything(schema: &Value) -> Value {
    let given = |schema: &Value, name: &str| match schema["type"].as_str() {
        _ if schema["enum"].is_array() => schema["enum"][0].clone(),
        Some("integer") => json!(2031),
        Some("number") => json!(1),
        Some("boolean") => json!(true),
        Some("array") if schema["items"]["type"] == "object" => json!([anything(&schema["items"])]),
        Some("array") => json!(["none"]),
        Some("object") => json!({}),
        _ if schema["description"].as_str().is_some_and(|d| d.contains("YYYY-MM-DD")) || name.contains("date") => json!("2031-01-01"),
        _ if name.starts_with("period_") || name.starts_with("valid_") || name == "employment_start" => json!("2031-01-01"),
        _ if name.ends_with("_id") => json!("none"),
        _ => json!("1"),
    };
    let required = schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str);
    required.map(|name| (name.to_string(), given(&schema["properties"][name], name))).collect::<Map<_, _>>().into()
}

fn request(name: &str) -> (String, Value) {
    let action = all().iter().find(|action| action.name == name).unwrap();
    let given = anything(&action.input);
    let tool = action.runner().to_string();
    if action.is_tool() { (tool, given) } else { (tool, json!({ "action": name, "arguments": given })) }
}

#[test]
fn a_reader_changes_nothing_with_any_action() {
    run(|| async {
        let app = app().await;
        let me = assistants(&app).await(ADMIN);
        let body = json!({ "name": "Reader", "read_only": true });
        let (_, made) = app.call(ADMIN, Method::POST, "/api-keys", Some(body)).await;
        let reader = Assistant { address: me.address.clone(), token: made["key"].as_str().unwrap().into() };
        let mut stopped = 0;
        for action in all().iter().filter(|action| action.kind != "read") {
            let (tool, given) = request(&action.name);
            let answer = reader.refused(&tool, given.clone()).await;
            assert!(!answer.contains("argument") && !answer.contains("valid"), "{}: {answer}", action.name);
            // Those that look the record up first do not find it.
            if answer.contains("only given permission to read") {
                stopped += 1;
            } else {
                let first = action.entry.get("check").or(action.entry.get("merge")).or(action.entry.get("special"));
                assert!(first.is_some() || action.entry.get("vat").is_some(), "{}: {answer}", action.name);
            }
        }
        assert!(stopped > 60, "{stopped}");
    });
}

#[test]
fn the_catalogue_follows_the_role() {
    run(|| async {
        let app = app().await;
        let employee = assistants(&app).await(EMPLOYEE);
        for name in ["update_company_settings", "find_credit_notes", "audit_log", "find_payroll_runs", "create_account",
                     "send_due_reminders", "run_depreciation", "list_shareholders", "delete_contact"] {
            let (tool, given) = request(name);
            let answer = employee.refused(&tool, given).await;
            assert!(answer.starts_with("Not allowed"), "{name}: {answer}");
        }
        // Their own time they may keep.
        let time = json!({ "date": "2031-01-10", "actual_minutes": 60, "description": "Work" });
        employee.ok("log_time", time).await;
        assert_eq!(employee.ok("company_overview", json!({})).await["user_id"], EMPLOYEE);
    });
}

#[test]
fn a_tool_does_no_more_than_it_says() {
    run(|| async {
        let app = app().await;
        let me = assistants(&app).await(ADMIN);
        let delete = json!({ "action": "delete_contact", "arguments": { "contact_id": "c1", "name": "x" } });
        for tool in ["read_action", "add_action", "change_action"] {
            assert!(me.refused(tool, delete.clone()).await.contains("final_action"), "{tool}");
        }
        assert!(me.refused("final_action", json!({ "action": "send_due_reminders" })).await.contains("the tool send_due_reminders"));
        assert!(me.refused("read_action", json!({ "action": "issue_invoice" })).await.contains("the tool issue_invoice"));
        assert!(me.refused("read_action", json!({ "action": "list_users" })).await.contains("find_actions"));
        let extra = json!({ "action": "create_account", "arguments": { "number": 1999, "name": "Test", "colour": "red" } });
        assert!(me.refused("add_action", extra).await.contains("colour"));
        let elsewhere = json!({ "action": "get_report_note", "arguments": { "fiscal_year_id": "y", "section": "../../users" } });
        assert!(me.refused("read_action", elsewhere).await.contains("section"));
        // As text, which some assistants send.
        let text = json!({ "action": "list_contact_tags", "arguments": "{}" });
        me.ok("read_action", text).await;

        let read = |uri: &str| json!({ "jsonrpc": "2.0", "id": 1, "method": "resources/read", "params": { "uri": uri } });
        for uri in ["konto://delete_contact/c1", "konto://payslip_pdf/..~x", "konto://payslip_pdf/a", "konto://vat_xml/x"] {
            assert!(me.send(read(uri)).await.1["error"].is_object(), "{uri}");
        }
    });
}

#[test]
fn everything_can_be_found() {
    run(|| async {
        let app = app().await;
        let me = assistants(&app).await(ADMIN);
        for (words, expected) in [
            ("recurring invoice", "create_recurring_invoice"), ("payroll run", "create_payroll_run"), ("close year", "close_fiscal_year"),
            ("payment file for bank", "export_expense_payments"), ("milestone", "add_milestone"), ("quote", "create_document"),
            ("salary certificate", "salary_certificate_pdf"), ("reminder levels", "list_reminder_levels"), ("vat xml", "vat_xml"),
            ("delete project", "delete_project"), ("record payment of an invoice", "record_invoice_payment"),
        ] {
            let found = me.ok("find_actions", json!({ "search": words })).await;
            let names: Vec<&str> = found["found"].as_array().unwrap().iter().map(|a| a["action"].as_str().unwrap()).collect();
            assert!(names.contains(&expected), "{words}: {names:?}");
        }
        for action in all() {
            let shown = me.ok("find_actions", json!({ "action": action.name })).await;
            assert_eq!(shown["run_with"], action.runner());
            for name in placeholders(&action.path) {
                assert!(shown["arguments"]["properties"][name].is_object(), "{}: {name}", action.name);
            }
        }
        let list = me.ok("find_actions", json!({})).await;
        assert!(list["actions"]["payroll"].as_array().unwrap().len() > 20);
    });
}
