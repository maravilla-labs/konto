//! Whole tasks with customers, projects, time, documents and payroll, as an
//! assistant does them: only through its tools, with ids from earlier answers.

use serde_json::json;

use crate::harness::*;
use crate::mcp::{assistants, Assistant};

/// Letters and invoices need the company's address.
async fn company(app: &App, me: &Assistant) {
    app.status(ADMIN, axum::http::Method::GET, "/settings").await;
    let company = json!({ "legal_name": "Muster GmbH", "street": "Musterweg 1", "postal_code": "3000", "city": "Bern", "country": "CH" });
    me.ok("change_action", json!({ "action": "update_company_settings", "arguments": company })).await;
}

fn id(value: &serde_json::Value) -> String {
    value["id"].as_str().unwrap_or_else(|| panic!("{value}")).to_string()
}

#[test]
fn from_a_new_customer_to_a_paid_invoice() {
    run(|| async {
        let app = app().await;
        let me = assistants(&app).await(ADMIN);
        company(&app, &me).await;
        let user = me.ok("company_overview", json!({})).await["user_id"].as_str().unwrap().to_string();
        me.ok("add_action", json!({ "action": "create_fiscal_year", "arguments":
            { "name": "2031", "start_date": "2031-01-01", "end_date": "2031-12-31" } })).await;

        let contact = id(&me.ok("create_contact", json!({ "contact_type": "company", "name1": "Example GmbH" })).await);
        let person = json!({ "contact_id": contact, "first_name": "Ada", "last_name": "Muster" });
        me.ok("add_action", json!({ "action": "add_contact_person", "arguments": person })).await;
        me.ok("update_contact", json!({ "contact_id": contact, "city": "Bern" })).await;
        let shown = me.ok("get_contact", json!({ "contact_id": contact })).await;
        assert_eq!((&shown["city"], &shown["name1"]), (&json!("Bern"), &json!("Example GmbH")));
        assert!(shown["persons"].to_string().contains("Muster"), "{shown}");

        let project = json!({ "name": "Website", "contact_id": contact, "invoicing_method": "hourly", "hourly_rate": 150,
                              "rounding_method": "up", "rounding_factor_minutes": 15 });
        let project = id(&me.ok("create_project", project).await);
        let phase = json!({ "project_id": project, "item_type": "phase", "name": "Design" });
        let phase = id(&me.ok("add_project_task", phase).await);
        let task = json!({ "project_id": project, "item_type": "task", "name": "Draft", "parent_id": phase, "estimated_hours": "4" });
        let task = id(&me.ok("add_project_task", task).await);
        me.ok("update_project_task", json!({ "item_id": task, "status": "in_progress" })).await;
        let plan = me.ok("project_tasks", json!({ "project_id": project })).await.to_string();
        assert!(plan.contains("Draft") && plan.contains("in_progress"), "{plan}");
        me.ok("add_action", json!({ "action": "add_project_member", "arguments": { "project_id": project, "user_id": user } })).await;
        me.ok("add_action", json!({ "action": "add_milestone", "arguments":
            { "project_id": project, "name": "Go-live", "target_date": "2031-06-30" } })).await;
        let shown = me.ok("get_project", json!({ "project_id": project })).await;
        assert_eq!(shown["contact_name"], "Example GmbH");
        assert_eq!(shown["members"][0]["user_id"], json!(user), "{shown}");
        let milestone = id(&shown["milestones"][0]);
        me.ok("change_action", json!({ "action": "reach_milestone", "arguments": { "milestone_id": milestone } })).await;

        let time = json!({ "date": "2031-03-03", "actual_minutes": 80, "description": "Sketches",
                           "project_id": project, "contact_id": contact, "task_id": task });
        let entry = id(&me.ok("log_time", time).await);
        me.ok("update_time_entry", json!({ "time_entry_id": entry, "description": "First sketches" })).await;
        for (range, count) in [(("2031-03-01", "2031-03-31"), 1), (("2031-04-01", "2031-04-30"), 0)] {
            let found = me.ok("find_time_entries", json!({ "date_from": range.0, "date_to": range.1, "search": "sketches" })).await;
            assert_eq!(found["data"].as_array().unwrap().len(), count, "{found}");
        }
        let sheet = json!({ "period_start": "2031-03-01", "period_end": "2031-03-31" });
        let sheet = me.ok("add_action", json!({ "action": "create_timesheet", "arguments": sheet })).await;
        me.ok("submit_timesheet", json!({ "timesheet_id": id(&sheet) })).await;
        let wrong = json!({ "timesheet_id": id(&sheet), "period_start": "2031-02-01", "period_end": "2031-03-31" });
        assert!(me.refused("approve_timesheet", wrong).await.contains("period_start"));
        let approved = json!({ "timesheet_id": id(&sheet), "period_start": "2031-03-01", "period_end": "2031-03-31" });
        assert_eq!(me.ok("approve_timesheet", approved).await["status"], "approved");

        me.ok("set_time_status", json!({ "time_entry_id": entry, "status": "done" })).await;
        let accounts = me.ok("find_accounts", json!({ "search": "3400" })).await;
        let options = me.ok("booking_options", json!({})).await;
        let vat = options["vat_rates"].as_array().unwrap().iter()
            .find(|r| r["vat_type"] == "output" && r["rate"].to_string().contains("8.1")).unwrap();
        let from_time = json!({ "time_entry_ids": [entry], "contact_id": contact, "project_id": project,
                                "account_id": id(&accounts[0]), "hourly_rate": "150" });
        let own = me.ok("find_time_entries", json!({ "user_id": user })).await;
        let other = me.ok("find_time_entries", json!({ "user_id": "nobody" })).await;
        assert_eq!((own["data"].as_array().unwrap().len(), other["data"].as_array().unwrap().len()), (1, 0), "{own}");
        let draft = me.ok("create_invoice_from_time", from_time).await;
        let invoice = draft["id"].as_str().or(draft["invoice_id"].as_str()).unwrap_or_else(|| panic!("{draft}")).to_string();
        // Swiss books: the standard rate, and the day worked as delivery date.
        let made = me.ok("get_invoice", json!({ "invoice_id": invoice })).await;
        assert_eq!(made["lines"][0]["vat_rate_id"], json!(id(vat)), "{made}");
        assert_eq!(made["service_date"], "2031-03-03", "{made}");
        // An hour and a half after rounding.
        let change = json!({ "invoice_id": invoice, "contact_id": contact, "issue_date": "2031-03-31", "due_date": "2031-04-30",
            "lines": [{ "description": "Design", "quantity": "1.5", "unit_price": "150", "vat_rate_id": id(vat) }] });
        assert!(made["subtotal"].as_str().unwrap().starts_with("225"), "{made}");
        me.ok("update_invoice_draft", change).await;
        let shown = me.ok("get_invoice", json!({ "invoice_id": invoice })).await;
        let total = shown["total"].clone();
        me.ok("issue_invoice", json!({ "invoice_id": invoice, "recipient": "Example GmbH", "total": total })).await;
        let bank = json!({ "name": "Main", "bank_name": "Musterbank", "iban": "CH9300762011623852957", "currency_id": "cur-chf",
                           "account_id": id(&me.ok("find_accounts", json!({ "search": "1020" })).await[0]), "is_default": true });
        let bank = me.ok("add_action", json!({ "action": "create_bank_account", "arguments": bank })).await;
        let payment = json!({ "invoice_id": invoice, "payer": "Example GmbH", "amount": total, "payment_date": "2031-04-15",
                              "bank_account_id": id(&bank) });
        me.ok("record_invoice_payment", payment).await;
        assert_eq!(me.ok("get_invoice", json!({ "invoice_id": invoice })).await["status"], "paid");
        let report = me.ok("report", json!({ "report": "vat", "from_date": "2031-01-01", "to_date": "2031-03-31" })).await;
        assert!(report.to_string().contains("225"), "{report}");

        // The whole return comes back as a file to save.
        let xml = json!({ "from_date": "2031-01-01", "to_date": "2031-03-31", "type_of_submission": 1, "total_consideration": 225 });
        let answer = me.tool("read_action", json!({ "action": "vat_xml", "arguments": xml })).await;
        let shown = answer.to_string();
        assert!(shown.contains("eCH-0217") || shown.contains("ech/xmlns") || shown.contains("company"), "{shown}");
    });
}

#[test]
fn offers_and_documents() {
    run(|| async {
        let app = app().await;
        let of = assistants(&app).await;
        company(&app, &of(ADMIN)).await;
        let me = of(ACCOUNTANT);
        let contact = id(&me.ok("create_contact", json!({ "contact_type": "company", "name1": "Example GmbH" })).await);
        let lines = json!([{ "description": "Concept", "quantity": "2", "unit_price": "500", "discount_pct": "10" }]);
        let offer = json!({ "doc_type": "offer", "title": "New website", "contact_id": contact, "lines": lines });
        let offer = id(&me.ok("create_document", offer).await);
        let change = json!({ "document_id": offer, "title": "Newer website" });
        me.ok("change_action", json!({ "action": "update_document", "arguments": change })).await;
        let shown = me.ok("read_action", json!({ "action": "get_document", "arguments": { "document_id": offer } })).await;
        // What was not mentioned is still there.
        assert_eq!(shown["title"], "Newer website");
        assert!(shown["total"].as_str().unwrap().starts_with("900"), "{shown}");
        assert!(shown["content_json"].as_str().unwrap().contains("Concept"), "{shown}");

        let pdf = me.tool("read_action", json!({ "action": "document_pdf", "arguments": { "document_id": offer } })).await;
        let link = pdf["content"].as_array().unwrap().last().unwrap();
        assert_eq!(link["uri"], format!("konto://document_pdf/{offer}"), "{pdf}");
        assert_eq!(pdf["content"][2]["type"], "image");
        let read = json!({ "jsonrpc": "2.0", "id": 1, "method": "resources/read", "params": { "uri": link["uri"] } });
        assert_eq!(me.send(read).await.1["result"]["contents"][0]["mimeType"], "application/pdf");

        let send = |title: &str| json!({ "action": "mark_document_sent", "arguments": { "document_id": offer, "title": title, "total": "900" } });
        assert!(me.refused("final_action", send("New website")).await.contains("title"));
        me.ok("final_action", send("Newer website")).await;
        let accept = json!({ "document_id": offer, "title": "Newer website" });
        me.ok("final_action", json!({ "action": "accept_document", "arguments": accept })).await;
        let next = json!({ "document_id": offer, "target_type": "sow" });
        assert_eq!(me.ok("add_action", json!({ "action": "convert_document", "arguments": next })).await["doc_type"], "sow");
    });
}

#[test]
fn a_month_of_salaries() {
    run(|| async {
        let app = app().await;
        let of = assistants(&app).await;
        let me = of(ADMIN);
        company(&app, &me).await;
        let change = json!({ "action": "update_company_settings", "arguments": { "phone": "+41 31 000 00 00" } });
        me.ok("change_action", change).await;
        assert_eq!(me.ok("read_action", json!({ "action": "company_settings" })).await["city"], "Bern");
        me.ok("add_action", json!({ "action": "create_fiscal_year", "arguments":
            { "name": "2031", "start_date": "2031-01-01", "end_date": "2031-12-31" } })).await;
        me.ok("add_action", json!({ "action": "create_payroll_year", "arguments": { "year": 2031 } })).await;

        let person = json!({ "first_name": "Ada", "last_name": "Muster", "ahv_number": "756.1234.5678.97", "date_of_birth": "1990-05-05",
            "street": "Musterweg 2", "postal_code": "3000", "city": "Bern", "iban": "CH9300762011623852957",
            "employment_start": "2030-01-01", "gross_monthly_salary": "6000" });
        let mut login = person.clone();
        login["create_user"] = json!(true);
        assert!(me.refused("add_action", json!({ "action": "create_employee", "arguments": login })).await.contains("create_user"));
        let employee = id(&me.ok("add_action", json!({ "action": "create_employee", "arguments": person })).await["employee"]);
        let raise = json!({ "action": "update_employee", "arguments": { "employee_id": employee, "gross_monthly_salary": 6500 } });
        me.ok("change_action", raise).await;
        let shown = me.ok("read_action", json!({ "action": "get_employee", "arguments": { "employee_id": employee } })).await;
        assert_eq!((shown["gross_monthly_salary"].as_f64(), &shown["last_name"]), (Some(6500.0), &json!("Muster")));

        let run = me.ok("add_action", json!({ "action": "create_payroll_run", "arguments": { "month": 3, "year": 2031 } })).await;
        let run = id(&run);
        let one = json!({ "payroll_run_id": run });
        me.ok("change_action", json!({ "action": "calculate_payroll_run", "arguments": one })).await;
        let thirteenth = |amount: serde_json::Value| json!({ "action": "set_thirteenth_salary", "arguments":
            { "payroll_run_id": run, "employee_id": employee, "amount": amount } });
        assert!(me.refused("change_action", thirteenth(json!(500))).await.contains("13th"));
        let agreed = json!({ "action": "update_employee", "arguments": { "employee_id": employee, "annual_salary_13th": true } });
        me.ok("change_action", agreed).await;
        let when = json!({ "action": "update_payroll_settings", "arguments": { "year": 2031, "thirteenth_payment": "monthly" } });
        let set = me.ok("change_action", when).await;
        assert_eq!((&set["thirteenth_payment"], set["ahv_allowance_year"].as_f64()), (&json!("monthly"), Some(16800.0)));
        me.ok("change_action", thirteenth(json!(500))).await;
        let shown = me.ok("get_payroll_run", one.clone()).await;
        let line = &shown["lines"][0];
        assert_eq!(line["details"]["thirteenth"]["calculated"].as_f64(), Some(541.67), "{line}");
        assert_eq!(line["gross_salary"].as_f64(), Some(7000.0));
        let total = shown["run"]["total_net"].clone();
        let with = |total: &serde_json::Value| json!({ "payroll_run_id": run, "total_net": total });
        let approve = |total: &serde_json::Value| json!({ "action": "approve_payroll_run", "arguments": with(total) });
        assert!(me.refused("final_action", approve(&json!("1.00"))).await.contains("total_net"));
        me.ok("final_action", approve(&total)).await;
        me.ok("change_action", json!({ "action": "create_payouts", "arguments": one })).await;
        let payouts = me.ok("read_action", json!({ "action": "list_payouts", "arguments": one })).await;
        assert_eq!(payouts["total"], 1, "{payouts}");
        let paid = json!({ "action": "mark_all_payouts_paid", "arguments": with(&total) });
        me.ok("final_action", paid).await;
        // Preparing them again would pay everybody twice.
        let again = me.refused("change_action", json!({ "action": "create_payouts", "arguments": one })).await;
        assert!(again.contains("409"), "{again}");
        let slip = json!({ "action": "payslip_pdf", "arguments": { "payroll_run_id": run, "employee_id": employee } });
        let slip = me.tool("read_action", slip).await;
        assert!(slip.to_string().contains(&format!("konto://payslip_pdf/{run}~{employee}")), "{}", slip["content"][1]);

        // Salaries stay with those who may see them.
        for user in [ACCOUNTANT, EMPLOYEE] {
            let refused = of(user).refused("read_action", json!({ "action": "find_employees" })).await;
            assert!(refused.starts_with("Not allowed"), "{user}: {refused}");
        }
        let auditor = of(AUDITOR);
        auditor.ok("read_action", json!({ "action": "find_employees" })).await;
        let refused = auditor.refused("final_action", json!({ "action": "mark_payroll_run_paid", "arguments": with(&total) })).await;
        assert!(refused.starts_with("Not allowed"), "{refused}");
    });
}
