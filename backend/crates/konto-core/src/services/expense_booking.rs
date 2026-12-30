//! Journal lines for approving and paying an expense.
use konto_common::error::AppError;
use konto_db::entities::{bank_account, company_setting, expense, expense_vat, journal_line, vat_rate};
use konto_db::repository::expense_category_repo::ExpenseCategoryRepo;
use rust_decimal::Decimal;
use sea_orm::*;

use super::account_role::AccountRole;
use super::chart_service::ChartKind;
use super::exchange_rate_service::ExchangeRateService;
use super::journal_service::JournalLineInput;
use super::vat_report::{round_centimes, ACQUISITION};

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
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

/// The category's account, or the one for expenses without a category.
async fn expense_account_id(
    db: &DatabaseConnection,
    exp: &expense::Model,
) -> Result<String, AppError> {
    if let Some(cat_id) = &exp.category_id {
        let category = ExpenseCategoryRepo::find_by_id(db, cat_id).await.map_err(db_err)?;
        if let Some(id) = category.and_then(|c| c.account_id) {
            return Ok(id);
        }
    }
    Ok(AccountRole::Expense.account(db).await?.id)
}

/// Lines for approving, in the ledger currency, and the exchange rate used.
pub(super) async fn approval_lines(
    db: &DatabaseConnection,
    exp: &expense::Model,
) -> Result<(Vec<JournalLineInput>, Option<Decimal>), AppError> {
    let exchange_rate =
        ExchangeRateService::rate_to_base(db, Some(&exp.currency_id), exp.expense_date).await?;
    let factor = exchange_rate.unwrap_or(Decimal::ONE);
    let settings = company_setting::Entity::find().one(db).await.map_err(db_err)?;
    let method = settings.as_ref().map_or("", |s| s.vat_method.as_str());
    let german = ChartKind::of(db).await?.is_german();
    let expense_account = expense_account_id(db, exp).await?;

    // A bill with several rates has a part for each, any other bill is one part.
    let mut parts: Vec<(Option<String>, Decimal, Decimal)> = expense_vat::Entity::find()
        .filter(expense_vat::Column::ExpenseId.eq(&exp.id))
        .order_by_asc(expense_vat::Column::Position)
        .all(db)
        .await
        .map_err(db_err)?
        .into_iter()
        .map(|p| (p.vat_rate_id, p.net, p.vat_amount))
        .collect();
    if parts.is_empty() {
        parts.push((exp.vat_rate_id.clone(), exp.amount, exp.vat_amount));
    }

    let mut lines = Vec::new();
    let mut payable = Decimal::ZERO;
    for (rate_id, net, vat) in parts {
        let (net, vat) = (round_centimes(net * factor), round_centimes(vat * factor));
        payable += net + vat;
        let rate = match &rate_id {
            Some(id) => vat_rate::Entity::find_by_id(id).one(db).await.map_err(db_err)?,
            None => None,
        };
        lines.push(JournalLineInput { vat_rate_id: rate_id, ..debit(&expense_account, net, &exp.description) });
        // A German small business deducts no input tax; for it the tax is a cost.
        let input = match rate.as_ref().and_then(|r| r.input_account_id.clone()) {
            _ if german && method == "exempt" => Some(expense_account.clone()),
            account => account,
        };
        let input = match input {
            Some(id) => id,
            None if vat.is_zero() && rate.as_ref().is_none_or(|r| r.vat_category != ACQUISITION) => String::new(),
            None => AccountRole::InputVat.account(db).await?.id,
        };
        if vat > Decimal::ZERO {
            lines.push(debit(&input, vat, "Input VAT"));
        }
        let Some(rate) = rate.filter(|r| r.vat_category == ACQUISITION) else { continue };
        // Bought from abroad: the supplier charges no VAT, so we owe it.
        let tax = round_centimes(net * rate.rate / Decimal::ONE_HUNDRED);
        if tax > Decimal::ZERO {
            // The net tax rate method has no input tax, so the tax is a cost.
            let debit_account = if method == "flat_rate" { &expense_account } else { &input };
            let owed = match rate.tax_account_id {
                Some(id) => id,
                None => AccountRole::VatOwed.account(db).await?.id,
            };
            lines.push(debit(debit_account, tax, "Acquisition tax"));
            lines.push(credit(&owed, tax, "Acquisition tax"));
        }
    }

    let payables = AccountRole::Payables.account(db).await?;
    lines.push(credit(&payables.id, payable, "Accounts payable"));
    Ok((lines, exchange_rate))
}

/// Currency of the bank account behind a ledger account; cash and unlinked
/// accounts are kept in the ledger currency.
async fn account_currency(
    db: &DatabaseConnection,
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
    db: &DatabaseConnection,
    exp: &expense::Model,
    payment_account_id: &str,
    actual_base_amount: Option<Decimal>,
) -> Result<Vec<JournalLineInput>, AppError> {
    let payables = AccountRole::Payables.account(db).await?;
    let cleared = match &exp.journal_entry_id {
        Some(entry_id) => journal_line::Entity::find()
            .filter(journal_line::Column::JournalEntryId.eq(entry_id))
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
        let role = if paid > cleared { AccountRole::FxLoss } else { AccountRole::FxGain };
        let fx = role.account(db).await?.id;
        lines.push(if paid > cleared {
            debit(&fx, paid - cleared, "Realized FX loss")
        } else {
            credit(&fx, cleared - paid, "Realized FX gain")
        });
    }
    Ok(lines)
}
