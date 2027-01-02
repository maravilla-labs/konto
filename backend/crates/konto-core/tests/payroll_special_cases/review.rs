//! Yearly ceilings after corrections and with varying pay, approving a run that
//! no longer holds, and matching a run without a salary entry with the bank.

use konto_core::services::bank_import_service::BankImportService;
use konto_core::services::bank_reconciliation_service::{BankReconciliationService, MatchRequest, Part};
use konto_core::services::journal_service::{JournalLineInput, JournalService};
use konto_core::services::lohnausweis_service::LohnausweisService;
use konto_core::services::payout_service::PayoutService;
use konto_core::services::payroll_correction::PayrollCorrectionService as Corrections;
use konto_core::services::payroll_run_approve::LATER_APPROVED;
use konto_core::services::payroll_run_calculate::STALE;
use konto_core::services::payroll_run_service::PayrollRunService;
use konto_core::services::payroll_settings_service::PayrollSettingsService;
use konto_core::services::payroll_thirteenth::Fixed;
use konto_db::entities::{account, bank_transaction, journal_entry};
use rust_decimal::Decimal;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};

use crate::books::{chf, Books, Line, YEAR};

async fn correct(books: &Books, month: i32, salary: &str) -> Decimal {
    let rows = Corrections::preview(&books.db, YEAR, month, Some("A"), Some(chf(salary)), &[]).await.unwrap();
    let payout = rows[0].difference.payout_amount;
    let alv = rows[0].difference.alv_employee;
    Corrections::confirm(&books.db, YEAR, month, "A", Some(chf(salary)), payout, &[], true, None, "user")
        .await
        .unwrap();
    alv
}

/// Unemployment insurance of the employee on a line, corrections included.
fn alv(line: &Line) -> Decimal {
    line.line.alv_employee + line.details.corrections.iter().map(|c| c.difference.alv_employee).sum::<Decimal>()
}

async fn person(salary: &str) -> Books {
    let books = Books::new().await;
    books.person("A", "1990-05-10", salary, "").await;
    PayrollSettingsService::create_year(&books.db, 2028).await.unwrap();
    books
}

async fn year_2028(books: &Books) -> Decimal {
    let mut total = Decimal::ZERO;
    for month in 1..=12 {
        total += alv(&books.month_in(2028, month).await);
    }
    total
}

#[tokio::test]
async fn back_pay_above_a_twelfth_is_insured_over_the_year() {
    let books = person("6000").await;
    books.months(1..=12).await;
    correct(&books, 12, "18000").await;
    // 12 x 6000 and 12000 back pay, all below the yearly ceiling: 84000 x 1.1%.
    assert_eq!(year_2028(&books).await, chf("924"));
}

#[tokio::test]
async fn a_correction_in_the_same_year_is_settled_by_the_later_months() {
    let books = person("6000").await;
    books.month(1).await;
    let mut total = chf("66");
    correct(&books, 1, "18000").await;
    for month in 2..=12 {
        total += alv(&books.month(month).await);
    }
    assert_eq!(total, chf("924"));
    let certificate = LohnausweisService::get_for_employee(&books.db, YEAR, "A").await.unwrap();
    assert_eq!(certificate.total_alv_employee, chf("924"));
    assert_eq!(certificate.total_nbu_employee, chf("1260"));
}

#[tokio::test]
async fn varying_salaries_are_insured_up_to_the_yearly_ceiling() {
    let books = person("15000").await;
    let mut lines = books.months(1..=6).await;
    books.set("A", "gross_monthly_salary = 9000").await;
    lines.extend(books.months(7..=12).await);
    let insured = |of: fn(&Line) -> Decimal| lines.iter().map(of).sum::<Decimal>();
    assert_eq!(insured(|l| l.details.alv.basis), chf("144000"));
    assert_eq!(insured(|l| l.details.uvg.basis), chf("144000"));
}

#[tokio::test]
async fn pay_taken_back_takes_the_contributions_back_too() {
    let books = person("6000").await;
    books.months(11..=12).await;
    correct(&books, 11, "0").await;
    correct(&books, 12, "0").await;
    // 12 x 6000 less 12000 taken back.
    assert_eq!(year_2028(&books).await, chf("660"));
}

#[tokio::test]
async fn an_early_month_of_somebody_who_left_settles_the_whole_year() {
    let books = person("6000").await;
    books.months(1..=6).await;
    books.set("A", "employment_end = '2027-06-30', status = 'terminated'").await;
    // No later salary follows. 48000 in six months is below 74100: all of it counts.
    assert_eq!(correct(&books, 1, "18000").await, chf("132"));
}

async fn refused(books: &Books, run: &str) {
    let error = PayrollRunService::approve(&books.db, run, "user").await.unwrap_err();
    assert!(error.to_string().contains(STALE), "{error}");
}

#[tokio::test]
async fn a_13th_salary_set_later_in_an_earlier_month_is_not_paid_twice() {
    let books = Books::new().await;
    books.person("A", "1990-05-10", "6000", "annual_salary_13th = 1").await;
    books.rules("thirteenth_payment = 'once'").await;
    books.months(1..=10).await;
    let (november, _) = books.calculate(11).await;
    let (december, _) = books.calculate(12).await;
    let by_hand = Some(Fixed { amount: chf("6000"), previous_year: false });
    PayrollRunService::set_thirteenth(&books.db, &november, "A", by_hand).await.unwrap();
    PayrollRunService::approve(&books.db, &november, "user").await.unwrap();
    refused(&books, &december).await;
    PayrollRunService::calculate(&books.db, &december).await.unwrap();
    PayrollRunService::approve(&books.db, &december, "user").await.unwrap();
    let certificate = LohnausweisService::get_for_employee(&books.db, YEAR, "A").await.unwrap();
    assert_eq!(certificate.total_thirteenth, chf("6000"));
}

#[tokio::test]
async fn the_allowance_of_a_run_calculated_too_early_is_not_approved() {
    let books = Books::new().await;
    books.person("A", "1961-01-10", "3000", "sex = 'male'").await;
    // Most of January is unpaid, so February may use what January left free.
    books.sql("INSERT INTO employee_leaves (id, employee_id, start_date, end_date, bvg_continues, created_at) \
         VALUES ('l', 'A', '2027-01-03', '2027-01-31', 1, '2027-01-01 00:00:00')").await;
    let (january, _) = books.calculate(1).await;
    let (february, _) = books.calculate(2).await;
    PayrollRunService::approve(&books.db, &january, "user").await.unwrap();
    refused(&books, &february).await;
}

#[tokio::test]
async fn a_run_with_only_a_correction_is_matched_with_the_bank() {
    let books = Books::new().await;
    books.person("A", "1990-05-10", "6000", "").await;
    books.months(1..=2).await;
    books.set("A", "employment_end = '2027-02-28', status = 'terminated'").await;
    correct(&books, 2, "7000").await;
    let (run, _) = books.calculate(3).await;
    PayrollRunService::approve(&books.db, &run, "user").await.unwrap();
    imitate_correction_entry(&books, &run).await;
    let paid = PayoutService::generate_payouts(&books.db, &run).await.unwrap()[0].amount;

    books.sql("INSERT INTO bank_accounts (id, name, bank_name, iban, account_id, is_default, created_at, updated_at) \
         SELECT 'b', 'Konto', 'Musterbank', 'CH4889144123456789012', id, 0, '2026-01-01 00:00:00', \
         '2026-01-01 00:00:00' FROM accounts WHERE number = 1020").await;
    let statement = format!(
        "<Document><Stmt><Ntry><Amt Ccy=\"CHF\">{paid:.2}</Amt><CdtDbtInd>DBIT</CdtDbtInd><BookgDt><Dt>2027-03-31</Dt>\
         </BookgDt><AddtlNtryInf>Lohn</AddtlNtryInf></Ntry></Stmt></Document>"
    );
    let parsed = BankImportService::parse_camt053(&statement).unwrap();
    BankImportService::import(&books.db, "b", &parsed).await.unwrap();
    let line = bank_transaction::Entity::find().one(&books.db).await.unwrap().unwrap();
    let entries_before_matching = journal_entry::Entity::find().all(&books.db).await.unwrap().len();
    let parts = vec![Part { kind: "payroll_run".into(), target_id: run.clone(), ..Part::default() }];
    let request = MatchRequest { parts, difference_account_id: None, may_change_payroll: true };
    BankReconciliationService::match_transaction(&books.db, &line.id, &request, "user").await.unwrap();
    assert_eq!(PayrollRunService::get(&books.db, &run).await.unwrap().status, "paid");
    // The money left the account the wages were booked from: nothing to move.
    let moved = journal_entry::Entity::find().all(&books.db).await.unwrap().len();
    assert_eq!(moved, entries_before_matching);
}

/// A hand-made entry that looks like one of the run, paying from another account.
async fn imitate_correction_entry(books: &Books, run: &str) {
    let run = PayrollRunService::get(&books.db, run).await.unwrap();
    let account = |number: i32| account::Entity::find().filter(account::Column::Number.eq(number)).one(&books.db);
    let (cash, wages) = (account(1000).await.unwrap().unwrap().id, account(5000).await.unwrap().unwrap().id);
    let line = |account_id: String, debit: &str, credit: &str| JournalLineInput {
        account_id,
        debit_amount: chf(debit),
        credit_amount: chf(credit),
        description: Some("Lohnauszahlung".into()),
        vat_rate_id: None,
    };
    let (entry, _) = JournalService::create(
        &books.db,
        run.run_date,
        "Payroll correction 02/2027",
        Some("PAYROLL-CORR-02/2027".into()),
        None,
        None,
        Some("user".into()),
        vec![line(cash, "0", "853.5"), line(wages, "853.5", "0")],
    )
    .await
    .unwrap();
    JournalService::post_entry(&books.db, &entry.id).await.unwrap();
}

#[tokio::test]
async fn an_earlier_month_is_not_approved_after_a_later_one() {
    let books = Books::new().await;
    books.person("A", "1990-05-10", "6000", "").await;
    books.months(1..=10).await;
    let (november, _) = books.calculate(11).await;
    books.month(12).await;
    let error = PayrollRunService::approve(&books.db, &november, "user").await.unwrap_err();
    assert!(error.to_string().contains(LATER_APPROVED), "{error}");
}
