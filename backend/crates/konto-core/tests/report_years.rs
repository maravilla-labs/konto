//! Reports over several years, with and without year openings. Invented books;
//! the expected figures are worked out by hand in `report_years_books`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod report_years_books;

use konto_core::services::annual_report_service::AnnualReportService;
use konto_core::services::cash_flow_service::CashFlowService;
use konto_core::services::dashboard_service::DashboardService;
use konto_core::services::report_service::ReportService;
use konto_core::services::settings_service::SettingsService;
use konto_core::services::year_openings;
use konto_db::entities::*;
use report_years_books::*;
use rust_decimal::Decimal;
use sea_orm::*;

#[tokio::test]
async fn every_way_of_keeping_the_books_gives_the_same_figures() {
    for kind in ALL {
        let db = build(kind).await;
        let entries = journal_entry::Entity::find().count(&db).await.unwrap();
        let bank = account_id(&db, 1020).await;
        for (i, year) in YEARS.enumerate() {
            let at = format!("{kind:?} {year}");
            let k = i as i64 + 1;
            let end = day(year, 12, 31);
            let assets = n(20_000 + 6_500 * k);

            let sheet = ReportService::swiss_balance_sheet(&db, end).await.unwrap();
            assert_eq!((sheet.total_assets, sheet.total_liabilities), (assets, assets), "{at}");
            let flat = ReportService::balance_sheet(&db, end).await.unwrap();
            assert_eq!((flat.total_assets, flat.total_liabilities_equity), (assets, assets), "{at}");
            let equity = |no| flat.equity.iter().find(|r| r.account_number == no).map_or(Decimal::ZERO, |r| r.balance);
            assert_eq!((equity(2979), equity(2970), equity(2800)), (n(5_500), n(5_500 * (k - 1)), n(20_000)), "{at}");
            let loan = flat.liabilities.iter().find(|r| r.account_number == 2260).unwrap().balance;
            assert_eq!(loan, n(1_000 * k), "{at}");
            // The grouped sheet shows the same, with the same sign.
            let shown: Vec<_> = sheet.liabilities.iter().flat_map(|s| &s.groups).flat_map(|g| &g.accounts).collect();
            assert_eq!(shown.iter().find(|r| r.account_number == 2979).unwrap().balance, n(5_500), "{at}");

            let start = day(year, 1, 1);
            let pl = ReportService::profit_loss(&db, start, end).await.unwrap();
            let statement = ReportService::swiss_income_statement(&db, start, end).await.unwrap();
            assert_eq!((pl.net_income, statement.subtotals.net_result), (n(5_500), n(5_500)), "{at}");

            let trial = ReportService::trial_balance(&db, Some(end)).await.unwrap();
            assert_eq!(trial.iter().find(|r| r.account_number == 1020).unwrap().balance, assets, "{at}");
            let ledger = ReportService::account_ledger(&db, &bank, None, Some(end)).await.unwrap();
            assert_eq!(ledger.last().unwrap().running_balance, assets, "{at}");

            let flow = CashFlowService::cash_flow_report(&db, start, end).await.unwrap();
            let opening = if k == 1 { 0 } else { 20_000 + 6_500 * (k - 1) };
            assert_eq!((flow.opening_balance, flow.closing_balance), (n(opening), assets), "{at}");
            let nets: Vec<Decimal> = flow.sections.iter().map(|s| s.net).collect();
            let financing = if k == 1 { 21_000 } else { 1_000 };
            assert_eq!(nets, vec![n(5_500), n(0), n(financing)], "{at}");
            assert_eq!(flow.reconciliation_difference, n(0), "{at}");
            let monthly = CashFlowService::monthly_cash_flow(&db, start, end).await.unwrap();
            assert_eq!((monthly.initial_balance, monthly.ending_balance), (n(opening), assets), "{at}");

            let year_id = fiscal_year::Entity::find()
                .filter(fiscal_year::Column::StartDate.eq(start))
                .one(&db)
                .await
                .unwrap()
                .unwrap()
                .id;
            company(&db).await;
            let report = AnnualReportService::build_data(&db, &year_id).await.unwrap();
            assert_eq!(
                (report.current_net_result, report.prior_retained_earnings),
                (n(5_500), n(5_500 * (k - 1))),
                "{at}"
            );
        }
        assert_eq!(DashboardService::get_stats(&db).await.unwrap().cash_balance, n(72_000), "{kind:?}");
        // Nothing was changed or removed to get there.
        assert_eq!(journal_entry::Entity::find().count(&db).await.unwrap(), entries, "{kind:?}");

        let openings = year_openings::find(&db).await.unwrap();
        assert!(openings.differences.is_empty(), "{kind:?} {:?}", openings.differences);
        let repeated = matches!(kind, Books::ImportedBefore | Books::NativeWithOpenings);
        assert_eq!(openings.left_out().len(), if repeated { 28 } else { 0 }, "{kind:?}");
    }
}

#[tokio::test]
async fn differences_are_shown_and_a_person_decides() {
    let db = build(Books::ImportedBefore).await;
    // The opening of 2021 brings a vehicle that no booking before knows.
    let vehicle = book(&db, day(2021, 1, 1), 1530, 9100, 700).await;
    let openings = year_openings::find(&db).await.unwrap();
    let difference = openings.differences.iter().find(|d| d.account_number == 1530).unwrap();
    assert_eq!((difference.date, difference.opening, difference.carried), (day(2021, 1, 1), n(700), n(0)));
    let assets = |db: sea_orm::DatabaseConnection| async move {
        ReportService::balance_sheet(&db, day(2026, 12, 31)).await.unwrap().total_assets
    };
    assert_eq!(assets(db.clone()).await, n(72_000));

    year_openings::decide(&db, &vehicle, Some(true), "user").await.unwrap();
    assert_eq!(assets(db.clone()).await, n(72_700));
    let sheet = ReportService::swiss_balance_sheet(&db, day(2026, 12, 31)).await.unwrap();
    assert_eq!(sheet.total_assets, sheet.total_liabilities);
    // 2021 agrees now; the later openings still lack the vehicle, and say so.
    let openings = year_openings::find(&db).await.unwrap();
    let dates: Vec<_> = openings.differences.iter().filter(|d| d.account_number == 1530).map(|d| d.date).collect();
    assert!(dates.len() == 5 && !dates.contains(&day(2021, 1, 1)), "{dates:?}");

    year_openings::decide(&db, &vehicle, None, "user").await.unwrap();
    assert_eq!(assets(db.clone()).await, n(72_000));

    // A closed year keeps its decision.
    db.execute_unprepared("UPDATE fiscal_years SET status = 'closed' WHERE name = 'FY 2021'").await.unwrap();
    let closed = year_openings::decide(&db, &vehicle, Some(true), "user").await.unwrap_err();
    assert!(closed.to_string().contains("closed"), "{closed}");
    assert_eq!(assets(db.clone()).await, n(72_000));
    assert!(year_openings::decide(&db, "not an opening", Some(true), "user").await.is_err());
}

#[tokio::test]
async fn the_first_opening_of_the_books_counts() {
    let db = empty().await;
    for (date, debit, credit, amount) in opening(2022) {
        book(&db, date, debit, credit, amount).await;
    }
    book(&db, day(2022, 3, 1), 1020, 3400, 100).await;
    let sheet = ReportService::balance_sheet(&db, day(2022, 12, 31)).await.unwrap();
    assert_eq!(sheet.total_assets, n(20_000 + 6_500 * 3 + 100));
    assert!(year_openings::find(&db).await.unwrap().bookings.is_empty());
}

async fn company(db: &DatabaseConnection) {
    SettingsService::get_or_create(db).await.unwrap();
}
