//! Turns the ledger and the reports into text that can be compared.
use chrono::NaiveDate;
use konto_core::services::annual_report_service::AnnualReportService;
use konto_core::services::cash_flow_service::CashFlowService;
use konto_core::services::dashboard_charts_service::DashboardChartsService;
use konto_core::services::fiscal_year_service::FiscalYearService;
use konto_core::services::report_service::ReportService;
use konto_core::services::settings_service::SettingsService;
use konto_db::entities::{account, company_setting, journal_entry, journal_line};
use sea_orm::*;
use serde::Serialize;
use std::collections::HashMap;
use std::fmt::Write;

fn year(y: i32) -> (NaiveDate, NaiveDate) {
    (NaiveDate::from_ymd_opt(y, 1, 1).unwrap(), NaiveDate::from_ymd_opt(y, 12, 31).unwrap())
}

/// Every line of every entry. Entries of one day are sorted by their text.
pub async fn journal(db: &DatabaseConnection) -> String {
    let accounts = account::Entity::find().all(db).await.unwrap();
    let numbers: HashMap<_, _> = accounts.into_iter().map(|a| (a.id, a.number)).collect();
    let entries = journal_entry::Entity::find().find_with_related(journal_line::Entity);
    let mut texts: Vec<String> = Vec::new();
    for (entry, lines) in entries.all(db).await.unwrap() {
        let mut lines: Vec<String> = lines
            .iter()
            .map(|l| {
                format!(
                    "  {} {:.2} {:.2} {} {} {}\n",
                    numbers[&l.account_id],
                    l.debit_amount,
                    l.credit_amount,
                    l.vat_rate_id.as_deref().unwrap_or("-"),
                    l.currency_amount.map_or("-".into(), |a| format!("{a:.2}")),
                    l.description.as_deref().unwrap_or("-"),
                )
            })
            .collect();
        lines.sort();
        texts.push(format!(
            "{} {} {} {}\n{}",
            entry.date,
            entry.status,
            entry.description,
            entry.exchange_rate.map_or("-".into(), |r| format!("{r:.6}")),
            lines.concat()
        ));
    }
    texts.sort();
    texts.concat()
}

fn add(out: &mut String, title: &str, report: &impl Serialize) {
    // Through `Value`, which sorts the keys of maps.
    let value = serde_json::to_value(report).unwrap();
    // The day a rate was stored for differs between the stored old books and new ones.
    let text = serde_json::to_string_pretty(&value).unwrap();
    let text: Vec<&str> = text.lines().filter(|l| !l.contains("\"valid_date\"")).collect();
    writeln!(out, "== {title}\n{}", text.join("\n")).unwrap();
}

async fn ledger_reports(db: &DatabaseConnection, y: i32, out: &mut String) {
    let (from, to) = year(y);
    add(out, "trial balance", &ReportService::trial_balance(db, Some(to)).await.unwrap());
    add(out, "balance sheet", &ReportService::balance_sheet(db, to).await.unwrap());
    add(out, "profit and loss", &ReportService::profit_loss(db, from, to).await.unwrap());
    let sheet = ReportService::swiss_balance_sheet(db, to).await.unwrap();
    add(out, "balance sheet in groups", &sheet);
    let income = ReportService::swiss_income_statement(db, from, to).await.unwrap();
    add(out, "income statement in groups", &income);
}

pub async fn reports(db: &DatabaseConnection) -> String {
    let mut out = String::new();
    let (from, to) = year(2027);
    ledger_reports(db, 2027, &mut out).await;
    let mut flow = CashFlowService::cash_flow_report(db, from, to).await.unwrap();
    for section in &mut flow.sections {
        // Equal amounts come in any order, and shares of a payment are endless.
        section.items.sort_by(|a, b| a.description.cmp(&b.description));
        section.items.iter_mut().for_each(|i| i.amount = i.amount.round_dp(8).normalize());
        for total in [&mut section.inflows, &mut section.outflows, &mut section.net] {
            *total = total.round_dp(8).normalize();
        }
    }
    flow.net_change = flow.net_change.round_dp(8).normalize();
    flow.reconciliation_difference = flow.reconciliation_difference.round_dp(8).normalize();
    add(&mut out, "cash flow", &flow);
    let monthly = CashFlowService::monthly_cash_flow(db, from, to).await.unwrap();
    add(&mut out, "cash flow by month", &monthly);
    let mut overview = DashboardChartsService::overview(db, 2027).await.unwrap();
    // The current calendar year is always offered, whatever the books hold.
    overview.available_years.retain(|year| *year == 2027);
    add(&mut out, "overview", &overview);
    for method in ["effective", "flat_rate"] {
        set_vat_method(db, method).await;
        let report = ReportService::vat_report(db, from, to).await.unwrap();
        writeln!(out, "== VAT, {method}\n{report:#?}").unwrap();
    }
    set_vat_method(db, "effective").await;
    out
}

async fn set_vat_method(db: &DatabaseConnection, method: &str) {
    let mut s: company_setting::ActiveModel =
        SettingsService::get_or_create(db).await.unwrap().into();
    s.vat_method = Set(method.into());
    s.update(db).await.unwrap();
}

/// After the year-end: the journal, the reports and the annual report.
pub async fn closed(db: &DatabaseConnection) -> String {
    let mut out = journal(db).await;
    ledger_reports(db, 2027, &mut out).await;
    let (years, _) = FiscalYearService::list(db, 1, 10, None).await.unwrap();
    let id = years.into_iter().find(|y| y.name == "2027").unwrap().id;
    add(&mut out, "annual report", &AnnualReportService::build_data(db, &id).await.unwrap());
    out
}

pub async fn next_year(db: &DatabaseConnection) -> String {
    let mut out = journal(db).await;
    ledger_reports(db, 2028, &mut out).await;
    out
}

/// The content of all tables as SQL, without templates, which are not part of the books.
pub async fn dump(db: &DatabaseConnection) -> String {
    let sql = |s: String| Statement::from_string(DbBackend::Sqlite, s);
    let tables = "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' \
                  AND name NOT LIKE '%template%' AND name <> 'seaql_migrations' ORDER BY name";
    let mut out = String::new();
    for table in db.query_all(sql(tables.into())).await.unwrap() {
        let table: String = table.try_get("", "name").unwrap();
        writeln!(out, "DELETE FROM \"{table}\";").unwrap();
        let columns = db.query_all(sql(format!("PRAGMA table_info(\"{table}\")"))).await.unwrap();
        let columns: Vec<String> =
            columns.iter().map(|c| format!("\"{}\"", c.try_get::<String>("", "name").unwrap())).collect();
        let values: Vec<String> = columns.iter().map(|c| format!("quote({c})")).collect();
        let query = format!("SELECT {} AS v FROM \"{table}\" ORDER BY 1", values.join(" || ', ' || "));
        for row in db.query_all(sql(query)).await.unwrap() {
            let values: String = row.try_get("", "v").unwrap();
            writeln!(out, "INSERT INTO \"{table}\" ({}) VALUES ({values});", columns.join(", ")).unwrap();
        }
    }
    out
}
