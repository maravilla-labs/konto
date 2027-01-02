//! Foreign currency: where the rate of a document comes from, and that the ways
//! of paying it leave the books right. A local server stands in for the official
//! source; 1 EUR is 0.93 CHF there, and it has nothing for June 2027.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Read, Write};
use std::sync::OnceLock;

use chrono::{NaiveDate, Utc};
use konto_common::error::AppError;
use konto_core::services::bank_reconciliation_service::{BankReconciliationService, MatchRequest, Part};
use konto_core::services::credit_note_service::{self, CreditNoteService};
use konto_core::services::currency_exchange_service::CurrencyExchangeService;
use konto_core::services::dunning_service::DunningService;
use konto_core::services::exchange_rate_service::ExchangeRateService;
use konto_core::services::expense_correction::{self, Answers, Change};
use konto_core::services::expense_service::ExpenseAmount;
use konto_db::repository::currency_exchange_repo::CurrencyExchangeRepo;
use konto_core::services::expense_service::ExpenseService;
use konto_core::services::invoice_service::{self, InvoiceService};
use konto_core::services::journal_service::{JournalLineInput, JournalService};
use konto_core::services::official_rates;
use konto_core::services::recurring_invoice_service::{RecurringInvoiceService, TemplateData, TemplateLineItem};
use konto_core::services::settings_service::SettingsService;
use konto_db::entities::*;
use konto_migration::Migrator;
use rust_decimal::Decimal;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

fn source() {
    static URL: OnceLock<String> = OnceLock::new();
    let url = URL.get_or_init(|| {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut stream in server.incoming().flatten() {
                let mut request = [0u8; 2048];
                let n = stream.read(&mut request).unwrap_or(0);
                let line = String::from_utf8_lossy(&request[..n]);
                let day = line.split("?d=").nth(1).and_then(|d| NaiveDate::parse_from_str(&d[..8], "%Y%m%d").ok());
                let body = day.filter(|d| !(d.to_string().starts_with("2027-06"))).map_or_else(String::new, |d| {
                    format!(
                        "<wechselkurse><gueltigkeit>{}</gueltigkeit><devise code=\"eur\">\
                         <waehrung>1 EUR</waehrung><kurs>0.93000</kurs></devise></wechselkurse>",
                        d.format("%d.%m.%Y")
                    )
                });
                let status = if body.is_empty() { "404 Not Found" } else { "200 OK" };
                let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        url
    });
    official_rates::set_url(Some(url.clone()));
}

fn date(month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2027, month, day).unwrap()
}

fn dec(s: &str) -> Decimal {
    s.parse().unwrap()
}

async fn currency_id(db: &DatabaseConnection, code: &str) -> String {
    currency::Entity::find().filter(currency::Column::Code.eq(code)).one(db).await.unwrap().unwrap().id
}

async fn account_id(db: &DatabaseConnection, number: i32) -> String {
    let q = account::Entity::find().filter(account::Column::Number.eq(number));
    q.one(db).await.unwrap().unwrap_or_else(|| panic!("account {number}")).id
}

/// Debit minus credit over all entries.
async fn balance(db: &DatabaseConnection, number: i32) -> Decimal {
    let id = account_id(db, number).await;
    let q = journal_line::Entity::find().filter(journal_line::Column::AccountId.eq(id));
    q.all(db).await.unwrap().iter().map(|l| l.debit_amount - l.credit_amount).sum::<Decimal>().round_dp(2)
}

/// Books in CHF with a CHF account (1020) and a EUR account (1987).
async fn setup() -> DatabaseConnection {
    source();
    let mut opts = ConnectOptions::new("sqlite::memory:");
    opts.max_connections(1);
    let db = Database::connect(opts).await.unwrap();
    Migrator::up(&db, None).await.unwrap();
    db.execute_unprepared("DELETE FROM fiscal_years").await.unwrap();
    let mut s: company_setting::ActiveModel = SettingsService::get_or_create(&db).await.unwrap().into();
    s.legal_name = Set("Muster GmbH".into());
    s.update(&db).await.unwrap();
    let now = Utc::now().naive_utc();
    db.execute_unprepared(&format!(
        "INSERT INTO contacts (id, contact_type, name1, country, language, vat_mode, is_active, created_at, updated_at) \
         VALUES ('client', 'company', 'Kunde GmbH', 'DE', 'de', 'auto', 1, '{now}', '{now}')"
    ))
    .await
    .unwrap();
    let eur = currency_id(&db, "EUR").await;
    let ledger = account::ActiveModel {
        id: Set("ledger-eur".into()),
        number: Set(1987),
        name: Set("Bank EUR".into()),
        account_type: Set("asset".into()),
        is_active: Set(true),
        ..account::Entity::find_by_id(account_id(&db, 1020).await).one(&db).await.unwrap().unwrap().into()
    };
    ledger.insert(&db).await.unwrap();
    for (id, ledger, currency) in [("chf", account_id(&db, 1020).await, None), ("eur", "ledger-eur".into(), Some(eur))] {
        bank_account::ActiveModel {
            id: Set(id.into()),
            name: Set(id.into()),
            bank_name: Set("Musterbank".into()),
            iban: Set("CH4889144123456789012".into()),
            currency_id: Set(currency),
            account_id: Set(Some(ledger)),
            is_default: Set(id == "chf"),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        }
        .insert(&db)
        .await
        .unwrap();
    }
    db
}

async fn draft(db: &DatabaseConnection, day: NaiveDate, amount: &str) -> String {
    let line = invoice_service::LineInput {
        description: "Work".into(),
        quantity: Decimal::ONE,
        unit_price: dec(amount),
        vat_rate_id: None,
        account_id: Some(account_id(db, 3400).await),
        discount_percent: None,
    };
    let eur = currency_id(db, "EUR").await;
    InvoiceService::create(
        db, "client", None, day, day + chrono::Duration::days(30), None, Some(eur), None, None,
        vec![line], None, None, None, None, None,
    )
    .await
    .unwrap()
    .id
}

async fn status(db: &DatabaseConnection, id: &str) -> invoice::Model {
    invoice::Entity::find_by_id(id).one(db).await.unwrap().unwrap()
}

fn code(error: AppError) -> &'static str {
    match error {
        AppError::Refused { code, .. } => code,
        other => panic!("{other}"),
    }
}

async fn manual_rate(db: &DatabaseConnection, day: NaiveDate, rate: &str) {
    let (eur, chf) = (currency_id(db, "EUR").await, currency_id(db, "CHF").await);
    ExchangeRateService::create(db, &eur, &chf, dec(rate), day, None).await.unwrap();
}

#[tokio::test]
async fn the_rate_of_the_invoice_date_is_fetched() {
    let db = setup().await;
    // Only a much later rate is stored, as after fetching today's.
    manual_rate(&db, date(12, 1), "0.99").await;
    let id = draft(&db, date(1, 15), "1000").await;
    let (sent, rate) = InvoiceService::send_invoice_at(&db, &id, None, "u").await.unwrap();
    let rate = rate.unwrap();
    assert_eq!((rate.rate, rate.date, rate.source.as_str()), (dec("0.93"), date(1, 15), "BAZG daily"));
    assert_eq!(sent.status, "sent");
    assert_eq!(balance(&db, 1100).await, dec("930.00"));
}

#[tokio::test]
async fn a_rate_entered_for_the_date_comes_first_and_a_chosen_one_before_that() {
    let db = setup().await;
    manual_rate(&db, date(1, 15), "0.95").await;
    let id = draft(&db, date(1, 15), "100").await;
    let (_, rate) = InvoiceService::send_invoice_at(&db, &id, None, "u").await.unwrap();
    assert_eq!(rate.unwrap().rate, dec("0.95"));
    let id = draft(&db, date(1, 15), "100").await;
    let (_, rate) = InvoiceService::send_invoice_at(&db, &id, Some(dec("0.9")), "u").await.unwrap();
    assert_eq!(rate.unwrap().source, "manual");
    assert_eq!(balance(&db, 1100).await, dec("185.00"));
}

#[tokio::test]
async fn an_old_rate_is_never_used_by_itself() {
    let db = setup().await;
    manual_rate(&db, date(5, 1), "0.80").await;
    let id = draft(&db, date(6, 15), "100").await;
    let error = InvoiceService::send_invoice(&db, &id, "u").await.unwrap_err();
    let text = error.to_string();
    assert!(text.contains("EUR") && text.contains("2027-06-15") && text.contains("2027-05-01"), "{text}");
    assert_eq!(code(error), "rate_missing");
    assert_eq!(status(&db, &id).await.invoice_number, None);
    // A rate a few days old is taken.
    manual_rate(&db, date(6, 11), "0.94").await;
    let (_, rate) = InvoiceService::send_invoice_at(&db, &id, None, "u").await.unwrap();
    assert_eq!(rate.unwrap().date, date(6, 11));
}

#[tokio::test]
async fn a_credit_note_takes_the_invoice_rate_else_its_own_date() {
    let db = setup().await;
    let id = draft(&db, date(1, 15), "100").await;
    InvoiceService::send_invoice_at(&db, &id, Some(dec("0.9")), "u").await.unwrap();
    let account = account_id(&db, 3400).await;
    let eur = currency_id(&db, "EUR").await;
    let mut booked = Vec::new();
    for (invoice, day) in [(Some(id), date(3, 1)), (None, date(3, 2))] {
        let line = credit_note_service::LineInput {
            description: "Back".into(),
            quantity: Decimal::ONE,
            unit_price: dec("10"),
            vat_rate_id: None,
            account_id: account.clone(),
        };
        let note = CreditNoteService::create(&db, "client", invoice, day, Some(eur.clone()), None, vec![line], None)
            .await
            .unwrap();
        booked.push(CreditNoteService::issue_at(&db, &note.id, None, "u").await.unwrap().1.unwrap());
    }
    assert_eq!((booked[0].rate, booked[0].source.as_str()), (dec("0.9"), "invoice"));
    assert_eq!((booked[1].rate, booked[1].date), (dec("0.93"), date(3, 2)));
}

#[tokio::test]
async fn an_expense_is_approved_at_the_rate_of_its_date() {
    let db = setup().await;
    let eur = currency_id(&db, "EUR").await;
    let mut ids = Vec::new();
    for day in [date(2, 3), date(6, 3)] {
        let e = ExpenseService::create(&db, None, None, "Tool", dec("200"), &eur, None, day, None, None, None)
            .await
            .unwrap();
        db.execute_unprepared(&format!("UPDATE expenses SET status = 'pending' WHERE id = '{}'", e.id)).await.unwrap();
        ids.push(e.id);
    }
    let (_, rate) = ExpenseService::approve_at(&db, &ids[0], None, None, "u").await.unwrap();
    assert_eq!(rate.unwrap().rate, dec("0.93"));
    assert_eq!(code(ExpenseService::approve(&db, &ids[1], None, "u").await.unwrap_err()), "rate_missing");
    ExpenseService::approve_at(&db, &ids[1], None, Some(dec("0.92")), "u").await.unwrap();
    assert_eq!(balance(&db, 2000).await, dec("-370.00"));
}

#[tokio::test]
async fn paid_into_francs_in_two_parts() {
    let db = setup().await;
    let id = draft(&db, date(1, 15), "1000").await;
    InvoiceService::send_invoice(&db, &id, "u").await.unwrap();
    // 400 EUR arrive as 380 CHF (booked at 372), the other 600 as 540 (558).
    for (eur, chf) in [("400", "380"), ("600", "540")] {
        InvoiceService::record_payment(&db, &id, dec(eur), date(2, 1), "chf", Some(dec(chf)), None, None, "u")
            .await
            .unwrap();
    }
    assert_eq!(status(&db, &id).await.status, "paid");
    assert_eq!(balance(&db, 1100).await, Decimal::ZERO);
    assert_eq!(balance(&db, 1020).await, dec("920.00"));
    assert_eq!((balance(&db, 6999).await, balance(&db, 6949).await), (dec("-8.00"), dec("18.00")));
}

async fn bank_line(db: &DatabaseConnection, bank: &str, day: NaiveDate, amount: &str) -> String {
    let id = format!("tx-{bank}-{amount}-{day}");
    let now = Utc::now().naive_utc();
    bank_transaction::ActiveModel {
        id: Set(id.clone()),
        bank_account_id: Set(bank.into()),
        transaction_date: Set(day),
        value_date: Set(day),
        amount: Set(dec(amount)),
        description: Set("Payment".into()),
        status: Set("unmatched".into()),
        created_at: Set(now),
        ..Default::default()
    }
    .insert(db)
    .await
    .unwrap();
    id
}

#[tokio::test]
async fn a_bank_line_in_francs_pays_part_of_an_invoice_and_then_the_rest() {
    let db = setup().await;
    let id = draft(&db, date(1, 15), "1000").await;
    InvoiceService::send_invoice(&db, &id, "u").await.unwrap();
    let first = bank_line(&db, "chf", date(2, 1), "375").await;
    let part = |settles: Option<&str>| MatchRequest {
        parts: vec![Part { kind: "invoice".into(), target_id: id.clone(), amount: None, settles: settles.map(dec) }],
        ..MatchRequest::default()
    };
    // Without saying how much it settles, 375 CHF is too far from 930.
    let error = BankReconciliationService::match_transaction(&db, &first, &part(None), "u").await.unwrap_err();
    assert_eq!(code(error), "bank_currency_difference");
    BankReconciliationService::match_transaction(&db, &first, &part(Some("400")), "u").await.unwrap();
    assert_eq!(status(&db, &id).await.status, "partial");
    let rest = bank_line(&db, "chf", date(2, 20), "561").await;
    BankReconciliationService::match_transaction(&db, &rest, &part(None), "u").await.unwrap();
    assert_eq!(status(&db, &id).await.status, "paid");
    assert_eq!((balance(&db, 1100).await, balance(&db, 1020).await), (Decimal::ZERO, dec("936.00")));
    assert_eq!((balance(&db, 6999).await, balance(&db, 6949).await), (dec("-6.00"), Decimal::ZERO));
}

#[tokio::test]
async fn paid_into_euro_and_exchanged_later() {
    let db = setup().await;
    let id = draft(&db, date(1, 15), "1000").await;
    InvoiceService::send_invoice(&db, &id, "u").await.unwrap();
    let line = bank_line(&db, "eur", date(2, 1), "1000").await;
    BankReconciliationService::manual_match(&db, &line, "invoice", &id, "u").await.unwrap();
    assert_eq!((balance(&db, 1987).await, balance(&db, 1100).await), (dec("930.00"), Decimal::ZERO));
    // 400 of the 1000 EUR, booked at 372, bring 390 CHF.
    CurrencyExchangeService::record_transfer(&db, "eur", "chf", dec("400"), dec("390"), date(3, 1), None, "u")
        .await
        .unwrap();
    assert_eq!((balance(&db, 1987).await, balance(&db, 1020).await), (dec("558.00"), dec("390.00")));
    assert_eq!(balance(&db, 6999).await, dec("-18.00"));
    // The other 600, booked at 558, bring 540: nothing is left on the EUR account.
    CurrencyExchangeService::record_transfer(&db, "eur", "chf", dec("600"), dec("540"), date(3, 2), None, "u")
        .await
        .unwrap();
    assert_eq!((balance(&db, 1987).await, balance(&db, 1020).await), (Decimal::ZERO, dec("930.00")));
    assert_eq!((balance(&db, 6999).await, balance(&db, 6949).await), (dec("-18.00"), dec("18.00")));
}

#[tokio::test]
async fn francs_changed_to_euro_keep_their_value_and_a_reversal_takes_both_back() {
    let db = setup().await;
    CurrencyExchangeService::record_transfer(&db, "chf", "eur", dec("470"), dec("500"), date(2, 1), None, "u")
        .await
        .unwrap();
    assert_eq!((balance(&db, 1987).await, balance(&db, 1020).await), (dec("470.00"), dec("-470.00")));
    let back = CurrencyExchangeService::record_transfer(&db, "eur", "chf", dec("500"), dec("480"), date(2, 2), None, "u")
        .await
        .unwrap();
    assert_eq!((balance(&db, 1987).await, balance(&db, 6999).await), (Decimal::ZERO, dec("-10.00")));
    JournalService::reverse_entry(&db, &back.journal_entry_id, "u").await.unwrap();
    // After the reversal the 500 EUR are there again, at what they cost.
    CurrencyExchangeService::record_transfer(&db, "eur", "chf", dec("500"), dec("470"), date(2, 3), None, "u")
        .await
        .unwrap();
    assert_eq!((balance(&db, 1987).await, balance(&db, 1020).await), (Decimal::ZERO, Decimal::ZERO));
}

#[tokio::test]
async fn a_repeating_invoice_in_euro_is_sent_and_can_be_reminded() {
    let db = setup().await;
    let template = TemplateData {
        language: Some("de".into()),
        currency_id: Some(currency_id(&db, "EUR").await),
        notes: None,
        payment_terms: None,
        lines: vec![TemplateLineItem {
            description: "Hosting".into(),
            quantity: Decimal::ONE,
            unit_price: dec("50"),
            vat_rate_id: None,
            account_id: account_id(&db, 3400).await,
        }],
    };
    let today = chrono::Local::now().date_naive();
    RecurringInvoiceService::create(&db, "client", None, &template, "monthly", None, today, None, true, Some("u".into()))
        .await
        .unwrap();
    assert_eq!(RecurringInvoiceService::generate_due_invoices(&db).await.unwrap(), 1);
    let sent = invoice::Entity::find().one(&db).await.unwrap().unwrap();
    assert_eq!(sent.status, "sent", "today's rate was fetched");
    let level = dunning_level::Entity::find().order_by_asc(dunning_level::Column::Level).all(&db).await.unwrap();
    let level = level.iter().find(|l| l.fee_amount > Decimal::ZERO).unwrap_or(&level[0]);
    DunningService::send_reminder(&db, &sent.id, &level.id, false, Some("u")).await.unwrap();
    let state = konto_core::services::invoice_balance::balance(&db, &sent).await.unwrap();
    assert_eq!((state.open, state.fee_open), (dec("50.00"), level.fee_amount));
}

#[tokio::test]
async fn a_bank_line_on_a_foreign_account_without_a_rate_books_nothing() {
    let db = setup().await;
    let chf = currency_id(&db, "CHF").await;
    let bill = ExpenseService::create(&db, None, None, "Tool", dec("200"), &chf, None, date(6, 3), None, None, None)
        .await
        .unwrap();
    db.execute_unprepared(&format!("UPDATE expenses SET status = 'pending' WHERE id = '{}'", bill.id)).await.unwrap();
    ExpenseService::approve(&db, &bill.id, None, "u").await.unwrap();
    // Money leaves the EUR account on a day with no rate anywhere.
    let line = bank_line(&db, "eur", date(6, 10), "-200").await;
    let other = account_id(&db, 3400).await;
    for (kind, target) in [("expense", &bill.id), ("account", &other)] {
        let error = BankReconciliationService::manual_match(&db, &line, kind, target, "u").await.unwrap_err();
        assert_eq!(code(error), "rate_missing", "{kind}");
    }
    // Nor is an entry that happens to move the same number taken for it.
    let lines = [(other, "200", "0"), ("ledger-eur".to_string(), "0", "200")]
        .map(|(account_id, debit, credit)| JournalLineInput {
            account_id,
            debit_amount: dec(debit),
            credit_amount: dec(credit),
            description: None,
            vat_rate_id: None,
        })
        .to_vec();
    let (entry, _) = JournalService::create(&db, date(6, 10), "By hand", None, None, None, None, lines).await.unwrap();
    JournalService::post_entry(&db, &entry.id).await.unwrap();
    let error = BankReconciliationService::manual_match(&db, &line, "entry", &entry.id, "u").await.unwrap_err();
    assert_eq!(code(error), "rate_missing");
    assert_eq!(balance(&db, 2000).await, dec("-200.00"), "only the approval");
}

#[tokio::test]
async fn a_booking_without_a_rate_is_not_taken_one_for_one() {
    let db = setup().await;
    let id = draft(&db, date(6, 10), "1000").await;
    InvoiceService::send_invoice_at(&db, &id, Some(dec("0.9")), "u").await.unwrap();
    // As an old or imported booking that carries no rate.
    db.execute_unprepared("UPDATE journal_entries SET exchange_rate = NULL").await.unwrap();
    let error = InvoiceService::record_payment(&db, &id, dec("1000"), date(6, 20), "chf", Some(dec("900")), None, None, "u")
        .await
        .unwrap_err();
    assert_eq!(code(error), "rate_missing");
}

/// What the EUR account holds, and what it stands at in CHF.
async fn held(db: &DatabaseConnection) -> (Decimal, Decimal) {
    CurrencyExchangeRepo::foreign_balance(db, "ledger-eur", date(12, 31)).await.unwrap()
}

async fn correct(db: &DatabaseConnection, id: &str, change: Change) -> Result<(), AppError> {
    expense_correction::apply(db, id, &change, "user").await.map(|_| ())
}

fn total(amount: &str, bank_paid_it: bool) -> Change {
    Change {
        amount: Some(ExpenseAmount::Gross(dec(amount))),
        answers: Answers { vat_return_filed: Some(false), bank_paid_new_total: Some(bank_paid_it), actual_base_amount: None },
        ..Change::default()
    }
}

#[tokio::test]
async fn corrections_of_a_paid_expense_move_the_foreign_account_too() {
    let db = setup().await;
    manual_rate(&db, date(3, 1), "0.95").await;
    let eur = currency_id(&db, "EUR").await;
    let exp = ExpenseService::create(&db, None, None, "Server", dec("100"), &eur, None, date(3, 1), None, None, None)
        .await
        .unwrap();
    ExpenseService::approve(&db, &exp.id, None, "user").await.unwrap();
    ExpenseService::pay(&db, &exp.id, "ledger-eur", date(3, 1), None, "user").await.unwrap();
    assert_eq!(held(&db).await, (dec("-100"), dec("-95")));

    // The bank paid 120, then it turns out to have been 110: nothing counts twice.
    correct(&db, &exp.id, total("120", true)).await.unwrap();
    assert_eq!((held(&db).await, balance(&db, 1987).await), ((dec("-120"), dec("-114")), dec("-114")));
    correct(&db, &exp.id, total("110", true)).await.unwrap();
    assert_eq!((held(&db).await, balance(&db, 1987).await), ((dec("-110"), dec("-104.50")), dec("-104.50")));

    // Only 110 was paid of 150: the rest moves the account when it is paid.
    correct(&db, &exp.id, total("150", false)).await.unwrap();
    assert_eq!(held(&db).await.0, dec("-110"));
    ExpenseService::pay(&db, &exp.id, "ledger-eur", date(3, 2), None, "user").await.unwrap();
    assert_eq!((held(&db).await, balance(&db, 1987).await), ((dec("-150"), dec("-142.50")), dec("-142.50")));

    // In another currency, what the EUR account paid is not known.
    let chf = currency_id(&db, "CHF").await;
    let change = Change { currency_id: Some(chf), ..total("160", true) };
    let change = Change { answers: Answers { actual_base_amount: Some(dec("152")), ..change.answers }, ..change };
    let refused = correct(&db, &exp.id, change).await.unwrap_err().to_string();
    assert!(refused.contains("foreign-currency account"), "{refused}");
    assert_eq!(held(&db).await.0, dec("-150"));
}
