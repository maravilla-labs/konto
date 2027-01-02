use std::collections::HashMap;
use std::io::{Cursor, Read};

use chrono::{NaiveDate, Utc};
use konto_common::error::AppError;
use konto_db::entities::{bank_account, bank_statement, bank_transaction, currency};
use konto_db::repository::bank_transaction_repo::BankTransactionRepo;
use rust_decimal::Decimal;
use sea_orm::*;
use uuid::Uuid;

pub use super::camt053::{ParsedTransaction, Statement};
use super::exchange_rate_service::ExchangeRateService;
use super::iban::normalize_iban;

/// A zip file may hold no more than this when unpacked.
const LARGEST_UNPACKED: u64 = 50 * 1024 * 1024;
const MOST_FILES: usize = 200;

/// What an import did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ImportOutcome {
    pub imported: u64,
    /// Already in the account from an earlier import.
    pub skipped: u64,
}

#[derive(Debug, Clone)]
pub struct ImportedStatement {
    pub bank_account_id: String,
    pub bank_account_name: String,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub opening_balance: Option<Decimal>,
    pub closing_balance: Option<Decimal>,
    pub outcome: ImportOutcome,
    pub batch_id: String,
}

/// Everything the bank tells us about a booking.
type BookingKey = (NaiveDate, NaiveDate, Decimal, String, [Option<String>; 4]);

fn parsed_key(t: &ParsedTransaction) -> BookingKey {
    let refs = [&t.counterparty_name, &t.counterparty_iban, &t.reference, &t.bank_reference];
    (t.transaction_date, t.value_date, t.amount, t.description.clone(), refs.map(Clone::clone))
}

fn stored_key(t: bank_transaction::Model) -> BookingKey {
    let refs = [t.counterparty_name, t.counterparty_iban, t.reference, t.bank_reference];
    (t.transaction_date, t.value_date, t.amount, t.description, refs)
}

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

/// Held from reading the known bookings until the new ones are committed, so
/// two uploads of the same statement cannot both find it missing.
static IMPORTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub struct BankImportService;

impl BankImportService {
    /// The transactions of all statements in a camt.053 file.
    pub fn parse_camt053(xml: &str) -> Result<Vec<ParsedTransaction>, AppError> {
        Ok(super::camt053::read(xml)?.into_iter().flat_map(|s| s.transactions).collect())
    }

    /// Import a file as the bank delivers it, all of it or nothing: a camt.053
    /// file or a zip file with several. Without an account the IBAN in the file
    /// decides. Nothing is booked.
    pub async fn import_file(
        db: &DatabaseConnection,
        bank_account_id: Option<&str>,
        data: &[u8],
    ) -> Result<Vec<ImportedStatement>, AppError> {
        let mut statements = Vec::new();
        for xml in unpack(data)? {
            statements.extend(super::camt053::read(&xml)?);
        }
        let accounts = bank_account::Entity::find().all(db).await.map_err(db_err)?;
        let base = ExchangeRateService::base_currency(db).await?;
        let mut chosen = Vec::new();
        for statement in statements {
            let account = account_of(&accounts, bank_account_id, &statement)?;
            check_currency(db, account, &base, &statement).await?;
            chosen.push((account, statement));
        }

        let _importing = IMPORTING.lock().await;
        let txn = db.begin().await.map_err(db_err)?;
        let mut done = Vec::new();
        for (account, statement) in chosen {
            let batch_id = Uuid::new_v4().to_string();
            let outcome = store(&txn, &account.id, &statement.transactions, &batch_id).await?;
            bank_statement::ActiveModel {
                id: Set(Uuid::new_v4().to_string()),
                bank_account_id: Set(account.id.clone()),
                import_batch_id: Set(batch_id.clone()),
                from_date: Set(statement.from),
                to_date: Set(statement.to),
                opening_balance: Set(statement.opening),
                closing_balance: Set(statement.closing),
                created_at: Set(Utc::now().naive_utc()),
            }
            .insert(&txn)
            .await
            .map_err(db_err)?;
            done.push(ImportedStatement {
                bank_account_id: account.id.clone(),
                bank_account_name: account.name.clone(),
                from: statement.from,
                to: statement.to,
                opening_balance: statement.opening,
                closing_balance: statement.closing,
                outcome,
                batch_id,
            });
        }
        txn.commit().await.map_err(db_err)?;
        Ok(done)
    }

    /// Import parsed transactions, leaving out those already in the account.
    pub async fn import(
        db: &DatabaseConnection,
        bank_account_id: &str,
        transactions: &[ParsedTransaction],
    ) -> Result<ImportOutcome, AppError> {
        let _importing = IMPORTING.lock().await;
        // All or nothing: a failure must not leave half a statement behind.
        let txn = db.begin().await.map_err(db_err)?;
        let outcome = store(&txn, bank_account_id, transactions, &Uuid::new_v4().to_string()).await?;
        txn.commit().await.map_err(db_err)?;
        Ok(outcome)
    }
}

/// The XML files in what was uploaded.
fn unpack(data: &[u8]) -> Result<Vec<String>, AppError> {
    let text = |data: Vec<u8>| {
        String::from_utf8(data).map_err(|_| AppError::Validation("The file is not valid UTF-8".into()))
    };
    if !data.starts_with(b"PK\x03\x04") {
        return Ok(vec![text(data.to_vec())?]);
    }
    let unreadable = |e: zip::result::ZipError| AppError::Validation(format!("The zip file cannot be read: {e}"));
    let too_large = || AppError::Validation("The zip file holds too much. Import its files one by one.".into());
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).map_err(unreadable)?;
    if archive.len() > MOST_FILES {
        return Err(too_large());
    }
    let (mut files, mut left) = (Vec::new(), LARGEST_UNPACKED);
    for i in 0..archive.len() {
        let file = archive.by_index(i).map_err(unreadable)?;
        // macOS adds files of its own.
        if !file.name().to_lowercase().ends_with(".xml") || file.name().starts_with("__MACOSX/") {
            continue;
        }
        let mut content = Vec::new();
        file.take(left + 1).read_to_end(&mut content)
            .map_err(|e| AppError::Validation(format!("The zip file cannot be read: {e}")))?;
        left = left.checked_sub(content.len() as u64).ok_or_else(too_large)?;
        files.push(text(content)?);
    }
    if files.is_empty() {
        return Err(AppError::Validation("There is no XML file in the zip file.".into()));
    }
    Ok(files)
}

fn account_of<'a>(
    accounts: &'a [bank_account::Model],
    wanted: Option<&str>,
    statement: &Statement,
) -> Result<&'a bank_account::Model, AppError> {
    let iban = statement.iban.as_deref().map(normalize_iban);
    let has = |account: &bank_account::Model| {
        let own = [Some(&account.iban), account.qr_iban.as_ref()];
        iban.is_some() && own.into_iter().flatten().any(|i| Some(normalize_iban(i)) == iban)
    };
    let Some(wanted) = wanted else {
        let iban = iban.as_deref().unwrap_or("unknown");
        let mut fitting = accounts.iter().filter(|a| has(a));
        return match (fitting.next(), fitting.next()) {
            (Some(account), None) => Ok(account),
            (Some(_), Some(_)) => Err(AppError::Validation(format!(
                "Several bank accounts have the IBAN {iban}. Choose the account."
            ))),
            _ => Err(AppError::Validation(format!(
                "The statement is for the IBAN {iban}, and no bank account in Konto has it. Add it to the \
                 bank account, or choose the account."
            ))),
        };
    };
    let account = accounts.iter().find(|a| a.id == wanted)
        .ok_or_else(|| AppError::NotFound("Bank account not found".into()))?;
    if let Some(iban) = iban.as_deref().filter(|_| !has(account)) {
        return Err(AppError::Validation(format!(
            "The statement is for the IBAN {iban}, but the account {} has the IBAN {}. Choose the other account, \
             or correct its IBAN in the settings.",
            account.name, account.iban
        )));
    }
    Ok(account)
}

async fn check_currency(
    db: &DatabaseConnection,
    account: &bank_account::Model,
    base: &currency::Model,
    statement: &Statement,
) -> Result<(), AppError> {
    let kept_in = match &account.currency_id {
        Some(id) => currency::Entity::find_by_id(id).one(db).await.map_err(db_err)?.map(|c| c.code),
        None => None,
    };
    let kept_in = kept_in.unwrap_or_else(|| base.code.clone());
    match &statement.currency {
        Some(code) if *code != kept_in => Err(AppError::Validation(format!(
            "The statement is in {code}, but the account {} is kept in {kept_in}. Correct its currency in the \
             settings, or choose the other account.",
            account.name
        ))),
        _ => Ok(()),
    }
}

/// Counts per identical booking rather than checking for existence: two equal
/// card payments on one day are both real, while the same statement (or an
/// overlapping one) adds only what is missing.
async fn store(
    txn: &DatabaseTransaction,
    bank_account_id: &str,
    transactions: &[ParsedTransaction],
    batch_id: &str,
) -> Result<ImportOutcome, AppError> {
    let mut known: HashMap<BookingKey, u32> = HashMap::new();
    for tx in BankTransactionRepo::find_all_by_account(txn, bank_account_id).await.map_err(db_err)? {
        *known.entry(stored_key(tx)).or_default() += 1;
    }
    let mut is_known = |t: &ParsedTransaction| {
        let left = known.get_mut(&parsed_key(t)).filter(|n| **n > 0);
        left.map(|n| *n -= 1).is_some()
    };
    let account = bank_account::Entity::find_by_id(bank_account_id).one(txn).await.map_err(db_err)?;
    let currency_id = account.and_then(|a| a.currency_id);

    let mut outcome = ImportOutcome::default();
    for tx in transactions {
        if is_known(tx) || tx.before.as_deref().is_some_and(&mut is_known) {
            outcome.skipped += 1;
            continue;
        }
        let whole = std::slice::from_ref(tx);
        for part in if tx.parts.is_empty() { whole } else { &tx.parts } {
            if !tx.parts.is_empty() && is_known(part) {
                outcome.skipped += 1;
                continue;
            }
            bank_transaction::ActiveModel {
                id: Set(Uuid::new_v4().to_string()),
                bank_account_id: Set(bank_account_id.to_string()),
                transaction_date: Set(part.transaction_date),
                value_date: Set(part.value_date),
                amount: Set(part.amount),
                currency_id: Set(currency_id.clone()),
                description: Set(part.description.clone()),
                counterparty_name: Set(part.counterparty_name.clone()),
                counterparty_iban: Set(part.counterparty_iban.clone()),
                reference: Set(part.reference.clone()),
                bank_reference: Set(part.bank_reference.clone()),
                status: Set("unmatched".to_string()),
                matched_invoice_id: Set(None),
                matched_expense_id: Set(None),
                matched_journal_entry_id: Set(None),
                import_batch_id: Set(Some(batch_id.to_string())),
                created_at: Set(Utc::now().naive_utc()),
                end_to_end_id: Set(part.end_to_end_id.clone()),
            }
            .insert(txn)
            .await
            .map_err(db_err)?;
            outcome.imported += 1;
        }
    }
    Ok(outcome)
}
