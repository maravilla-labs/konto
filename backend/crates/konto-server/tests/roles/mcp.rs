//! The address for assistants, over a real connection: its tools call the
//! server they belong to.

use axum::http::{Method, StatusCode};
use konto_server::startup::serve;
use serde_json::{json, Value};

use crate::harness::*;

pub struct Assistant {
    pub address: String,
    pub token: String,
}

impl Assistant {
    pub async fn send(&self, message: Value) -> (StatusCode, Value) {
        let request = reqwest::Client::builder().no_proxy().build().unwrap().post(&self.address);
        let answer = request.bearer_auth(&self.token).json(&message).send().await.unwrap();
        (answer.status(), answer.json().await.unwrap_or_default())
    }

    pub async fn tool(&self, name: &str, arguments: Value) -> Value {
        let params = json!({ "name": name, "arguments": arguments });
        self.send(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params })).await.1["result"].clone()
    }

    /// The data of an answer that must not be a refusal.
    pub async fn ok(&self, name: &str, arguments: Value) -> Value {
        let answer = self.tool(name, arguments.clone()).await;
        assert!(answer["isError"].is_null(), "{name} {arguments}: {answer}");
        serde_json::from_str(answer["content"][1]["text"].as_str().unwrap()).unwrap()
    }

    /// The reason of a refusal.
    pub async fn refused(&self, name: &str, arguments: Value) -> String {
        let answer = self.tool(name, arguments.clone()).await;
        assert_eq!(answer["isError"], true, "{name} {arguments}: {answer}");
        answer["content"][0]["text"].as_str().unwrap().to_string()
    }
}

/// The address for assistants, for one user after another.
pub async fn assistants(app: &App) -> impl Fn(&str) -> Assistant {
    let port = serve(app.router.clone(), "127.0.0.1", 0).await;
    let tokens: Vec<(&str, String)> =
        [ADMIN, ACCOUNTANT, AUDITOR, EMPLOYEE].into_iter().map(|user| (user, app.token(user))).collect();
    move |user| {
        let token = tokens.iter().find(|(name, _)| *name == user).unwrap().1.clone();
        Assistant { address: format!("http://127.0.0.1:{port}/api/v1/mcp"), token }
    }
}

#[test]
fn an_assistant_works_as_the_person_who_let_it_in() {
    run(|| async {
        let app = app().await;
        let port = serve(app.router.clone(), "127.0.0.1", 0).await;
        let address = format!("http://127.0.0.1:{port}/api/v1/mcp");
        let of = |user: &str| Assistant { address: address.clone(), token: app.token(user) };
        let accountant = of(ACCOUNTANT);

        let hello = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-11-25" } });
        assert_eq!(accountant.send(hello.clone()).await.1["result"]["serverInfo"]["name"], "konto");
        let stranger = Assistant { address: address.clone(), token: "wrong".into() };
        assert_eq!(stranger.send(hello).await.0, StatusCode::UNAUTHORIZED);
        let note = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        assert_eq!(accountant.send(note).await.0, StatusCode::ACCEPTED);
        let list = accountant.send(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })).await.1;
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 83);
        assert!(!list.to_string().contains("on this computer"));

        let contact = json!({ "contact_type": "company", "name1": "Example GmbH" });
        let made = accountant.tool("create_contact", contact.clone()).await;
        assert!(made["isError"].is_null(), "{made}");
        assert!(made["content"][0]["text"].as_str().unwrap().contains("at http://localhost"));
        let found = accountant.tool("find_contacts", json!({ "search": "Example" })).await;
        assert!(found["content"][1]["text"].as_str().unwrap().contains("Example GmbH"));

        // The role in the database decides, not the token.
        for (user, tool, given) in [(AUDITOR, "create_contact", contact.clone()), (EMPLOYEE, "find_contacts", json!({}))] {
            let refused = of(user).tool(tool, given).await;
            assert_eq!(refused["isError"], true, "{user}: {refused}");
            assert!(refused["content"][0]["text"].as_str().unwrap().starts_with("Not allowed"), "{refused}");
        }

        // A key that may only read lets an assistant in, but not change anything.
        let body = json!({ "name": "Assistant", "read_only": true });
        let (_, made) = app.call(ACCOUNTANT, Method::POST, "/api-keys", Some(body)).await;
        let reader = Assistant { address: address.clone(), token: made["key"].as_str().unwrap().into() };
        assert!(reader.tool("find_contacts", json!({})).await["isError"].is_null());
        let refused = reader.tool("create_contact", contact.clone()).await;
        assert_eq!(refused["isError"], true);
        assert!(refused["content"][0]["text"].as_str().unwrap().contains("only given permission to read"), "{refused}");

        let page = accountant.tool("open_in_konto", json!({ "page": "dashboard" })).await;
        assert!(page["content"][1]["text"].as_str().unwrap().contains("http://localhost/dashboard"), "{page}");
        // A path would mean a file on the server.
        let file = json!({ "target": "project", "target_id": "p1", "path": "/etc/hosts" });
        assert_eq!(accountant.tool("attach_file", file).await["isError"], true);

        // A process knows the address of one server only, so no test of its own.
        records_the_total_of_a_receipt(&app, &accountant).await;
    });
}

/// People give the total of the receipt. Entered on the screen, an amount is
/// without VAT, as before.
async fn records_the_total_of_a_receipt(app: &App, me: &Assistant) {
    let result = |answer: Value| -> Value {
        assert!(answer["isError"].is_null(), "{answer}");
        serde_json::from_str(answer["content"][1]["text"].as_str().unwrap()).unwrap()
    };
    let cents = |value: &Value| (value.to_string().trim_matches('"').parse::<f64>().unwrap() * 100.0).round() as i64;
    for (code, rate) in [("V26", 2.6), ("V38", 3.8)] {
        let new = json!({ "code": code, "name": code, "rate": rate, "vat_type": "input", "vat_category": "standard" });
        app.create(ADMIN, "/vat-rates", new).await;
    }
    let options = result(me.tool("booking_options", json!({})).await);
    let rate = |wanted: &str, category: bool| {
        let all = options["vat_rates"].as_array().unwrap().iter();
        all.clone().find(|r| r["vat_type"] == "input" && cents(&r["rate"]) == cents(&json!(wanted)) && (r["vat_category"] == "acquisition") == category)
            .unwrap_or_else(|| panic!("no input rate {wanted}"))["id"].clone()
    };
    let draft = |amount: &str, vat: Value| json!({ "description": "Receipt", "amount": amount, "currency_id": "cur-chf",
        "expense_date": "2031-02-01", "vat_rate_id": vat });

    // Every one is another purchase, or the second of a date and total is refused.
    let again = |mut draft: Value| {
        draft["another_one"] = json!(true);
        draft
    };

    let mut checked = 0;
    for (vat, percent) in [("8.1", 810), ("2.6", 260), ("3.8", 380)] {
        let rate = rate(vat, false);
        for total in ["108.10", "42.00", "0.01", "0.05", "19.95", "99999.99"] {
            let made = result(me.tool("create_expense_draft", again(draft(total, rate.clone()))).await);
            let (net, tax, sum) = (cents(&made["amount"]), cents(&made["vat_amount"]), cents(&made["total"]));
            assert_eq!((sum, net + tax), (cents(&json!(total)), sum), "{vat} {total}: {made}");
            assert_eq!(tax, (sum as f64 * percent as f64 / (10000 + percent) as f64).round() as i64, "{vat} {total}: {made}");
            checked += 1;
        }
    }
    assert_eq!(checked, 18);
    let made = result(me.tool("create_expense_draft", again(draft("108.10", rate("8.1", false)))).await);
    assert_eq!((cents(&made["amount"]), cents(&made["vat_amount"])), (10000, 810), "{made}");
    for vat in [Value::Null, rate("8.1", true)] {
        let made = result(me.tool("create_expense_draft", again(draft("108.10", vat))).await);
        assert_eq!((cents(&made["amount"]), cents(&made["vat_amount"]), cents(&made["total"])), (10810, 0, 10810), "{made}");
    }

    let screen = app.call(ACCOUNTANT, Method::POST, "/expenses", Some(draft("100.00", rate("8.1", false)))).await.1;
    assert_eq!((cents(&screen["amount"]), cents(&screen["vat_amount"]), cents(&screen["total"])), (10000, 810, 10810), "{screen}");
}
