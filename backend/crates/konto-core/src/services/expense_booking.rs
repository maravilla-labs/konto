//! Journal lines for approving and paying an expense.
use konto_common::error::AppError;
use konto_db::entities::{account, bank_account, company_setting, expense, journal_line, vat_rate};
use konto_db::repository::account_repo::AccountRepo;
use konto_db::repository::expense_category_repo::ExpenseCategoryRepo;
use rust_decimal::Decimal;
use sea_orm::*;

use super::default_account_service::DefaultAccountService;
use super::document_rate;
use super::exchange_rate_service::ExchangeRateService;
use super::journal_service::JournalLineInput;
use super::vat_report::{round_centimes, ACQUISITION};

const PAYABLES: i32 = 2000;
const INPUT_VAT: i32 = 1170;
const VAT_OWED: i32 = 2200;

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

async fn find_account_by_number(
    db: &impl ConnectionTrait,
    number: i32,
) -> Result<account::Model, AppError> {
    AccountRepo::find_by_number(db, number)
        .await
        .map_err(db_err)?
        .ok_or_else(|| AppError::NotFound(format!("Account {number} not found")))
}

fn debit(account_id: &str, amount: Decimal, text: &str) -> JournalLineInput {
    JournalLineInput {
        account_id: account_id.to_string(),
        debit_amount: amount,
        credit_amount: Decimal::ZERO,
        description: Some(text.to_string()),
        vat_rate_id: None,
    }
}

fn credit(account_id: &str, amount: Decimal, text: &str) -> JournalLineInput {
    JournalLineInput {
        debit_amount: Decimal::ZERO,
        credit_amount: amount,
        ..debit(account_id, amount, text)
    }
}

/// The category's account, or 4400 when the category has none.
async fn expense_account_id(
    db: &impl ConnectionTrait,
    exp: &expense::Model,
) -> Result<String, AppError> {
    if let Some(cat_id) = &exp.category_id {
        let category = ExpenseCategoryRepo::find_by_id(db, cat_id).await.map_err(db_err)?;
        if let Some(id) = category.and_then(|c| c.account_id) {
            return Ok(id);
        }
    }
    Ok(find_account_by_number(db, 4400).await?.id)
}

/// Lines for approving, in the ledger currency, and the exchange rate used.
pub(super) async fn approval_lines(
    db: &impl ConnectionTrait,
    exp: &expense::Model,
    // The rate of an earlier booking, to keep it.
    booked_rate: Option<Option<Decimal>>,
) -> Result<(Vec<JournalLineInput>, Option<Decimal>), AppError> {
    // Without one, such as an old booking with none, it is looked up.
    let exchange_rate = match booked_rate.flatten() {
        Some(rate) => Some(rate),
        None => match document_rate::stored(db, Some(&exp.currency_id), exp.expense_date).await? {
            Some(found) => {
                Some(found.usable.as_ref().ok_or_else(|| found.missing(exp.expense_date))?.rate)
            }
            None => None,
        },
    };
    let factor = exchange_rate.unwrap_or(Decimal::ONE);
    let net = round_centimes(exp.amount * factor);
    let vat = round_centimes(exp.vat_amount * factor);

    let expense_account = expense_account_id(db, exp).await?;
    let mut lines = vec![JournalLineInput {
        vat_rate_id: exp.vat_rate_id.clone(),
        ..debit(&expense_account, net, &exp.description)
    }];
    if vat > Decimal::ZERO {
        let input_vat = find_account_by_number(db, INPUT_VAT).await?;
        lines.push(debit(&input_vat.id, vat, "Input VAT"));
    }

    let rate = match &exp.vat_rate_id {
        Some(id) => vat_rate::Entity::find_by_id(id).one(db).await.map_err(db_err)?,
        None => None,
    };
    if let Some(rate) = rate.filter(|r| r.vat_category == ACQUISITION) {
        // Service from abroad: the supplier charges no Swiss VAT, so we owe it.
        let tax = round_centimes(net * rate.rate / Decimal::ONE_HUNDRED);
        if tax > Decimal::ZERO {
            let settings = company_setting::Entity::find().one(db).await.map_err(db_err)?;
            let flat_rate = settings.is_some_and(|s| s.vat_method == "flat_rate");
            // The net tax rate method has no input tax, so the tax is a cost.
            let debit_account = if flat_rate {
                expense_account
            } else {
                find_account_by_number(db, INPUT_VAT).await?.id
            };
            let owed = find_account_by_number(db, VAT_OWED).await?;
            lines.push(debit(&debit_account, tax, "Acquisition tax"));
            lines.push(credit(&owed.id, tax, "Acquisition tax"));
        }
    }

    let payables = find_account_by_number(db, PAYABLES).await?;
    lines.push(credit(&payables.id, net + vat, "Accounts payable"));
    Ok((lines, exchange_rate))
}

/// Paying (or getting back, if negative) `base` of what stands on the payables account.
pub(super) async fn difference_lines(
    db: &impl ConnectionTrait,
    exp: &expense::Model,
    account_id: &str,
    base: Decimal,
    actual_base_amount: Option<Decimal>,
) -> Result<Vec<JournalLineInput>, AppError> {
    let own = ExchangeRateService::base_currency(db).await?.id;
    let converted = account_currency(db, account_id, &own).await? != exp.currency_id && exp.currency_id != own;
    let paid = match actual_base_amount {
        Some(actual) if converted && actual > Decimal::ZERO => round_centimes(actual) * if base < Decimal::ZERO { -Decimal::ONE } else { Decimal::ONE },
        _ if converted => {
            return Err(AppError::Validation("This payment converts currency: enter the amount that left the account".into()))
        }
        _ => base,
    };
    adjustment_lines(db, account_id, base, paid, "Supplier payment").await
}

/// Lowers payables by `cleared` and the account by `paid`, both signed; the rest
/// is an exchange result.
pub(super) async fn adjustment_lines(
    db: &impl ConnectionTrait,
    account_id: &str,
    cleared: Decimal,
    paid: Decimal,
    text: &str,
) -> Result<Vec<JournalLineInput>, AppError> {
    let payables = find_account_by_number(db, PAYABLES).await?;
    let signed = |id: &str, amount: Decimal| {
        if amount > Decimal::ZERO { debit(id, amount, text) } else { credit(id, -amount, text) }
    };
    let mut lines = Vec::new();
    if !cleared.is_zero() {
        lines.push(signed(&payables.id, cleared));
    }
    if !paid.is_zero() {
        lines.push(signed(account_id, -paid));
    }
    let rest = cleared - paid;
    if !rest.is_zero() {
        let key = if rest < Decimal::ZERO { "fx_loss_account" } else { "fx_gain_account" };
        let fx = DefaultAccountService::get_by_key(db, key)
            .await?
            .and_then(|d| d.account_id)
            .ok_or_else(|| AppError::Validation(format!("{key} not configured")))?;
        lines.push(signed(&fx, -rest));
    }
    Ok(lines)
}

/// What an entry puts on the payables account.
pub(super) async fn payable_of(db: &impl ConnectionTrait, lines: &[JournalLineInput]) -> Result<Decimal, AppError> {
    let payables = find_account_by_number(db, PAYABLES).await?;
    Ok(lines.iter().filter(|l| l.account_id == payables.id).map(|l| l.credit_amount - l.debit_amount).sum())
}

/// Currency of the bank account behind a ledger account; cash and unlinked
/// accounts are kept in the ledger currency.
pub(super) async fn account_currency(
    db: &impl ConnectionTrait,
    account_id: &str,
    base: &str,
) -> Result<String, AppError> {
    let bank = bank_account::Entity::find()
        .filter(bank_account::Column::AccountId.eq(account_id))
        .one(db)
        .await
        .map_err(db_err)?;
    Ok(bank.and_then(|b| b.currency_id).unwrap_or_else(|| base.to_string()))
}

/// Lines for paying. The payable is cleared with exactly the amount it was
/// booked at; if the payment converted money, the difference is an FX result.
pub(super) async fn payment_lines(
    db: &impl ConnectionTrait,
    exp: &expense::Model,
    payment_account_id: &str,
    actual_base_amount: Option<Decimal>,
) -> Result<Vec<JournalLineInput>, AppError> {
    super::journal_reversal::ensure_booked(db, exp.journal_entry_id.as_deref()).await?;
    let payables = find_account_by_number(db, PAYABLES).await?;
    let booked_in = super::books_state::booking_entries(db, exp).await?;
    let cleared = match exp.journal_entry_id {
        Some(_) => journal_line::Entity::find()
            .filter(journal_line::Column::JournalEntryId.is_in(booked_in))
            .filter(journal_line::Column::AccountId.eq(&payables.id))
            .all(db)
            .await
            .map_err(db_err)?
            .iter()
            .map(|l| l.credit_amount - l.debit_amount)
            .sum(),
        None => exp.total,
    };

    let base = ExchangeRateService::base_currency(db).await?.id;
    let paid_from = account_currency(db, payment_account_id, &base).await?;
    let paid = match actual_base_amount {
        _ if paid_from == exp.currency_id => cleared,
        Some(actual) if actual > Decimal::ZERO => round_centimes(actual),
        Some(_) => return Err(AppError::Validation("The amount paid must be positive".into())),
        None if exp.currency_id == base => cleared,
        None => {
            return Err(AppError::Validation(
                "This payment converts currency: enter the amount that left the account".into(),
            ))
        }
    };

    let mut lines = vec![
        debit(&payables.id, cleared, "Supplier payment"),
        credit(payment_account_id, paid, "Supplier payment"),
    ];
    if paid != cleared {
        let key = if paid > cleared { "fx_loss_account" } else { "fx_gain_account" };
        let fx = DefaultAccountService::get_by_key(db, key)
            .await?
            .and_then(|d| d.account_id)
            .ok_or_else(|| AppError::Validation(format!("{key} not configured")))?;
        lines.push(if paid > cleared {
            debit(&fx, paid - cleared, "Realized FX loss")
        } else {
            credit(&fx, cleared - paid, "Realized FX gain")
        });
    }
    Ok(lines)
}
