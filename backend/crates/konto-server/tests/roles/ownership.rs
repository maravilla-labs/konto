use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use konto_db::entities::{employee, payroll_run, payroll_run_line, time_entry};
use sea_orm::{ConnectionTrait, EntityTrait};
use serde_json::{json, Value};

use crate::harness::*;

const G: Method = Method::GET;
const P: Method = Method::POST;
const U: Method = Method::PUT;
const D: Method = Method::DELETE;

fn total(list: &Value) -> usize {
    list.as_array().or_else(|| list["data"].as_array()).unwrap().len()
}

#[test]
fn time_entries_of_others_are_out_of_reach() {
    run(|| async {
        let app = app().await;
        // Somebody else's user id in the body is ignored.
        let mut body = time_entry();
        body["user_id"] = json!(COLLEAGUE);
        body["flat_amount"] = json!("9999");
        let own = app.create(EMPLOYEE, "/time-entries", body).await;
        let entry = time_entry::Entity::find_by_id(&own).one(&app.state.db).await.unwrap().unwrap();
        assert_eq!(entry.user_id.as_deref(), Some(EMPLOYEE));
        assert_eq!(entry.flat_amount, None);

        let other = app.create(COLLEAGUE, "/time-entries", time_entry()).await;
        let (_, list) = app.call(EMPLOYEE, G, "/time-entries", None).await;
        assert_eq!(total(&list), 1);
        let (_, list) = app.call(ACCOUNTANT, G, "/time-entries", None).await;
        assert_eq!(total(&list), 2);

        let path = format!("/time-entries/{other}");
        let to = |status: &str| Some(json!({ "status": status }));
        let change = Some(json!({ "actual_minutes": 1 }));
        for (method, path, body) in [
            (G, path.clone(), None),
            (U, path.clone(), change.clone()),
            (U, format!("{path}/transition"), to("in_progress")),
            (D, path.clone(), None),
        ] {
            let (status, answer) = app.call(EMPLOYEE, method.clone(), &path, body).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}");
            // The same answer as for an id that does not exist.
            if method == G {
                let (_, missing) = app.call(EMPLOYEE, G, "/time-entries/none", None).await;
                assert_eq!(answer, missing);
            }
        }

        let path = format!("/time-entries/{own}");
        assert_eq!(app.call(EMPLOYEE, U, &path, change.clone()).await.0, StatusCode::OK);
        let transition = format!("{path}/transition");
        for status in ["in_progress", "done"] {
            let answer = app.call(EMPLOYEE, U, &transition, to(status)).await;
            assert_eq!(answer.0, StatusCode::OK, "{status}: {}", answer.1);
        }
        let answer = app.call(EMPLOYEE, U, &transition, to("invoiced")).await;
        assert_eq!(answer.0, StatusCode::FORBIDDEN);
        // Once billed, the entry is evidence for an invoice.
        app.state.db.execute_unprepared("UPDATE time_entries SET billed = 1").await.unwrap();
        assert_eq!(app.call(EMPLOYEE, U, &path, change).await.0, StatusCode::FORBIDDEN);
        assert_eq!(app.status(EMPLOYEE, D, &path).await, StatusCode::FORBIDDEN);
    });
}

#[test]
fn timesheets_of_others_are_out_of_reach_and_nobody_approves_their_own() {
    run(|| async {
        let app = app().await;
        let own = app.create(EMPLOYEE, "/timesheets", timesheet()).await;
        let other = app.create(COLLEAGUE, "/timesheets", timesheet()).await;

        // `search` carries a user id here and must not widen the list.
        for query in ["", "?search=u-colleague"] {
            let (_, list) = app.call(EMPLOYEE, G, &format!("/timesheets{query}"), None).await;
            assert_eq!(total(&list), 1);
            assert!(list.to_string().contains(&own));
        }
        let path = format!("/timesheets/{other}");
        assert_eq!(app.status(EMPLOYEE, G, &path).await, StatusCode::NOT_FOUND);
        assert_eq!(app.call(EMPLOYEE, U, &path, Some(json!({}))).await.0, StatusCode::NOT_FOUND);
        assert_eq!(app.status(EMPLOYEE, P, &format!("{path}/submit")).await, StatusCode::NOT_FOUND);
        assert_eq!(app.status(EMPLOYEE, D, &path).await, StatusCode::NOT_FOUND);

        let path = format!("/timesheets/{own}");
        assert_eq!(app.status(EMPLOYEE, P, &format!("{path}/submit")).await, StatusCode::OK);
        assert_eq!(app.status(EMPLOYEE, P, &format!("{path}/approve")).await, StatusCode::FORBIDDEN);
        assert_eq!(app.status(ACCOUNTANT, P, &format!("{path}/approve")).await, StatusCode::OK);

        let mine = app.create(ACCOUNTANT, "/timesheets", timesheet()).await;
        app.status(ACCOUNTANT, P, &format!("/timesheets/{mine}/submit")).await;
        let approve = format!("/timesheets/{mine}/approve");
        assert_eq!(app.status(ACCOUNTANT, P, &approve).await, StatusCode::FORBIDDEN);
        assert_eq!(app.status(ADMIN, P, &approve).await, StatusCode::OK);
    });
}

#[test]
fn expenses_and_receipts_of_others_are_out_of_reach() {
    run(|| async {
        let app = app().await;
        // expense_receipt refers to a table "expense" that does not exist, so
        // storing a receipt there fails while foreign keys are checked.
        app.state.db.execute_unprepared("PRAGMA foreign_keys = OFF").await.unwrap();
        let own = app.create(EMPLOYEE, "/expenses", expense()).await;
        let other = app.create(COLLEAGUE, "/expenses", expense()).await;

        let (_, list) = app.call(EMPLOYEE, G, "/expenses", None).await;
        assert_eq!(total(&list), 1);
        let csv = Request::get("/api/v1/expenses?format=csv")
            .header(header::AUTHORIZATION, format!("Bearer {}", app.token(EMPLOYEE)))
            .body(Body::empty())
            .unwrap();
        let csv = String::from_utf8(app.send(csv).await.1).unwrap();
        assert_eq!(csv.matches("Train ticket").count(), 1, "{csv}");

        let path = format!("/expenses/{other}");
        assert_eq!(app.upload(COLLEAGUE, &format!("{path}/receipt"), "a.pdf").await.0, StatusCode::OK);
        let (status, receipt) = app.upload(COLLEAGUE, &format!("{path}/receipts"), "b.pdf").await;
        assert_eq!(status, StatusCode::OK);
        let receipt = format!("/expenses/receipts/{}", receipt["id"].as_str().unwrap());

        for (method, path) in [
            (G, path.clone()),
            (D, path.clone()),
            (G, format!("{path}/receipt")),
            (G, format!("{path}/receipts")),
            (G, format!("{receipt}/download")),
            (D, receipt.clone()),
        ] {
            let status = app.status(EMPLOYEE, method.clone(), &path).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}");
        }
        assert_eq!(app.call(EMPLOYEE, U, &path, Some(expense())).await.0, StatusCode::NOT_FOUND);
        for kind in ["receipt", "receipts"] {
            let answer = app.upload(EMPLOYEE, &format!("{path}/{kind}"), "c.pdf").await;
            assert_eq!(answer.0, StatusCode::NOT_FOUND);
        }
        for user in [COLLEAGUE, ACCOUNTANT, AUDITOR] {
            assert_eq!(app.status(user, G, &format!("{path}/receipt")).await, StatusCode::OK);
            assert_eq!(app.status(user, G, &format!("{receipt}/download")).await, StatusCode::OK);
        }

        let path = format!("/expenses/{own}");
        assert_eq!(app.call(EMPLOYEE, U, &path, Some(expense())).await.0, StatusCode::OK);
        assert_eq!(app.status(EMPLOYEE, P, &format!("{path}/approve")).await, StatusCode::FORBIDDEN);
        // After approval the expense and its receipts are part of the books.
        let (_, receipt) = app.upload(EMPLOYEE, &format!("{path}/receipts"), "d.pdf").await;
        app.state.db.execute_unprepared("UPDATE expenses SET status = 'approved'").await.unwrap();
        let receipt = format!("/expenses/receipts/{}", receipt["id"].as_str().unwrap());
        assert_eq!(app.status(EMPLOYEE, G, &path).await, StatusCode::OK);
        assert_eq!(app.status(EMPLOYEE, D, &receipt).await, StatusCode::FORBIDDEN);
        assert_eq!(app.status(EMPLOYEE, D, &path).await, StatusCode::FORBIDDEN);
        assert_eq!(app.upload(EMPLOYEE, &format!("{path}/receipt"), "e.pdf").await.0, StatusCode::FORBIDDEN);
    });
}

#[test]
fn employee_lookups_carry_no_money() {
    run(|| async {
        let app = app().await;
        let project = json!({ "name": "Website", "budget_amount": "77777", "hourly_rate": "77777",
                              "description": "77777" });
        let id = app.create(ADMIN, "/projects", project).await;
        let kind = json!({ "name": "Consulting", "unit_type": "hour", "default_rate": "77777" });
        let kind = app.create(ADMIN, "/activity-types", kind).await;
        let assigned = json!({ "activity_type_id": kind, "rate": "77777" });
        app.create(ADMIN, &format!("/projects/{id}/activity-types"), assigned).await;
        let item = json!({ "name": "Phase", "item_type": "phase", "budget_amount": "77777" });
        let phase = app.create(ADMIN, &format!("/projects/{id}/items"), item).await;
        let task = json!({ "name": "Task", "item_type": "task", "parent_id": phase, "budget_amount": "77777" });
        app.create(ADMIN, &format!("/projects/{id}/items"), task).await;

        for path in [
            "/projects".to_string(),
            "/activity-types".to_string(),
            format!("/projects/{id}/activity-types"),
            format!("/projects/{id}/items"),
        ] {
            let (_, full) = app.call(ACCOUNTANT, G, &path, None).await;
            assert!(full.to_string().contains("77777"), "{path}: {full}");
            let (status, reduced) = app.call(EMPLOYEE, G, &path, None).await;
            assert_eq!(status, StatusCode::OK);
            assert!(total(&reduced) > 0 && !reduced.to_string().contains("77777"), "{path}: {reduced}");
        }
    });
}

#[test]
fn payslips_only_through_the_own_employee_record_and_only_when_approved() {
    run(|| async {
        let app = app().await;
        let person = |first: &str| {
            json!({ "first_name": first, "last_name": "Muster", "ahv_number": "756.1234.5678.97",
                    "date_of_birth": "1990-01-01", "street": "Musterweg 1", "postal_code": "3000",
                    "city": "Bern", "iban": "CH9300762011623852957", "employment_start": "2026-01-01",
                    "gross_monthly_salary": 5000.0, "canton": "BE" })
        };
        let hire = async |body: Value| {
            let (_, json) = app.call(ADMIN, P, "/employees", Some(body)).await;
            json["employee"]["id"].as_str().unwrap_or_else(|| panic!("{json}")).to_string()
        };
        let own = hire(person("Eva")).await;
        let other = hire(person("Carl")).await;
        let db = &app.state.db;
        for (user, employee) in [(EMPLOYEE, &own), (COLLEAGUE, &other)] {
            let sql = format!("UPDATE employees SET user_id = '{user}' WHERE id = '{employee}'");
            db.execute_unprepared(&sql).await.unwrap();
        }
        assert_eq!(employee::Entity::find().all(db).await.unwrap().len(), 2);

        // The payslip prints the company address; reading the settings creates them.
        app.status(ADMIN, G, "/settings").await;
        let run = app.create(ADMIN, "/payroll-runs", json!({ "month": 1, "year": 2027 })).await;
        let answer = app.call(ADMIN, P, &format!("/payroll-runs/{run}/calculate"), None).await;
        assert_eq!(answer.0, StatusCode::OK, "{}", answer.1);
        assert_eq!(payroll_run_line::Entity::find().all(db).await.unwrap().len(), 2);

        let pdf = |employee: &str| format!("/auth/me/payslips/{run}/{employee}");
        assert_eq!(app.call(EMPLOYEE, G, "/auth/me/payslips", None).await.1, json!([]));
        assert_eq!(app.status(EMPLOYEE, G, &pdf(&own)).await, StatusCode::NOT_FOUND);

        db.execute_unprepared("UPDATE payroll_runs SET status = 'approved'").await.unwrap();
        assert!(payroll_run::Entity::find_by_id(&run).one(db).await.unwrap().is_some());
        let (_, list) = app.call(EMPLOYEE, G, "/auth/me/payslips", None).await;
        assert_eq!(total(&list), 1);
        assert_eq!(list[0]["employee_id"], json!(own));
        assert_eq!(app.status(EMPLOYEE, G, &pdf(&own)).await, StatusCode::OK);
        assert_eq!(app.status(EMPLOYEE, G, &pdf(&other)).await, StatusCode::NOT_FOUND);
        // No employee record, no payslips; the admin uses the payroll screens.
        assert_eq!(app.call(ADMIN, G, "/auth/me/payslips", None).await.1, json!([]));
    });
}
