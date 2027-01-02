//! Payment files (pain.001) for payroll and expenses against a migrated database.
//! Names are invented; IBANs and references are the published examples.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use chrono::{Local, NaiveDate, Utc};
use konto_core::services::contact_service::ContactService;
use konto_core::services::expense_payment_service::{ExpensePaymentService, ExportRequest};
use konto_core::services::expense_service::ExpenseService;
use konto_core::services::pain_001_service::Pain001Service;
use konto_core::services::payout_service::PayoutService;
use konto_core::services::payroll_run_service::PayrollRunService;
use konto_core::services::settings_service::SettingsService;
use konto_db::entities::{bank_account, company_setting, currency, expense, payroll_setting};
use konto_migration::Migrator;
use rust_decimal::Decimal;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

const IBAN: &str = "CH9300762011623852957";
const QR_IBAN: &str = "CH44 3199 9123 0008 8901 2";
const QRR: &str = "21 00000 00003 13947 14300 09017";

async fn setup() -> DatabaseConnection {
    let mut opts = ConnectOptions::new("sqlite::memory:");
    opts.max_connections(1);
    let db = Database::connect(opts).await.unwrap();
    Migrator::up(&db, None).await.unwrap();
    let mut s: company_setting::ActiveModel =
        SettingsService::get_or_create(&db).await.unwrap().into();
    s.legal_name = Set("Muster & Söhne GmbH".into());
    s.street = Set("Musterweg 1".into());
    s.postal_code = Set("3000".into());
    s.city = Set("Bern".into());
    s.update(&db).await.unwrap();
    let now = Utc::now().naive_utc();
    bank_account::ActiveModel {
        id: Set("bank".into()),
        name: Set("Main".into()),
        bank_name: Set("Musterbank".into()),
        iban: Set("CH93 0076 2011 6238 5295 7".into()),
        bic: Set(None),
        currency_id: Set(None),
        account_id: Set(None),
        qr_iban: Set(None),
        is_default: Set(true),
        created_at: Set(now),
        updated_at: Set(now),
    }
    .insert(&db)
    .await
    .unwrap();
    db
}

async fn exec(db: &DatabaseConnection, sql: &str) {
    db.execute_unprepared(sql).await.unwrap();
}

async fn supplier(db: &DatabaseConnection, name: &str, country: Option<&str>, iban: &str) -> String {
    let n = || None;
    let c = ContactService::create(
        db, "supplier", name, n(), n(), n(), Some("Dorfstrasse 5\nPostfach".into()),
        Some("8000".into()), Some("Zürich".into()), country.map(String::from), n(), n(), n(), n(),
        n(), n(), n(), n(), n(), n(), None, n(), n(), n(), n(), n(), n(), n(),
    )
    .await
    .unwrap();
    ContactService::set_iban(db, &c.id, iban).await.unwrap().id
}

/// An approved bill; approval itself (the booking) is not what is tested here.
async fn bill(db: &DatabaseConnection, contact: &str, code: &str, cents: i64, reference: &str) -> String {
    let money = currency::Entity::find().filter(currency::Column::Code.eq(code));
    let money = money.one(db).await.unwrap().unwrap().id;
    let date = NaiveDate::from_ymd_opt(2027, 1, 5).unwrap();
    let e = ExpenseService::create(
        db, Some(contact.into()), None, "Bill", Decimal::new(cents, 2), &money, None, date, None,
        None, None,
    )
    .await
    .unwrap();
    let e = ExpensePaymentService::set_details(db, &e.id, None, Some(reference)).await.unwrap();
    let payee = ContactService::get_by_id(db, contact).await.unwrap();
    let mut e: expense::ActiveModel = e.into();
    e.status = Set("approved".into());
    e.approved_iban = Set(payee.iban);
    e.update(db).await.unwrap().id
}

fn request(ids: &[&String], repeat_confirmed: bool) -> ExportRequest {
    ExportRequest {
        expense_ids: ids.iter().map(|s| s.to_string()).collect(),
        bank_account_id: "bank".into(),
        execution_date: Local::now().date_naive(),
        repeat_confirmed,
        confirmed_ibans: Default::default(),
    }
}

async fn problem(db: &DatabaseConnection, id: &str) -> Option<&'static str> {
    let open = ExpensePaymentService::list_open(db).await.unwrap();
    let row = open.into_iter().find(|o| o.expense.id == id).unwrap();
    row.payment.err().map(|e| e.code())
}

/// Validates against the official schema when `KONTO_PAIN001_XSD` points at it.
/// xmllint cannot read one of its patterns, so that one is spelled out in a copy.
fn check_schema(xml: &[u8], name: &str) {
    let Some(xsd) = std::env::var_os("KONTO_PAIN001_XSD") else { return };
    let temp = |ext| std::env::temp_dir().join(format!("konto-{}-{name}.{ext}", std::process::id()));
    let (file, schema) = (temp("xml"), temp("xsd"));
    let text = std::fs::read_to_string(xsd).unwrap();
    let subtraction = r"[\p{IsBasicLatin}\p{IsLatin-1Supplement}\p{IsLatinExtended-A}€ȘșȚț-[\p{C}]]+";
    let plain = "[&#x20;-&#x7E;&#xA0;-&#xAC;&#xAE;-&#x17F;€ȘșȚț]+";
    std::fs::write(&schema, text.replace(subtraction, plain)).unwrap();
    std::fs::write(&file, xml).unwrap();
    let out = std::process::Command::new("xmllint")
        .args(["--nonet", "--noout", "--schema"])
        .arg(&schema)
        .arg(&file)
        .output()
        .unwrap();
    std::fs::remove_file(&file).unwrap();
    std::fs::remove_file(&schema).unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

#[tokio::test]
async fn all_kinds_of_bills_go_into_one_valid_file() {
    let db = setup().await;
    let qr = supplier(&db, "Bäckerei – Süd", None, QR_IBAN).await;
    let ch = supplier(&db, "Holz AG", Some("CH"), IBAN).await;
    let de = supplier(&db, "Beispiel GmbH", Some("de"), "DE89 3704 0044 0532 0130 00").await;
    let ids = [
        bill(&db, &qr, "CHF", 10010, QRR).await,
        bill(&db, &ch, "CHF", 2020, "RF18 5390 0754 7034").await,
        bill(&db, &ch, "CHF", 3030, "Rechnung 408\n<März>").await,
        bill(&db, &de, "EUR", 4040, "").await,
    ];
    let file = ExpensePaymentService::export(&db, request(&ids.each_ref(), false), "u").await.unwrap();
    check_schema(&file.xml, "suppliers");
    let xml = String::from_utf8(file.xml).unwrap();
    assert_eq!(xml.matches("<PmtInf>").count(), 2, "one group per currency");
    for part in [
        "<NbOfTxs>4</NbOfTxs><CtrlSum>191.00</CtrlSum>",
        "<NbOfTxs>3</NbOfTxs><CtrlSum>150.60</CtrlSum>",
        "<Prtry>QRR</Prtry></CdOrPrtry></Tp><Ref>210000000003139471430009017</Ref>",
        "<Cd>SCOR</Cd></CdOrPrtry><Issr>ISO</Issr></Tp><Ref>RF18539007547034</Ref>",
        "<Ustrd>Rechnung 408 &lt;März&gt;</Ustrd>",
        "<Nm>Bäckerei - Süd</Nm><PstlAdr><StrtNm>Dorfstrasse 5 Postfach</StrtNm>",
        "<MmbId>00762</MmbId>",
        "<BtchBookg>false</BtchBookg>",
        "<Ctry>DE</Ctry>",
    ] {
        assert!(xml.contains(part), "{part}\n{xml}");
    }
    assert_eq!(xml.matches("SEPA").count(), 1);
    assert!(!xml.contains("AdrLine"));
}

#[tokio::test]
async fn an_export_leaves_bills_unpaid_and_warns_the_second_time() {
    let db = setup().await;
    let ch = supplier(&db, "Holz AG", Some("CH"), IBAN).await;
    let a = bill(&db, &ch, "CHF", 1000, "").await;
    let b = bill(&db, &ch, "CHF", 2000, "").await;
    ExpensePaymentService::export(&db, request(&[&a, &a], false), "u").await.unwrap();

    let open = ExpensePaymentService::list_open(&db).await.unwrap();
    assert_eq!(open.len(), 2, "still unpaid");
    let exported: Vec<_> = open.iter().filter(|o| o.last_exported_at.is_some()).collect();
    assert_eq!(exported.len(), 1);
    assert_eq!(exported[0].expense.id, a);
    let number = exported[0].expense.expense_number.clone().unwrap();
    let error = ExpensePaymentService::export(&db, request(&[&a, &b], false), "u").await.err().unwrap();
    assert!(error.to_string().contains(&number), "{error}");
    let file = ExpensePaymentService::export(&db, request(&[&a, &b], true), "u").await.unwrap();
    assert!(String::from_utf8(file.xml).unwrap().contains("<NbOfTxs>2</NbOfTxs>"));

    let mut paid: expense::ActiveModel =
        expense::Entity::find_by_id(&a).one(&db).await.unwrap().unwrap().into();
    paid.status = Set("paid".into());
    paid.update(&db).await.unwrap();
    assert!(ExpensePaymentService::export(&db, request(&[&a], true), "u").await.is_err());
    assert!(ExpensePaymentService::set_details(&db, &a, Some(""), None).await.is_err());
}

#[tokio::test]
async fn wrong_details_are_refused_or_reported() {
    let db = setup().await;
    let qr = supplier(&db, "Süd", None, QR_IBAN).await;
    let ch = supplier(&db, "Holz AG", None, IBAN).await;
    let de = supplier(&db, "Beispiel GmbH", None, "DE89370400440532013000").await;
    let none = supplier(&db, "Neu", Some("CH"), "").await;

    assert!(ContactService::set_iban(&db, &ch, "CH9300762011623852958").await.is_err());
    let check = |contact, iban, reference| {
        ExpensePaymentService::check_details(&db, contact, iban, reference)
    };
    assert!(check(Some(qr.as_str()), None, Some("Invoice 12")).await.is_err());
    assert!(check(Some(qr.as_str()), None, Some("210000000003139471430009018")).await.is_err());
    assert!(check(Some(ch.as_str()), None, Some(QRR)).await.is_err());
    assert!(check(Some(ch.as_str()), None, Some("RF19539007547034")).await.is_err());
    // The bill can name another account than the supplier's usual one.
    assert!(check(Some(ch.as_str()), Some(QR_IBAN), Some(QRR)).await.is_ok());

    let id = bill(&db, &qr, "CHF", 100, "").await;
    assert_eq!(problem(&db, &id).await, Some("qr_reference"));
    ExpensePaymentService::set_details(&db, &id, None, Some(QRR)).await.unwrap();
    assert_eq!(problem(&db, &id).await, None);
    let id = bill(&db, &de, "EUR", 100, "").await;
    assert_eq!(problem(&db, &id).await, Some("address"), "no country for a foreign account");
    let id = bill(&db, &ch, "USD", 100, "").await;
    assert_eq!(problem(&db, &id).await, Some("currency"));
    let id = bill(&db, &none, "CHF", 100, "").await;
    assert_eq!(problem(&db, &id).await, Some("iban_missing"));
    assert!(ExpensePaymentService::export(&db, request(&[&id], true), "u").await.is_err());
}

async fn employee(db: &DatabaseConnection, id: &str, last_name: &str) {
    exec(
        db,
        &format!(
            "INSERT INTO users (id, email, password_hash, full_name, language, role_id, is_active, created_at, \
             updated_at) SELECT 'user-{id}', '{id}@example.com', '', 'Zoë', 'de', id, 1, '2026-01-01 00:00:00', \
             '2026-01-01 00:00:00' FROM roles LIMIT 1"
        ),
    )
    .await;
    exec(
        db,
        &format!(
            "INSERT INTO employees (id, user_id, first_name, last_name, ahv_number, date_of_birth, nationality, \
             street, postal_code, city, country, iban, employment_start, gross_monthly_salary, \
             marital_status, canton, status, created_at, updated_at) \
             VALUES ('{id}', 'user-{id}', 'Zoë', '{last_name}', '756.1234.5678.97', '1990-01-01', 'CH', '', '3000', \
             'Bern', 'CH', 'CH93 0076 2011 6238 5295 7', '2020-01-01', 6000.0, 'single', 'BE', 'active', \
             '2026-01-01 00:00:00', '2026-01-01 00:00:00')"
        ),
    )
    .await;
}

#[tokio::test]
async fn an_expense_report_pays_the_reimbursement_to_the_employee() {
    let db = setup().await;
    employee(&db, "e1", "Müller").await;
    let ch = supplier(&db, "Holz AG", None, IBAN).await;
    let id = bill(&db, &ch, "CHF", 10000, "").await;
    let e = expense::Entity::find_by_id(&id).one(&db).await.unwrap().unwrap();
    let mut e: expense::ActiveModel = e.into();
    e.expense_type = Set("report".into());
    e.contact_id = Set(None);
    e.employee_id = Set(Some("user-e1".into()));
    e.total_reimbursement = Set(Decimal::new(6050, 2));
    e.update(&db).await.unwrap();

    let file = ExpensePaymentService::export(&db, request(&[&id], false), "u").await.unwrap();
    check_schema(&file.xml, "report");
    let xml = String::from_utf8(file.xml).unwrap();
    assert!(xml.contains("<InstdAmt Ccy=\"CHF\">60.50</InstdAmt>"), "{xml}");
    assert!(xml.contains("<Nm>Zoë Müller</Nm>"), "{xml}");
}

#[tokio::test]
async fn the_payroll_file_is_valid() {
    let db = setup().await;
    employee(&db, "e1", "Müller-Beispiel-Musterhausen-von-Bern").await;
    let run = PayrollRunService::create(&db, 1, 2027).await.unwrap().id;
    let (_, lines) = PayrollRunService::calculate(&db, &run).await.unwrap();
    let total = format!("<CtrlSum>{:.2}</CtrlSum>", lines[0].payout_amount);
    exec(&db, "UPDATE payroll_runs SET status = 'approved'").await;
    PayoutService::generate_payouts(&db, &run).await.unwrap();
    for (clearing, bic, expected) in [
        (None, None, "<MmbId>00762</MmbId>"),
        (Some("8000"), None, "<MmbId>8000</MmbId>"),
        (Some("8000"), Some("RAIFCH22005"), "<BICFI>RAIFCH22005</BICFI>"),
    ] {
        payroll_setting::Entity::update_many()
            .col_expr(payroll_setting::Column::PaymentBankAccountId, "bank".into())
            .col_expr(payroll_setting::Column::CompanyClearingNumber, clearing.map(String::from).into())
            .exec(&db)
            .await
            .unwrap();
        bank_account::Entity::update_many()
            .col_expr(bank_account::Column::Bic, bic.map(String::from).into())
            .exec(&db)
            .await
            .unwrap();
        let xml = Pain001Service::generate(&db, &run).await.unwrap();
        check_schema(&xml, "payroll");
        let xml = String::from_utf8(xml).unwrap();
        assert!(xml.contains(expected), "{xml}");
        assert!(xml.contains("<EndToEndId>LOHN-2027-01-Mueller-Beisp-e1<"), "{xml}");
        assert!(xml.contains(&total), "{xml}");
        assert!(!(xml.contains("ClrSysMmbId") && xml.contains("BICFI")), "{xml}");
    }
}

fn end_to_end_ids(xml: &str) -> Vec<&str> {
    xml.split("<EndToEndId>").skip(1).filter_map(|part| part.split('<').next()).collect()
}

#[tokio::test]
async fn two_people_with_one_surname_get_their_own_identification() {
    let db = setup().await;
    // Ids as Konto makes them: what tells them apart is in the first eight characters.
    for id in ["1a2b3c4d-0000-4000-8000-000000000001", "5e6f7a8b-0000-4000-8000-000000000002"] {
        employee(&db, id, "Muster").await;
    }
    let run = PayrollRunService::create(&db, 1, 2027).await.unwrap().id;
    PayrollRunService::calculate(&db, &run).await.unwrap();
    exec(&db, "UPDATE payroll_runs SET status = 'approved'").await;
    exec(&db, "UPDATE payroll_settings SET payment_bank_account_id = 'bank'").await;
    let entries = PayoutService::generate_payouts(&db, &run).await.unwrap();
    let stored: Vec<&str> = entries.iter().map(|e| e.payment_reference.as_str()).collect();
    assert_ne!(stored[0], stored[1]);
    let xml = String::from_utf8(Pain001Service::generate(&db, &run).await.unwrap()).unwrap();
    let mut written = end_to_end_ids(&xml);
    written.sort();
    assert_eq!(written, ["LOHN-2027-01-Muster-1a2b3c4d", "LOHN-2027-01-Muster-5e6f7a8b"]);

    // Payouts made before carry one identification twice: the file numbers them.
    exec(&db, "UPDATE payout_entries SET payment_reference = 'LOHN-2027-01-Muster'").await;
    let xml = Pain001Service::generate(&db, &run).await.unwrap();
    check_schema(&xml, "same-name");
    let xml = String::from_utf8(xml).unwrap();
    assert_eq!(end_to_end_ids(&xml), ["LOHN-2027-01-Muster", "LOHN-2027-01-Muster-2"]);

}
