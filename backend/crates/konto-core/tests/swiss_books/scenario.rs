//! The bookings of the made-up company, all through the normal services.
use chrono::{NaiveDate, Utc};
use konto_core::services::bank_import_service::BankImportService;
use konto_core::services::bank_reconciliation_service::{self, BankReconciliationService, MatchRequest, Part};
use konto_core::services::credit_note_service::{self, CreditNoteService};
use konto_core::services::currency_exchange_service::CurrencyExchangeService;
use konto_core::services::exchange_rate_service::ExchangeRateService;
use konto_core::services::expense_service::ExpenseService;
use konto_core::services::fiscal_year_service::FiscalYearService;
use konto_core::services::invoice_service::{self, InvoiceService};
use konto_core::services::journal_service::{JournalLineInput, JournalService};
use konto_core::services::payroll_run_service::PayrollRunService;
use konto_core::services::settings_service::SettingsService;
use konto_db::entities::{account, bank_account, bank_transaction, company_setting, currency, expense, invoice};
use rust_decimal::Decimal;
use sea_orm::*;

const USER: &str = "user";

pub fn day(m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2027, m, d).unwrap()
}

fn next(m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2028, m, d).unwrap()
}

fn dec(s: &str) -> Decimal {
    s.parse().unwrap()
}

async fn currency_id(db: &DatabaseConnection, code: &str) -> String {
    let q = currency::Entity::find().filter(currency::Column::Code.eq(code));
    q.one(db).await.unwrap().unwrap().id
}

async fn account_id(db: &DatabaseConnection, number: i32) -> String {
    let q = account::Entity::find().filter(account::Column::Number.eq(number));
    q.one(db).await.unwrap().unwrap_or_else(|| panic!("account {number}")).id
}

async fn bank(db: &DatabaseConnection, id: &str, currency: &str, number: i32) {
    let now = Utc::now().naive_utc();
    bank_account::ActiveModel {
        id: Set(id.into()),
        name: Set(id.into()),
        bank_name: Set("Musterbank".into()),
        iban: Set("CH9300762011623852957".into()),
        currency_id: Set(Some(currency_id(db, currency).await)),
        account_id: Set(Some(account_id(db, number).await)),
        is_default: Set(currency == "CHF"),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(db)
    .await
    .unwrap();
}

async fn company(db: &DatabaseConnection) {
    db.execute_unprepared("DELETE FROM fiscal_periods; DELETE FROM fiscal_years").await.unwrap();
    FiscalYearService::create(db, "2027", day(1, 1), day(12, 31)).await.unwrap();
    FiscalYearService::create(db, "2028", next(1, 1), next(12, 31)).await.unwrap();
    let mut s: company_setting::ActiveModel =
        SettingsService::get_or_create(db).await.unwrap().into();
    s.legal_name = Set("Muster GmbH".into());
    s.vat_number = Set(Some("CHE-123.456.789 MWST".into()));
    s.vat_method = Set("effective".into());
    s.flat_rate_percentage = Set(Some(dec("6.2")));
    s.update(db).await.unwrap();
    db.execute_unprepared(
        "INSERT INTO contacts (id, contact_type, name1, country, language, vat_mode, is_active, \
         created_at, updated_at) VALUES \
         ('swiss', 'company', 'Kunde AG', 'CH', 'de', 'auto', 1, '2027-01-01 00:00:00', '2027-01-01 00:00:00'), \
         ('german', 'company', 'Kunde GmbH', 'DE', 'de', 'auto', 1, '2027-01-01 00:00:00', '2027-01-01 00:00:00');
         INSERT INTO employees (id, first_name, last_name, ahv_number, date_of_birth, nationality, \
         street, postal_code, city, country, iban, employment_start, gross_monthly_salary, \
         is_quellensteuer, marital_status, canton, status, created_at, updated_at) VALUES \
         ('e1', 'Erika', 'Muster', '756.1234.5678.97', '1988-06-01', 'CH', 'Musterweg 1', '3000', \
         'Bern', 'CH', 'CH9300762011623852957', '2020-01-01', 6000.0, 0, 'single', 'BE', 'active', \
         '2027-01-01 00:00:00', '2027-01-01 00:00:00')",
    )
    .await
    .unwrap();
    bank(db, "francs", "CHF", 1020).await;
    bank(db, "euros", "EUR", 1021).await;
    let chf = currency_id(db, "CHF").await;
    for (code, date, rate) in [
        ("EUR", day(1, 1), "0.95"), ("USD", day(1, 1), "0.80"), ("EUR", day(6, 1), "0.93"),
        // The same rates on the days of the documents: an older one is not used by itself.
        ("EUR", day(1, 15), "0.95"), ("EUR", day(1, 20), "0.95"), ("USD", day(2, 5), "0.80"),
    ] {
        let from = currency_id(db, code).await;
        ExchangeRateService::create(db, &from, &chf, dec(rate), date, None).await.unwrap();
    }
}

/// A manual entry: account, amount (credit negative) and VAT code.
async fn book(db: &DatabaseConnection, date: NaiveDate, text: &str, lines: &[(i32, &str, Option<&str>)]) -> String {
    let mut input = Vec::new();
    for (number, amount, vat) in lines {
        let amount = dec(amount);
        input.push(JournalLineInput {
            account_id: account_id(db, *number).await,
            debit_amount: amount.max(Decimal::ZERO),
            credit_amount: (-amount).max(Decimal::ZERO),
            description: None,
            vat_rate_id: vat.map(Into::into),
        });
    }
    let (entry, _) =
        JournalService::create(db, date, text, None, None, None, None, input).await.unwrap();
    JournalService::post_entry(db, &entry.id).await.unwrap();
    entry.id
}

async fn invoice(
    db: &DatabaseConnection,
    contact: &str,
    code: &str,
    date: NaiveDate,
    lines: &[(i32, &str, &str)],
) -> invoice::Model {
    let mut input = Vec::new();
    for (number, price, vat) in lines {
        input.push(invoice_service::LineInput {
            description: "Beratung".into(),
            quantity: Decimal::ONE,
            unit_price: dec(price),
            vat_rate_id: Some((*vat).into()),
            account_id: Some(account_id(db, *number).await),
            discount_percent: None,
        });
    }
    let currency = currency_id(db, code).await;
    let inv = InvoiceService::create(
        db, contact, None, date, date, None, Some(currency), None, None, input, None, None, None,
        None, None,
    )
    .await
    .unwrap();
    InvoiceService::send_invoice(db, &inv.id, USER).await.unwrap()
}

async fn expense(
    db: &DatabaseConnection,
    code: &str,
    date: NaiveDate,
    amount: &str,
    vat: &str,
) -> expense::Model {
    let currency = currency_id(db, code).await;
    let exp = ExpenseService::create(
        db, None, None, "Hosting", dec(amount), &currency, Some(vat.into()), date, None, None, None,
    )
    .await
    .unwrap();
    ExpenseService::approve(db, &exp.id, None, USER).await.unwrap()
}

async fn sales(db: &DatabaseConnection) {
    let a = invoice(db, "swiss", "CHF", day(1, 10), &[
        (3400, "1234.55", "vat-81"), (3200, "99.99", "vat-26"),
    ])
    .await;
    InvoiceService::mark_paid(db, &a.id, day(2, 1), "francs", None, USER).await.unwrap();

    // Euros: into the euro account, and converted into the franc account with a loss and a gain.
    let b = invoice(db, "german", "EUR", day(1, 15), &[(3400, "2000", "vat-ex0")]).await;
    InvoiceService::mark_paid(db, &b.id, day(2, 2), "euros", None, USER).await.unwrap();
    for received in ["925.10", "961.25"] {
        let c = invoice(db, "german", "EUR", day(1, 20), &[(3400, "1000", "vat-ex0")]).await;
        InvoiceService::mark_paid(db, &c.id, day(2, 3), "francs", Some(dec(received)), USER)
            .await
            .unwrap();
    }

    // Two part payments, a credit note, and one invoice cancelled.
    let d = invoice(db, "swiss", "CHF", day(3, 1), &[(3400, "500", "vat-81")]).await;
    for (amount, on) in [("200.50", day(3, 10)), ("340", day(3, 20))] {
        InvoiceService::record_payment(db, &d.id, dec(amount), on, "francs", None, None, None, USER)
            .await
            .unwrap();
    }
    let e = invoice(db, "swiss", "CHF", day(4, 1), &[(3400, "800", "vat-81")]).await;
    let line = credit_note_service::LineInput {
        description: "Rabatt".into(),
        quantity: Decimal::ONE,
        unit_price: dec("150"),
        vat_rate_id: Some("vat-81".into()),
        account_id: account_id(db, 3400).await,
    };
    let note = CreditNoteService::create(
        db, "swiss", Some(e.id), day(4, 5), Some(currency_id(db, "CHF").await), None, vec![line], None,
    )
    .await
    .unwrap();
    CreditNoteService::issue(db, &note.id, USER).await.unwrap();
    let f = invoice(db, "swiss", "CHF", day(4, 7), &[(3400, "70", "vat-81")]).await;
    InvoiceService::cancel_invoice(db, &f.id, USER).await.unwrap();
}

async fn purchases(db: &DatabaseConnection) {
    let a = expense(db, "CHF", day(1, 12), "123.45", "vat-vm81").await;
    let francs = account_id(db, 1020).await;
    ExpenseService::pay(db, &a.id, &francs, day(1, 30), None, USER).await.unwrap();
    // Services from abroad, paid from the franc account at another rate.
    for paid in ["820", "790"] {
        let b = expense(db, "USD", day(2, 5), "1000", "vat-bz81").await;
        ExpenseService::pay(db, &b.id, &francs, day(2, 25), Some(dec(paid)), USER).await.unwrap();
    }
    expense(db, "CHF", day(5, 5), "64.20", "vat-vm81").await; // stays unpaid
    let c = expense(db, "CHF", day(5, 6), "10", "vat-vm81").await;
    ExpenseService::cancel(db, &c.id, USER).await.unwrap();
}

/// A statement of the bank: one line for an invoice, one booked by hand.
async fn statement(db: &DatabaseConnection) {
    let inv = invoice(db, "swiss", "CHF", day(5, 10), &[(3400, "300", "vat-81")]).await;
    let entry = |amount: &str, side: &str, text: &str| {
        format!(
            "<Ntry><Amt Ccy=\"CHF\">{amount}</Amt><CdtDbtInd>{side}</CdtDbtInd><BookgDt><Dt>2027-05-20\
             </Dt></BookgDt><AddtlNtryInf>{text}</AddtlNtryInf></Ntry>"
        )
    };
    let xml = format!(
        "<Document><Stmt>{}{}</Stmt></Document>",
        entry("324.30", "CRDT", "Kunde AG"),
        entry("12.50", "DBIT", "Spesen")
    );
    let parsed = BankImportService::parse_camt053(&xml).unwrap();
    BankImportService::import(db, "francs", &parsed).await.unwrap();
    for t in bank_transaction::Entity::find().all(db).await.unwrap() {
        if t.amount > Decimal::ZERO {
            BankReconciliationService::manual_match(db, &t.id, "invoice", &inv.id, USER).await.unwrap();
        } else {
            let (costs, francs) = (account_id(db, 6940).await, account_id(db, 1020).await);
            let account = bank_reconciliation_service::other_account(db, &t.id, &costs, &francs).await.unwrap();
            let parts = vec![Part { kind: "account".into(), target_id: account, ..Part::default() }];
            let request = MatchRequest { parts, difference_account_id: None, may_change_payroll: false };
            BankReconciliationService::match_transaction(db, &t.id, &request, USER).await.unwrap();
        }
    }
}

pub async fn keep_books(db: &DatabaseConnection) {
    company(db).await;
    book(db, day(1, 1), "Eröffnung", &[
        (1020, "50000", None), (1000, "300", None), (2800, "-20000", None), (2970, "-1500", None),
        (9100, "-28800", None),
    ])
    .await;
    sales(db).await;
    purchases(db).await;
    statement(db).await;
    CurrencyExchangeService::record_transfer(
        db, "euros", "francs", dec("1500"), dec("1395.20"), day(6, 10), None, USER,
    )
    .await
    .unwrap();
    let run = PayrollRunService::create(db, 1, 2027).await.unwrap();
    PayrollRunService::calculate(db, &run.id).await.unwrap();
    PayrollRunService::approve(db, &run.id, USER).await.unwrap();
    // By hand: an investment, a loan of the owner, capital, interest, tax and a reversal.
    book(db, day(7, 1), "Notebook", &[(1521, "2000", Some("vat-81")), (1170, "162", None), (1020, "-2162", None)]).await;
    book(db, day(7, 2), "Darlehen", &[(1020, "4000", None), (2260, "-4000", None)]).await;
    book(db, day(7, 3), "Kapital", &[(1020, "5000", None), (2800, "-5000", None)]).await;
    book(db, day(7, 4), "Zins und Spesen", &[(6900, "45.10", None), (6940, "4.90", None), (1000, "-50", None)]).await;
    book(db, day(7, 5), "Steuern", &[(8900, "310", None), (1020, "-310", None)]).await;
    book(db, day(12, 31), "Abgrenzung", &[(1300, "120", None), (6000, "-120", None)]).await;
    let wrong = book(db, day(8, 1), "Falsch", &[(6500, "77", Some("vat-vm81")), (1000, "-77", None)]).await;
    JournalService::reverse_entry(db, &wrong, USER).await.unwrap();
}

async fn year(db: &DatabaseConnection, name: &str) -> String {
    let (years, _) = FiscalYearService::list(db, 1, 10, None).await.unwrap();
    years.into_iter().find(|y| y.name == name).unwrap().id
}

pub async fn close_year(db: &DatabaseConnection) {
    FiscalYearService::close(db, &year(db, "2027").await, USER).await.unwrap();
}

pub async fn first_bookings_of_next_year(db: &DatabaseConnection) {
    let a = invoice(db, "swiss", "CHF", next(1, 10), &[(3400, "100", "vat-81")]).await;
    InvoiceService::mark_paid(db, &a.id, next(1, 20), "francs", None, USER).await.unwrap();
    // A bill of last year is paid now.
    let open = expense::Entity::find().filter(expense::Column::Status.eq("approved"));
    let open = open.one(db).await.unwrap().unwrap();
    let francs = account_id(db, 1020).await;
    ExpenseService::pay(db, &open.id, &francs, next(1, 21), None, USER).await.unwrap();
    let (usd, chf) = (currency_id(db, "USD").await, currency_id(db, "CHF").await);
    ExchangeRateService::create(db, &usd, &chf, dec("0.80"), next(1, 22), None).await.unwrap();
    expense(db, "USD", next(1, 22), "50", "vat-bz81").await;
    FiscalYearService::close(db, &year(db, "2028").await, USER).await.unwrap();
}
