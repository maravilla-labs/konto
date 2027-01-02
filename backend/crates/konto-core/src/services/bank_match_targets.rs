//! What a bank transaction can be matched with, and what each of them books.
use konto_common::enums::JournalStatus;
use konto_common::error::AppError;
use konto_db::entities::{bank_transaction, expense, invoice, journal_line};
use konto_db::repository::bank_match_repo::BankMatchRepo;
use rust_decimal::Decimal;
use sea_orm::*;

use super::expense_difference;
use super::bank_reconciliation_service::{db_err, Context, Part};
use super::expense_service::ExpenseService;
use super::expense_workflow;
use super::exchange_rate_service::ExchangeRateService;
use super::invoice_payments::{self, Payment};
use super::invoice_service::InvoiceService;
use super::invoice_workflow::{currency_or_base, original_invoice_exchange_rate};
use super::journal_service::JournalService;

/// What was done for one part of a transaction.
#[derive(Debug, Default)]
pub(super) struct Booked {
    pub kind: &'static str,
    pub target_id: String,
    /// Part of the transaction, with its sign.
    pub amount: Decimal,
    pub entry_id: Option<String>,
    pub payment_id: Option<String>,
    pub status_before: Option<String>,
}

/// A payment in another currency may differ this much from the last known rate.
fn close_enough(paid: Decimal, expected: Decimal) -> bool {
    (paid - expected).abs() <= expected.abs() / Decimal::TEN
}

fn wrong_direction(what: &str) -> AppError {
    AppError::Validation(format!("Nothing was booked: {what}."))
}

fn too_different(paid: Decimal, expected: Decimal, code: &str) -> AppError {
    AppError::Refused {
        code: "bank_currency_difference",
        message: format!(
            "Nothing was booked: {paid:.2} {code} was paid, but {expected:.2} {code} is open at the known exchange \
             rate. Check that this is the right one. For a part payment, say how much of the invoice it settles (settles)."
        ),
    }
}

impl Context<'_> {
    /// `rest` is what the other parts leave of the transaction. `alone`: this one
    /// is all the transaction pays, so an invoice may be paid in part.
    pub async fn pay(&self, part: &Part, rest: Decimal, alone: bool) -> Result<Booked, AppError> {
        match part.kind.as_str() {
            "invoice" => self.pay_invoice(part, rest, alone).await,
            "expense" => self.pay_expense(part, rest).await,
            "payout" => self.pay_salary(part).await,
            "account" => {
                let amount = part.amount.unwrap_or(rest);
                if amount <= Decimal::ZERO {
                    return Err(AppError::Validation("Nothing of the transaction is left for this account.".into()));
                }
                let entry_id = self.book(self.signed(amount), &part.target_id, &self.text()).await?;
                Ok(self.booked("account", part, amount, Some(entry_id)))
            }
            "entry" => self.link_entry(part).await,
            other => Err(AppError::Validation(format!(
                "\"{other}\" is unknown. Use invoice, expense, payout, payroll_run, account or entry."
            ))),
        }
    }

    pub fn booked(&self, kind: &'static str, part: &Part, amount: Decimal, entry_id: Option<String>) -> Booked {
        let amount = self.signed(amount);
        Booked { kind, target_id: part.target_id.clone(), amount, entry_id, ..Booked::default() }
    }

    async fn pay_invoice(&self, part: &Part, rest: Decimal, alone: bool) -> Result<Booked, AppError> {
        if !self.incoming() {
            return Err(wrong_direction("money that went out cannot pay an invoice to a customer"));
        }
        let inv: invoice::Model = InvoiceService::get_invoice_model(self.db, &part.target_id).await?;
        let fees = super::invoice_balance::balance(self.db, &inv).await?.fee_open;
        if !invoice_payments::can_be_paid(&inv) && fees.is_zero() {
            return Err(AppError::Validation(format!(
                "Nothing was booked: this invoice has the status {}. Only issued invoices with an open amount can be paid.",
                inv.status
            )));
        }
        let open = invoice_payments::open_amount(self.db, &inv).await?;
        let own = currency_or_base(self.db, &self.bank.currency_id).await?;
        let same = own == currency_or_base(self.db, &inv.currency_id).await?;

        let (cleared, taken, actual) = if same {
            // Reminder fees are in the company's currency and can be paid along.
            let due = if currency_or_base(self.db, &inv.currency_id).await? == self.base.id { open + fees } else { open };
            let amount = part.amount.unwrap_or(if alone { due.min(rest) } else { open });
            if amount > due {
                return Err(AppError::Validation(format!(
                    "Nothing was booked: only {open:.2} of this invoice is open, not {amount:.2}."
                )));
            }
            (amount, amount, None)
        } else {
            // Converted on the way: what is settled is paid with what arrived.
            let settles = part.settles.unwrap_or(open);
            if settles <= Decimal::ZERO || settles > open || settles != settles.round_dp(2) {
                return Err(AppError::Validation(format!(
                    "Nothing was booked: only {open:.2} of this invoice is open, not {settles:.2}."
                )));
            }
            let taken = part.amount.unwrap_or(rest);
            let rate = original_invoice_exchange_rate(self.db, &inv).await?.unwrap_or(Decimal::ONE);
            let (paid, expected) = (self.in_base(taken), (settles * rate).round_dp(2));
            if !close_enough(paid, expected) {
                return Err(too_different(paid, expected, &self.base.code));
            }
            (settles, taken, Some(paid))
        };
        let payment = Payment {
            amount: cleared,
            date: self.tx.transaction_date,
            bank_account_id: &self.bank.id,
            actual_base_amount: actual,
            method: Some("bank_transfer".into()),
            reference: self.tx.reference.clone(),
            bank_transaction_id: Some(self.tx.id.clone()),
        };
        let payment = invoice_payments::book_payment(self.db, &inv.id, payment, self.user).await?;
        let booked = self.booked("invoice", part, taken, payment.journal_entry_id);
        Ok(Booked { payment_id: Some(payment.id), ..booked })
    }

    async fn pay_expense(&self, part: &Part, rest: Decimal) -> Result<Booked, AppError> {
        let exp: expense::Model = ExpenseService::get_expense_model(self.db, &part.target_id).await?;
        // A correction can leave something to pay, or to get back from the supplier.
        let difference = match exp.status == "paid" {
            true => expense_difference::open(self.db, &exp.id).await?.0,
            false => Decimal::ZERO,
        };
        if self.incoming() != (difference < Decimal::ZERO) {
            return Err(wrong_direction(if self.incoming() {
                "money that came in cannot pay an expense"
            } else {
                "the supplier owes this difference, so money has to come in"
            }));
        }
        let total = if difference.is_zero() { exp.total } else { difference.abs() };
        let own = currency_or_base(self.db, &self.bank.currency_id).await?;
        let (taken, actual) = if own == exp.currency_id {
            if part.amount.is_some_and(|a| a != total) {
                return Err(AppError::Validation(format!(
                    "Nothing was booked: an expense can only be paid in full, which is {total:.2}."
                )));
            }
            (total, None)
        } else {
            let taken = part.amount.unwrap_or(rest);
            // The rate it stands in the books at.
            let rate = match &exp.journal_entry_id {
                Some(id) => JournalService::get_by_id(self.db, id).await?.0.exchange_rate,
                None => ExchangeRateService::rate_to_base(self.db, Some(&exp.currency_id), exp.expense_date).await?,
            };
            let (paid, expected) = (self.in_base(taken), (total * rate.unwrap_or(Decimal::ONE)).round_dp(2));
            if !close_enough(paid, expected) {
                return Err(too_different(paid, expected, &self.base.code));
            }
            (taken, Some(paid))
        };
        if !difference.is_zero() {
            let (row, entry) = expense_difference::settle(
                self.db, &exp, &self.ledger, self.tx.transaction_date, actual, self.user,
            )
            .await?;
            let booked = self.booked("expense", part, taken, Some(entry));
            return Ok(Booked { payment_id: Some(row), ..booked });
        }
        let paid = expense_workflow::book_payment(
            self.db, &exp.id, &self.ledger, self.tx.transaction_date, actual, self.user,
        )
        .await?;
        Ok(self.booked("expense", part, taken, paid.payment_journal_entry_id))
    }

    /// The payment is in the journal already; nothing is booked again.
    async fn link_entry(&self, part: &Part) -> Result<Booked, AppError> {
        let (entry, lines) = JournalService::get_by_id(self.db, &part.target_id).await?;
        if entry.status != JournalStatus::Posted.as_str() {
            return Err(AppError::Validation("Only a posted journal entry can be matched.".into()));
        }
        if entry_in_use(self.db, &entry.id).await? {
            return Err(AppError::Validation("This journal entry is already matched with another bank transaction.".into()));
        }
        let moved = moved(&lines, &self.ledger);
        let (whole, fits) = (self.tx.amount, self.in_base(self.tx.amount));
        let fits = if self.rate.is_some() { close_enough(moved, fits) } else { moved == fits };
        if !fits {
            return Err(AppError::Validation(format!(
                "This journal entry changes the bank account by {moved:.2}, not by {whole:.2}."
            )));
        }
        Ok(self.booked("entry", part, whole.abs(), Some(entry.id)))
    }
}

/// How much the lines change an account; positive when money came in.
pub(super) fn moved(lines: &[journal_line::Model], account_id: &str) -> Decimal {
    lines.iter().filter(|l| l.account_id == account_id).map(|l| l.debit_amount - l.credit_amount).sum::<Decimal>().round_dp(2)
}

/// Whether a bank transaction already stands behind this journal entry.
pub(super) async fn entry_in_use(db: &impl ConnectionTrait, entry_id: &str) -> Result<bool, AppError> {
    if BankMatchRepo::find_by_entry(db, entry_id).await.map_err(db_err)?.is_some() {
        return Ok(true);
    }
    // Matches from before they were remembered.
    use bank_transaction::Column as Tx;
    let of_invoice = invoice::Entity::find().select_only().column(invoice::Column::Id)
        .filter(invoice::Column::PaymentJournalEntryId.eq(entry_id)).into_query();
    let of_expense = expense::Entity::find().select_only().column(expense::Column::Id)
        .filter(expense::Column::PaymentJournalEntryId.eq(entry_id)).into_query();
    let found = bank_transaction::Entity::find()
        .filter(Tx::Status.eq("matched"))
        .filter(
            Condition::any()
                .add(Tx::MatchedJournalEntryId.eq(entry_id))
                .add(Tx::MatchedInvoiceId.in_subquery(of_invoice))
                .add(Tx::MatchedExpenseId.in_subquery(of_expense)),
        )
        .count(db)
        .await
        .map_err(db_err)?;
    Ok(found > 0)
}
