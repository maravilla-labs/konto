//! Import of bexio exports and opening balances. All data is invented.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use chrono::NaiveDate;
use konto_core::import::import_service::ImportService;
use konto_core::services::dunning_service::DunningService;
use konto_core::services::fiscal_year_service::FiscalYearService;
use konto_core::services::invoice_service::InvoiceService;
use konto_core::services::journal_service::JournalService;
use konto_core::services::report_service::ReportService;
use konto_db::entities::*;
use konto_migration::Migrator;
use rust_decimal::Decimal;
use sea_orm::*;
use sea_orm_migration::MigratorTrait;

const JOURNAL: &str = "Id;Datum;Referenz;Soll;Haben;Beschreibung;Betrag;Buchungswährung;Umrechnungsfaktor;Betrag in Basiswährung;Währung in Basiswährung;MWST\n";

fn date(s: &str) -> NaiveDate {
    s.parse().unwrap()
}

fn chf(s: &str) -> Decimal {
    s.parse().unwrap()
}

async fn setup() -> DatabaseConnection {
    let mut opts = ConnectOptions::new("sqlite::memory:");
    opts.max_connections(1).sqlx_logging(false);
    let db = Database::connect(opts).await.unwrap();
    Migrator::up(&db, None).await.unwrap();
    // Decimal column type: fixed for real by migration 000100.
    for column in ["advances", "total_reimbursement"] {
        db.execute_unprepared(&format!("ALTER TABLE expenses DROP COLUMN {column}")).await.unwrap();
        db.execute_unprepared(&format!(
            "ALTER TABLE expenses ADD COLUMN {column} REAL NOT NULL DEFAULT 0.0"
        ))
        .await
        .unwrap();
    }
    db
}

async fn try_import(db: &DatabaseConnection, kind: &str, file: &str) -> Result<(i32, i32, String), String> {
    let job = ImportService::upload(db, kind, "f", file.as_bytes().to_vec(), None).await.unwrap();
    ImportService::preview(db, &job.id).await.map_err(|e| e.to_string())?;
    let job = ImportService::execute(db, &job.id).await.map_err(|e| e.to_string())?;
    Ok((job.imported_rows.unwrap(), job.error_rows.unwrap(), job.error_log.unwrap_or_default()))
}

async fn import(db: &DatabaseConnection, kind: &str, file: &str) -> (i32, i32, String) {
    try_import(db, kind, file).await.unwrap()
}

async fn balance(db: &DatabaseConnection, number: i32, as_of: &str) -> Decimal {
    let rows = ReportService::trial_balance(db, Some(date(as_of))).await.unwrap();
    rows.iter().find(|r| r.account_number == number).map_or(Decimal::ZERO, |r| r.balance)
}

/// (assets, result shown under 2979, retained under 2970); checks that it balances.
async fn balance_sheet(db: &DatabaseConnection, as_of: &str) -> (Decimal, Decimal, Decimal) {
    let s = ReportService::swiss_balance_sheet(db, date(as_of)).await.unwrap();
    assert_eq!(s.total_assets, s.total_liabilities, "balance sheet {as_of}");
    let b = ReportService::balance_sheet(db, date(as_of)).await.unwrap();
    assert_eq!(b.total_assets, -b.total_liabilities_equity);
    let of = |n| -b.equity.iter().find(|r| r.account_number == n).map_or(Decimal::ZERO, |r| r.balance);
    (s.total_assets, of(2979), of(2970))
}

fn two_years() -> String {
    format!(
        "{JOURNAL}\
1;01.01.2030;Eröffnungsbuchung 1;1020 - Bank;9100 - Eröffnungsbilanz;Vortrag;500;CHF;1;500;CHF;
2;01.01.2030;Eröffnungsbuchung 2;9100 - Eröffnungsbilanz;2800 - Kapital;Vortrag;500;CHF;1;500;CHF;
3;10.02.2030;Rechnung RE-1;1100 - Debitoren;3400 - Ertrag;Beratung;1000;CHF;1;1000;CHF;UO81 (8.10%)
4;10.02.2030;Rechnung RE-1;1100 - Debitoren;2200 - MWST;Beratung;81;CHF;1;81;CHF;UO81 (8.10%)
5;20.03.2030;Rechnung RE-1;1022 - Bank EUR;1100 - Debitoren;Zahlung;1149.99;EUR;0.94;1081;CHF;
6;20.03.2030;Beleg 6;4999 - Neues Konto;1020 - Bank;;100;CHF;1;100;CHF;VM81 (8.10%)
7;20.03.2030;Beleg 7;4999 - Neues Konto;1020 - Bank;Null;0;CHF;1;0;CHF;
8;31.12.2030;Abschluss;9200 - Ergebnis;2979 - Jahresgewinn;Gewinn;900;CHF;1;900;CHF;
9;01.01.2031;Eröffnungsbuchung 9;1020 - Bank;9100 - Eröffnungsbilanz;Vortrag;400;CHF;1;400;CHF;
10;01.01.2031;Eröffnungsbuchung 10;1022 - Bank EUR;9100 - Eröffnungsbilanz;Vortrag;1081;CHF;1;1081;CHF;
11;01.01.2031;Eröffnungsbuchung 11;9100 - Eröffnungsbilanz;2200 - MWST;Vortrag;81;CHF;1;81;CHF;
12;01.01.2031;Eröffnungsbuchung 12;9100 - Eröffnungsbilanz;2800 - Kapital;Vortrag;500;CHF;1;500;CHF;
13;01.01.2031;Eröffnungsbuchung 13;9100 - Eröffnungsbilanz;2979 - Jahresgewinn;Vortrag;900;CHF;1;900;CHF;
14;01.01.2031;Umbuchung;2979 - Jahresgewinn;2970 - Gewinnvortrag;Vortrag;900;CHF;1;900;CHF;
15;05.05.2031;Rechnung RE-2;1020 - Bank;3400 - Ertrag;Beratung;50;CHF;1;50;CHF;XY (0.00%)
"
    )
}

#[tokio::test]
async fn journal_over_two_years_is_complete_and_counted_once() {
    let db = setup().await;
    let (imported, errors, log) = import(&db, "journal", &two_years()).await;
    assert_eq!((imported, errors), (7, 0), "{log}");
    assert!(log.contains("1 skipped, amount is zero: Id 7"));
    assert!(log.contains("2 skipped, year-end result"));
    assert!(log.contains("5 skipped, year-opening"));
    assert!(log.contains("Account 4999 'Neues Konto' was missing"));
    assert!(log.contains("VAT code XY"));
    assert!(!log.contains("the bookings add up to"), "{log}");

    let entries = journal_entry::Entity::find().all(&db).await.unwrap();
    assert!(entries.iter().all(|e| e.status == "posted"));
    // Foreign currency: ledger in CHF, original amount kept.
    assert_eq!(balance(&db, 1022, "2030-12-31").await, chf("1081"));
    assert_eq!(balance(&db, 1100, "2030-12-31").await, Decimal::ZERO);
    let eur = entries.iter().find(|e| e.bexio_id == Some(5)).unwrap();
    let (_, lines) = JournalService::get_by_id(&db, &eur.id).await.unwrap();
    assert!(lines.iter().all(|l| l.currency_amount == Some(chf("1149.99"))));

    // VAT once: on the net row, not again on the tax row.
    let vat = ReportService::vat_report(&db, date("2030-01-01"), date("2030-12-31")).await.unwrap();
    assert_eq!((vat.total_output_taxable, vat.total_output_vat), (chf("1000"), chf("81")));
    assert_eq!(vat.input_vat_material, chf("8.10"));

    // Open year: the result shows without a closing entry.
    assert_eq!(balance_sheet(&db, "2030-12-31").await, (chf("1481"), chf("900"), chf("0")));
    // Closing moves it to 2970 and must not count it twice.
    let year = fiscal_year::Entity::find().filter(fiscal_year::Column::Name.eq("FY 2030"));
    let year = year.one(&db).await.unwrap().unwrap();
    FiscalYearService::close(&db, &year.id, "user").await.unwrap();
    assert_eq!(balance_sheet(&db, "2030-12-31").await, (chf("1481"), chf("0"), chf("900")));
    assert_eq!(balance_sheet(&db, "2031-12-31").await, (chf("1531"), chf("50"), chf("900")));

    let before = journal_line::Entity::find().count(&db).await.unwrap();
    let (imported, errors, _) = import(&db, "journal", &two_years()).await;
    assert_eq!((imported, errors), (0, 0));
    assert_eq!(journal_line::Entity::find().count(&db).await.unwrap(), before);
}

#[tokio::test]
async fn journal_that_starts_later_keeps_its_first_opening() {
    let db = setup().await;
    // The opening lacks the loss of the year before: 9100 does not come out at zero.
    let file = format!(
        "{JOURNAL}\
1;01.01.2030;EB 1;1020 - Bank;9100 - EB;Vortrag;300;CHF;1;300;CHF;
2;01.01.2030;EB 2;9100 - EB;2800 - Kapital;Vortrag;500;CHF;1;500;CHF;
3;02.02.2030;Beleg 3;1020 - Bank;3400 - Ertrag;Honorar;70;CHF;1;70;CHF;
"
    );
    assert_eq!(import(&db, "journal", &file).await.0, 3);
    assert_eq!(balance_sheet(&db, "2030-12-31").await, (chf("370"), chf("-130"), chf("0")));

    let older = format!("{JOURNAL}9;02.02.2029;Beleg 9;1020;3400;Alt;70;CHF;1;70;CHF;\n");
    assert!(try_import(&db, "journal", &older).await.unwrap_err().contains("Nothing was imported"));
}

#[tokio::test]
async fn journal_reports_bad_rows_and_recognises_old_imports() {
    let db = setup().await;
    let row = "7;02.02.2030;Beleg 7;1020;3400;Honorar;70;CHF;1;70;CHF;\n";
    import(&db, "journal", &format!("{JOURNAL}{row}")).await;
    // As left behind by versions that did not keep the Id.
    db.execute_unprepared("UPDATE journal_entries SET bexio_id = NULL").await.unwrap();
    let file = format!(
        "{JOURNAL}{row}\
8;32.02.2030;Beleg 8;1020;3400;Datum;70;CHF;1;70;CHF;
9;02.02.2030;Beleg 9;;3400;Konto;70;CHF;1;70;CHF;
10;02.02.2030;Beleg 7;1020;3400;Zweite Zeile;5;CHF;1;5;CHF;
"
    );
    let (imported, errors, log) = import(&db, "journal", &file).await;
    assert_eq!((imported, errors), (1, 2), "{log}");
    assert_eq!(balance(&db, 1020, "2030-12-31").await, chf("75"));
}

const OPENING: &str = "Datum;Konto;Bezeichnung;Soll;Haben
01.01.2020;1020;Bank;1'500.00;
01.01.2020;1100;Debitoren;1'481.00;
01.01.2020;2000;Kreditoren;;300.00
01.01.2020;2800;Kapital;;1000.00
01.01.2020;2979;Gewinn;;1681.00
";

const ITEMS: &str = "Typ;Nummer;Kontakt;Datum;Fällig am;Offener Betrag;Währung;Kurs
Kunde;RE-00071;Muster AG;15.11.2019;15.12.2019;1'081.00;CHF;
Kunde;RE-00072;Muster AG;15.11.2019;15.12.2019;400.00;EUR;1.00
Lieferant;L-00030;Lieferant GmbH;20.11.2019;20.12.2019;300.00;;
Lieferant;L-00031;Unbekannt;20.11.2019;20.12.2019;300.00;;
";

#[tokio::test]
async fn opening_balances_and_open_items_can_be_settled() {
    let db = setup().await;
    let contacts = "Datensatz ID,Nr.,Kontaktart,Name 1\n1,'000001,Firma,Muster AG\n2,'000002,Firma,Lieferant GmbH\n";
    assert_eq!(import(&db, "contacts", contacts).await.0, 2);
    assert!(try_import(&db, "open_items", ITEMS).await.is_err(), "needs opening balances");

    let unbalanced = OPENING.replace("1681.00", "1680.00");
    assert!(try_import(&db, "opening_balances", &unbalanced).await.unwrap_err().contains("differ by 1"));
    let with_revenue = OPENING.replace("2979", "3400");
    assert_eq!(import(&db, "opening_balances", &with_revenue).await.0, 0);
    assert_eq!(journal_entry::Entity::find().count(&db).await.unwrap(), 0);

    assert_eq!(import(&db, "opening_balances", OPENING).await.0, 5);
    assert!(try_import(&db, "opening_balances", OPENING).await.is_err(), "only once");
    let (imported, errors, log) = import(&db, "open_items", ITEMS).await;
    assert_eq!((imported, errors), (3, 1), "{log}");
    assert!(!log.contains("add up to"), "{log}");
    let (imported, _, log) = import(&db, "open_items", ITEMS).await;
    assert_eq!(imported, 0);
    assert!(log.contains("3 skipped, already in Konto"));

    // Nothing was booked again.
    assert_eq!(balance(&db, 1100, "2020-12-31").await, chf("1481"));
    let pl = ReportService::profit_loss(&db, date("2020-01-01"), date("2020-12-31")).await.unwrap();
    assert_eq!(pl.net_income, Decimal::ZERO);
    assert_eq!(balance_sheet(&db, "2020-01-01").await.1, chf("1681"));

    let open = invoice::Entity::find().all(&db).await.unwrap();
    let find = |n: &str| open.iter().find(|i| i.invoice_number.as_deref() == Some(n)).unwrap().clone();
    let (chf_item, eur_item) = (find("RE-00071"), find("RE-00072"));
    assert!(InvoiceService::cancel_invoice(&db, &chf_item.id, "user").await.is_err());
    assert!(InvoiceService::cancel_invoice(&db, &eur_item.id, "user").await.is_err());

    let overdue = DunningService::get_overdue_invoices(&db).await.unwrap();
    assert_eq!(overdue.len(), 2);
    let level = DunningService::list_levels(&db).await.unwrap().remove(0);
    DunningService::send_reminder(&db, &chf_item.id, &level.id, false, None).await.unwrap();

    // Paying clears 1100 without touching revenue; EUR converts at the opening rate.
    let bank = bank_for(&db, chf_item.currency_id.clone()).await;
    let pay = |id: String, actual| {
        let (db, bank) = (db.clone(), bank.clone());
        async move {
            InvoiceService::mark_paid(&db, &id, date("2020-01-20"), &bank, actual, "user").await.unwrap()
        }
    };
    assert_eq!(pay(chf_item.id, None).await.status, "paid");
    assert_eq!(pay(eur_item.id, Some(chf("390"))).await.status, "paid");
    assert_eq!(balance(&db, 1100, "2020-12-31").await, Decimal::ZERO);
    let pl = ReportService::profit_loss(&db, date("2020-01-01"), date("2020-12-31")).await.unwrap();
    assert_eq!((pl.total_revenue, pl.net_income), (Decimal::ZERO, chf("-10")));

    let supplier = expense::Entity::find().one(&db).await.unwrap().unwrap();
    assert_eq!((supplier.status.as_str(), supplier.total), ("approved", chf("300")));
    assert_eq!(supplier.journal_entry_id, None);

    // A bexio journal of the parallel run brings its own opening rows along.
    let parallel = format!(
        "{JOURNAL}\
1;01.01.2020;EB 1;1020;9100;Vortrag;1500;CHF;1;1500;CHF;
2;02.02.2020;Beleg 2;6500;1020;Papier;20;CHF;1;20;CHF;
"
    );
    assert_eq!(import(&db, "journal", &parallel).await.0, 1);
}

async fn bank_for(db: &DatabaseConnection, currency_id: Option<String>) -> String {
    let account = account::Entity::find().filter(account::Column::Number.eq(1020));
    let account = account.one(db).await.unwrap().unwrap();
    let now = chrono::Utc::now().naive_utc();
    let bank = bank_account::ActiveModel {
        id: Set("bank".into()),
        name: Set("Bank".into()),
        bank_name: Set("Bank".into()),
        iban: Set("CH00".into()),
        bic: Set(None),
        currency_id: Set(currency_id),
        account_id: Set(Some(account.id)),
        qr_iban: Set(None),
        is_default: Set(true),
        created_at: Set(now),
        updated_at: Set(now),
    };
    bank.insert(db).await.unwrap().id
}

#[tokio::test]
async fn contacts_projects_and_time_entries_are_linked_and_added_once() {
    let db = setup().await;
    let contacts = "Datensatz ID,Nr.,Kontaktart,Name 1,Name 2,Mobile,MWST-Nummer,Bemerkungen,Kontaktperson 1 Nachname,Kontaktperson 1 Vorname
1,'000001,Firma,Muster AG,,079,CHE-1,Notiz,Beispiel,Anna
2,'000002,Privat,Beispiel,Anna,,,,,
";
    let projects = "ID;Nr;Projekt;Kontakt;Kontaktperson;Start;Ende;Status;Projekttyp;Budgetierte Zeit gemäss Konditionen
1;000001;Umbau;Muster AG;Anna Beispiel;01.01.2030;31.03.2030;Archiviert;Kundenprojekt;'80:30
2;000002;Umbau;Muster AG;;01.04.2030;;Aktiv;Kundenprojekt;
";
    let time = "Nr.;Name 1;Projekt;Status;Datum;Geschätzter Aufwand;Effektiver Aufwand;Pauschal-Betrag;Tätigkeit;Text
000001;Muster AG;Umbau;Fakturiert;2030-02-01;00:00; 3:15;;Zeichnen;Plan
000001;Muster AG;Umbau;Erledigt;2030-05-01;00:00; 1:00;120.50;Meeting;Sitzung
000001;Muster AG;Umbau;Erledigt;2030-05-01;00:00; 1:00;120.50;Meeting;Sitzung
000001;Muster AG;Umbau;Erledigt;2030-05-01;00:00;viel;;Meeting;Sitzung
";
    for round in 0..2 {
        let first = |n| if round == 0 { n } else { 0 };
        assert_eq!(import(&db, "contacts", contacts).await.0, first(2));
        assert_eq!(import(&db, "projects", projects).await.0, first(2));
        let (imported, errors, log) = import(&db, "time_entries", time).await;
        assert_eq!((imported, errors), (first(3), 1), "{log}");
    }
    // The contact person is the private contact, not a copy of it.
    let all = contact::Entity::find().all(&db).await.unwrap();
    assert_eq!(all.len(), 2);
    let company = all.iter().find(|c| c.bexio_id == Some(1)).unwrap();
    assert_eq!(company.mobile.as_deref(), Some("079"));
    assert_eq!(company.vat_number.as_deref(), Some("CHE-1"));
    assert_eq!(company.customer_number.as_deref(), Some("000001"));
    assert_eq!(contact_relationship::Entity::find().count(&db).await.unwrap(), 1);

    let p = project::Entity::find().order_by_asc(project::Column::Number).all(&db).await.unwrap();
    assert_eq!((p[0].status.as_str(), p[1].status.as_str()), ("archived", "active"));
    assert_eq!(p[0].budget_hours, Some(chf("80.5")));
    assert!(p.iter().all(|p| p.contact_id.as_ref() == Some(&company.id)));
    let t = time_entry::Entity::find().order_by_asc(time_entry::Column::Date).all(&db).await.unwrap();
    assert_eq!((t[0].actual_minutes, t[0].billed), (195, true));
    assert_eq!(t[0].project_id.as_ref(), Some(&p[0].id));
    assert_eq!(t[1].project_id.as_ref(), Some(&p[1].id));
    assert_eq!(t[1].flat_amount, Some(chf("120.50")));
    assert!(t.iter().all(|t| t.activity_type_id.is_some() && t.contact_id.is_some()));
}
