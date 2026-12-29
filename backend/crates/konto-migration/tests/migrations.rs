//! Migration-runner regression tests.
//!
//! These run the real migrator against in-memory SQLite. The cases here exist
//! because of the v0.1.0-beta.7 boot crash: `m20240101_000089` added
//! `projects.currency_id`, then aborted on a project whose free-text currency
//! was the symbol `€`. SQLite kept the committed `ALTER TABLE` but sea-orm never
//! recorded the migration, so every later launch retried it and died with
//! `duplicate column name: currency_id` before the app could start.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use konto_migration::Migrator;
use sea_orm::{ConnectionTrait, Database, DatabaseBackend, DatabaseConnection, Statement};
use sea_orm_migration::MigratorTrait;

const CURRENCY_FK: &str = "m20240101_000089_alter_projects_currency_fk";
const FX_SEED: &str = "m20240101_000091_seed_fx_default_accounts";

async fn connect() -> DatabaseConnection {
    Database::connect("sqlite::memory:").await.unwrap()
}

/// `Migrator::up` takes a *count* of migrations to apply, not a version, and the
/// list index does not track the `m20240101_0000NN_` numbering. Resolve the
/// count that stops immediately before the named migration.
fn steps_before(name: &str) -> u32 {
    let idx = Migrator::migrations()
        .iter()
        .position(|m| m.name().starts_with(name))
        .unwrap_or_else(|| panic!("no migration named {name}"));
    u32::try_from(idx).unwrap()
}

async fn exec(db: &DatabaseConnection, sql: &str) {
    db.execute(Statement::from_string(DatabaseBackend::Sqlite, sql.to_owned()))
        .await
        .unwrap_or_else(|e| panic!("failed: {sql}\n{e}"));
}

async fn scalar(db: &DatabaseConnection, sql: &str) -> Option<String> {
    db.query_one(Statement::from_string(DatabaseBackend::Sqlite, sql.to_owned()))
        .await
        .unwrap()
        .and_then(|row| row.try_get::<Option<String>>("", "v").ok().flatten())
}

async fn has_column(db: &DatabaseConnection, table: &str, column: &str) -> bool {
    scalar(
        db,
        &format!("SELECT name AS v FROM pragma_table_info('{table}') WHERE name = '{column}'"),
    )
    .await
    .is_some()
}

/// The baseline: a clean database migrates all the way up.
#[tokio::test]
async fn migrates_from_empty() {
    let db = connect().await;
    Migrator::up(&db, None).await.expect("fresh migration run");

    assert!(has_column(&db, "projects", "currency_id").await);
    assert!(!has_column(&db, "projects", "currency").await);
}

/// Migrations must be re-runnable over their own partial output. SQLite commits
/// DDL as each statement executes and sea-orm only records a migration once `up`
/// returns `Ok`, so an abort mid-migration leaves the finished statements behind
/// and the whole migration is retried on the next boot.
#[tokio::test]
async fn recovers_from_half_applied_currency_migration() {
    let db = connect().await;

    // Stop just before the migration that half-applied in beta.7.
    Migrator::up(&db, Some(steps_before(CURRENCY_FK)))
        .await
        .expect("migrate up to the currency migration");
    exec(
        &db,
        "INSERT INTO projects (id, name, status, currency, created_at, updated_at)
         VALUES ('p1', 'Half applied', 'active', 'CHF', '2026-01-01', '2026-01-01')",
    )
    .await;

    // Reproduce exactly the state the crashing installs were left in: the column
    // exists and is backfilled, but the migration was never recorded.
    exec(&db, "ALTER TABLE projects ADD COLUMN currency_id TEXT NULL").await;
    exec(
        &db,
        "UPDATE projects SET currency_id = (SELECT id FROM currencies WHERE code = 'CHF')",
    )
    .await;

    Migrator::up(&db, None)
        .await
        .expect("must recover from a half-applied 089 instead of `duplicate column name`");

    assert!(!has_column(&db, "projects", "currency").await);
    assert_eq!(
        scalar(&db, "SELECT currency_id AS v FROM projects WHERE id = 'p1'").await,
        scalar(&db, "SELECT id AS v FROM currencies WHERE code = 'CHF'").await,
    );
}

/// The other half of the beta.7 failure: a currency stored as a symbol rather
/// than an ISO code. It must map to the right currency, and — critically — must
/// never abort the migration run, because a user whose app cannot boot has no
/// way to correct the data.
#[tokio::test]
async fn maps_symbols_and_never_aborts_on_unknown_currency() {
    let db = connect().await;
    Migrator::up(&db, Some(steps_before(CURRENCY_FK)))
        .await
        .expect("migrate up to the currency migration");

    for (id, currency) in [
        ("p-symbol", "€"),
        ("p-lowercase", "chf"),
        ("p-padded", " USD "),
        ("p-garbage", "Schweizer Franken"),
    ] {
        exec(
            &db,
            &format!(
                "INSERT INTO projects (id, name, status, currency, created_at, updated_at)
                 VALUES ('{id}', '{id}', 'active', '{currency}', '2026-01-01', '2026-01-01')"
            ),
        )
        .await;
    }

    Migrator::up(&db, None)
        .await
        .expect("an unmappable currency must not fail the migration run");

    let code_of = |id: &'static str| {
        let db = &db;
        async move {
            scalar(
                db,
                &format!(
                    "SELECT c.code AS v FROM projects p
                     LEFT JOIN currencies c ON c.id = p.currency_id
                     WHERE p.id = '{id}'"
                ),
            )
            .await
        }
    };

    assert_eq!(code_of("p-symbol").await.as_deref(), Some("EUR"));
    assert_eq!(code_of("p-lowercase").await.as_deref(), Some("CHF"));
    assert_eq!(code_of("p-padded").await.as_deref(), Some("USD"));
    // Unmappable: left unset for the user to fix, not guessed at.
    assert_eq!(code_of("p-garbage").await, None);
}

/// Seed migrations must not double-insert when replayed after a partial run.
#[tokio::test]
async fn fx_default_accounts_seed_is_idempotent() {
    let db = connect().await;
    Migrator::up(&db, Some(steps_before(FX_SEED)))
        .await
        .expect("migrate up to the FX seed migration");

    // A previous aborted run got one of the two rows in.
    exec(
        &db,
        "INSERT INTO default_accounts (id, setting_key, description)
         VALUES ('leftover', 'fx_gain_account', 'partial run')",
    )
    .await;

    Migrator::up(&db, None).await.expect("replay seed");

    assert_eq!(
        scalar(
            &db,
            "SELECT COUNT(*) || '' AS v FROM default_accounts
             WHERE setting_key IN ('fx_gain_account', 'fx_loss_account')"
        )
        .await
        .as_deref(),
        Some("2"),
    );
}

/// Reversals were created as drafts; posting one subtracted the amount twice.
#[tokio::test]
async fn marks_old_reversals_as_reversed() {
    let db = connect().await;
    let before = steps_before("m20240101_000093_fix_reversals_unique_numbers");
    Migrator::up(&db, Some(before)).await.unwrap();
    let entry = |id: &str, reference: &str, description: &str, status: &str| {
        format!(
            "INSERT INTO journal_entries (id, date, reference, description, status, created_at, updated_at) \
             VALUES ('{id}', '2027-01-10', '{reference}', '{description}', '{status}', '2027-01-10', '2027-01-10')"
        )
    };
    exec(&db, &entry("o1", "RE-1", "Invoice 1", "reversed")).await;
    exec(&db, &entry("r1", "REV-RE-1", "Reversal of: Invoice 1", "draft")).await;
    exec(&db, &entry("o2", "RE-2", "Invoice 2", "reversed")).await;
    exec(&db, &entry("r2", "REV-RE-2", "Reversal of: Invoice 2", "posted")).await;
    exec(&db, &entry("x", "REV-OTHER", "My own note", "draft")).await;

    Migrator::up(&db, None).await.unwrap();

    let status = |id: &'static str| format!("SELECT status AS v FROM journal_entries WHERE id = '{id}'");
    assert_eq!(scalar(&db, &status("r1")).await.as_deref(), Some("reversed"));
    assert_eq!(scalar(&db, &status("r2")).await.as_deref(), Some("reversed"));
    assert_eq!(scalar(&db, &status("x")).await.as_deref(), Some("draft"));
}

/// `DECIMAL` columns store whole numbers as INTEGER, which made every new
/// expense unreadable. An aborted earlier run must not lose the amounts.
#[tokio::test]
async fn expense_amount_columns_become_real() {
    for half_applied in [false, true] {
        let db = connect().await;
        let before = steps_before("m20240101_000100_fix_expense_decimal_columns");
        Migrator::up(&db, Some(before)).await.unwrap();
        exec(&db, "PRAGMA foreign_keys = OFF").await;
        exec(
            &db,
            "INSERT INTO expenses (id, description, amount, currency_id, vat_amount, total, \
             expense_date, status, advances, total_reimbursement, created_at, updated_at) \
             VALUES ('e1', 'Trip', 100, 'x', 0, 100, '2027-01-10', 'pending', 40, 59.5, \
             '2027-01-10', '2027-01-10')",
        )
        .await;
        if half_applied {
            exec(&db, "ALTER TABLE expenses ADD COLUMN advances_real REAL NOT NULL DEFAULT 0.0").await;
            exec(&db, "UPDATE expenses SET advances_real = advances").await;
            exec(&db, "ALTER TABLE expenses DROP COLUMN advances").await;
        }
        Migrator::up(&db, None).await.unwrap();

        let row = "SELECT typeof(advances) || ' ' || advances || ' ' || total_reimbursement AS v FROM expenses";
        assert_eq!(scalar(&db, row).await.as_deref(), Some("real 40.0 59.5"));
        assert!(!has_column(&db, "expenses", "advances_real").await);
        // No other table may have the same problem.
        let decimals = "SELECT group_concat(m.name || '.' || c.name) AS v FROM sqlite_master m, \
             pragma_table_info(m.name) c WHERE m.type = 'table' AND upper(c.type) LIKE 'DECIMAL%'";
        assert_eq!(scalar(&db, decimals).await, None);
    }
}

/// The single payroll set becomes 2026; 2027 copies it and only moves the
/// statutory amounts, except where the company uses its own.
#[tokio::test]
async fn payroll_settings_are_split_by_year() {
    let db = connect().await;
    Migrator::up(&db, Some(steps_before("m20240101_000095_payroll_settings_per_year"))).await.unwrap();
    exec(
        &db,
        "UPDATE payroll_settings SET nbu_rate_employee = 1.23, bvg_coordination_deduction = 10000, \
         payment_bank_account_id = 'bank-1'",
    )
    .await;
    // Runs of an old year were calculated with this set and keep it.
    exec(
        &db,
        "INSERT INTO payroll_runs (id, period_month, period_year, status, run_date, created_at, updated_at) \
         VALUES ('r', 3, 2023, 'paid', '2023-03-25', '2023-03-25', '2023-03-25')",
    )
    .await;
    // Left over from a run that stopped halfway.
    exec(&db, "ALTER TABLE payroll_settings ADD COLUMN year INTEGER NOT NULL DEFAULT 2026").await;

    Migrator::up(&db, None).await.unwrap();

    let years = "SELECT group_concat(year) AS v FROM (SELECT year FROM payroll_settings ORDER BY year)";
    assert_eq!(scalar(&db, years).await.as_deref(), Some("2023,2025,2026,2027"));
    let figures = |year: i32| {
        format!(
            "SELECT CAST(bvg_entry_threshold AS INTEGER) || ' ' || CAST(bvg_coordination_deduction AS INTEGER) \
             || ' ' || CAST(bvg_min_insured_salary AS INTEGER) || ' ' || CAST(bvg_max_insured_salary AS INTEGER) \
             || ' ' || nbu_rate_employee || ' ' || payment_bank_account_id AS v \
             FROM payroll_settings WHERE year = {year}"
        )
    };
    let old = Some("22680 10000 3780 64260 1.23 bank-1");
    assert_eq!(scalar(&db, &figures(2025)).await.as_deref(), old);
    assert_eq!(scalar(&db, &figures(2026)).await.as_deref(), old);
    assert_eq!(
        scalar(&db, &figures(2027)).await.as_deref(),
        Some("23040 10000 3840 65280 1.23 bank-1")
    );
}

#[tokio::test]
async fn expense_payments_recovers_from_a_half_applied_run() {
    let db = connect().await;
    Migrator::up(&db, Some(steps_before("m20240101_000096_expense_payments"))).await.unwrap();
    exec(&db, "ALTER TABLE contacts ADD COLUMN iban VARCHAR NULL").await;
    exec(&db, "ALTER TABLE expenses ADD COLUMN payee_iban VARCHAR NULL").await;

    Migrator::up(&db, None).await.unwrap();

    let columns = "SELECT CAST(COUNT(*) AS TEXT) AS v FROM pragma_table_info('expenses') \
                   WHERE name IN ('payee_iban', 'payment_reference')";
    assert_eq!(scalar(&db, columns).await.as_deref(), Some("2"));
    exec(&db, "SELECT message_id, expense_id, created_at FROM expense_payment_exports").await;
}

/// Mail servers set up before there was a choice keep working.
#[tokio::test]
async fn earlier_email_settings_are_a_mail_server() {
    let db = connect().await;
    let before = steps_before("m20240101_000104_email_provider");
    Migrator::up(&db, Some(before)).await.unwrap();
    exec(&db, "INSERT INTO email_settings (id, smtp_host, smtp_username, smtp_password, from_email, from_name, \
               is_active, created_at, updated_at) VALUES ('1', 'mail.example.com', 'u', 'p', 'a@example.com', \
               'A', 1, '2027-01-01', '2027-01-01')").await;
    Migrator::up(&db, None).await.unwrap();
    let row = scalar(&db, "SELECT provider || ' ' || smtp_host || ' ' || smtp_password AS v FROM email_settings").await;
    assert_eq!(row.as_deref(), Some("smtp mail.example.com p"));
    // Added, but not recorded: the next start must not fail.
    exec(&db, "DELETE FROM seaql_migrations WHERE version LIKE '%000104%'").await;
    Migrator::up(&db, None).await.unwrap();
}

/// Stopped after creating the table, but before it was recorded: the next start
/// must neither fail nor lose keys.
#[tokio::test]
async fn api_keys_survive_a_repeated_migration() {
    let db = connect().await;
    Migrator::up(&db, None).await.unwrap();
    exec(&db, "INSERT INTO users (id, email, password_hash, full_name, language, role_id, is_active, created_at, \
               updated_at) VALUES ('u', 'a@example.com', '-', 'A', 'en', 'role-admin', 1, '2027-01-01', '2027-01-01')").await;
    let add = "INSERT INTO api_keys (id, user_id, name, start, key_hash, read_only, created_at) \
               VALUES ('k', 'u', 'Shop', 'konto_ab', 'hash', 1, '2027-01-01')";
    exec(&db, add).await;
    exec(&db, "DELETE FROM seaql_migrations WHERE version LIKE '%000105%'").await;
    Migrator::up(&db, None).await.unwrap();
    assert_eq!(scalar(&db, "SELECT name AS v FROM api_keys").await.as_deref(), Some("Shop"));
}
