//! For every unrecorded purchase in the books, what its expense record would say.
//! Amounts and VAT are the booked ones; nothing is worked out anew.

use chrono::{Datelike, NaiveDate};
use konto_common::error::AppError;
use konto_db::entities::{contact, expense, expense_category, journal_line};
use rust_decimal::Decimal;
use sea_orm::*;
use serde::Serialize;
use std::collections::{BTreeSet, HashSet};

use super::books_scan::{db_err, Books, Entry};
use super::exchange_rate_service::ExchangeRateService;

/// A booking that paid an open supplier debt of the same amount.
#[derive(Debug, Clone, Serialize)]
pub struct PaymentOption {
    pub entry_id: String,
    pub date: NaiveDate,
    pub reference: Option<String>,
    pub description: String,
    pub account_id: Option<String>,
    pub account_number: Option<i32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Proposal {
    pub entry_id: String,
    /// Further entries that hold the VAT of this purchase.
    pub vat_entry_ids: Vec<String>,
    pub date: NaiveDate,
    pub reference: Option<String>,
    pub description: String,
    /// purchase, salary or fee
    pub kind: &'static str,
    pub account_id: String,
    pub account_number: i32,
    pub account_name: String,
    pub category_id: Option<String>,
    pub category_name: Option<String>,
    pub contact_id: Option<String>,
    pub contact_name: Option<String>,
    pub currency_id: String,
    pub currency: String,
    pub amount: Decimal,
    pub vat_amount: Decimal,
    pub total: Decimal,
    pub vat_rate_id: Option<String>,
    /// direct: paid by the entry itself; payable: booked as owed to the supplier.
    pub payment: &'static str,
    pub payment_account_id: Option<String>,
    pub payments: Vec<PaymentOption>,
    pub can_be_open: bool,
    /// An expense without booking that looks like the same purchase.
    pub duplicate_of: Option<String>,
}

#[derive(Debug, Default, Clone)]
pub struct Filter {
    pub year: Option<i32>,
    pub account_id: Option<String>,
    pub salaries: bool,
    pub fees: bool,
}

#[derive(Debug, Serialize)]
pub struct AccountChoice {
    pub id: String,
    pub number: i32,
    pub name: String,
}

#[derive(Debug, Serialize)]
pub struct Page {
    pub items: Vec<Proposal>,
    pub total: usize,
    pub page: usize,
    pub per_page: usize,
    pub years: Vec<i32>,
    pub accounts: Vec<AccountChoice>,
    /// Left out by the filter, to say so.
    pub hidden_salaries: usize,
    pub hidden_fees: usize,
}

pub async fn list(db: &DatabaseConnection, filter: &Filter, page: usize, per_page: usize) -> Result<Page, AppError> {
    let all = all(db).await?;
    let years: BTreeSet<i32> = all.iter().map(|p| p.date.year()).collect();
    let mut accounts: Vec<AccountChoice> = Vec::new();
    for p in &all {
        if !accounts.iter().any(|a| a.id == p.account_id) {
            accounts.push(AccountChoice { id: p.account_id.clone(), number: p.account_number, name: p.account_name.clone() });
        }
    }
    accounts.sort_by_key(|a| a.number);
    let (mut hidden_salaries, mut hidden_fees) = (0, 0);
    let wanted: Vec<Proposal> = all
        .into_iter()
        .filter(|p| filter.year.is_none_or(|y| p.date.year() == y))
        .filter(|p| filter.account_id.as_ref().is_none_or(|a| &p.account_id == a))
        .filter(|p| match p.kind {
            "salary" if !filter.salaries => { hidden_salaries += 1; false }
            "fee" if !filter.fees => { hidden_fees += 1; false }
            _ => true,
        })
        .collect();
    let (page, per_page) = (page.max(1), per_page.clamp(1, 200));
    let total = wanted.len();
    let items = wanted.into_iter().skip((page - 1).saturating_mul(per_page)).take(per_page).collect();
    Ok(Page { items, total, page, per_page, years: years.into_iter().rev().collect(), accounts, hidden_salaries, hidden_fees })
}

/// Every unrecorded purchase, oldest first.
pub(super) async fn all(db: &impl ConnectionTrait) -> Result<Vec<Proposal>, AppError> {
    let books = Books::load(db).await?;
    let context = Context::load(db).await?;
    let purchases: Vec<(usize, &Entry)> = books.free.iter().enumerate().filter(|(_, e)| is_candidate(&books, e)).collect();
    let mut companions = super::books_vat::companions(&books, &purchases);
    let used: HashSet<usize> = companions.values().flatten().copied().collect();
    let mut found = Vec::new();
    for (i, entry) in purchases {
        let extra: Vec<&Entry> = companions.remove(&i).unwrap_or_default().into_iter().map(|j| &books.free[j]).collect();
        if !used.contains(&i) {
            found.push(context.proposal(&books, entry, &extra));
        }
    }
    Ok(found)
}

fn net<'a>(lines: impl Iterator<Item = &'a journal_line::Model>) -> Decimal {
    lines.map(|l| l.debit_amount - l.credit_amount).sum()
}

pub(super) fn is_candidate(books: &Books, e: &Entry) -> bool {
    net(e.lines.iter().filter(|l| books.is_purchase(l))) > Decimal::ZERO
        && net(e.lines.iter().filter(|l| books.is_money(l))) < Decimal::ZERO
}

struct Context {
    contacts: Vec<contact::Model>,
    categories: Vec<expense_category::Model>,
    unbooked: Vec<expense::Model>,
    base: konto_db::entities::currency::Model,
    currencies: Vec<konto_db::entities::currency::Model>,
}

impl Context {
    async fn load(db: &impl ConnectionTrait) -> Result<Self, AppError> {
        Ok(Self {
            contacts: contact::Entity::find().filter(contact::Column::IsActive.eq(true)).all(db).await.map_err(db_err)?,
            categories: expense_category::Entity::find().filter(expense_category::Column::IsActive.eq(true))
                .order_by_asc(expense_category::Column::Name).all(db).await.map_err(db_err)?,
            unbooked: expense::Entity::find()
                .filter(expense::Column::JournalEntryId.is_null())
                .filter(expense::Column::Status.ne("cancelled"))
                .filter(expense::Column::FromBooks.eq(false))
                .all(db).await.map_err(db_err)?,
            base: ExchangeRateService::base_currency(db).await?,
            currencies: konto_db::entities::currency::Entity::find().all(db).await.map_err(db_err)?,
        })
    }

    fn proposal(&self, books: &Books, e: &Entry, extra: &[&Entry]) -> Proposal {
        let lines: Vec<&journal_line::Model> = e.lines.iter().chain(extra.iter().flat_map(|x| &x.lines)).collect();
        // A foreign amount counts only if every line that matters has one.
        let foreign = e.entry.currency_id.as_ref()
            .filter(|id| **id != self.base.id)
            .filter(|_| lines.iter().all(|l| l.currency_amount.is_some()))
            .and_then(|id| self.currencies.iter().find(|c| &c.id == id));
        let value = |l: &journal_line::Model| {
            let booked = l.debit_amount - l.credit_amount;
            match (foreign, l.currency_amount) {
                (Some(_), Some(amount)) => (if booked < Decimal::ZERO { -amount.abs() } else { amount.abs() }).round_dp(2),
                _ => booked,
            }
        };
        let sum = |keep: &dyn Fn(&journal_line::Model) -> bool| lines.iter().filter(|l| keep(l)).map(|l| value(l)).sum::<Decimal>();
        let purchased = sum(&|l| books.is_purchase(l));
        let input_vat = sum(&|l| books.is_input_vat(l));
        let acquisition = -sum(&|l| books.is_vat_owed(l));
        // Acquisition tax is not on the supplier's bill.
        let (amount, vat_amount) = if acquisition > Decimal::ZERO {
            (purchased + input_vat - acquisition, Decimal::ZERO)
        } else if input_vat >= Decimal::ZERO {
            (purchased, input_vat)
        } else {
            (purchased + input_vat, Decimal::ZERO)
        };
        let total = amount + vat_amount;

        let main = e.lines.iter().filter(|l| books.is_purchase(l)).max_by_key(|l| l.debit_amount - l.credit_amount);
        let account = main.and_then(|l| books.accounts.get(&l.account_id));
        let (account_id, account_number, account_name) =
            account.map(|a| (a.id.clone(), a.number, a.name.clone())).unwrap_or_default();
        let numbers: Vec<i32> = e.lines.iter().filter(|l| books.is_purchase(l))
            .filter_map(|l| books.accounts.get(&l.account_id)).map(|a| a.number).collect();
        let kind = match () {
            _ if numbers.iter().all(|n| (5000..6000).contains(n)) => "salary",
            _ if numbers.iter().all(|n| (6900..7000).contains(n)) => "fee",
            _ => "purchase",
        };
        let rates: HashSet<&Option<String>> = e.lines.iter().filter(|l| books.is_purchase(l)).map(|l| &l.vat_rate_id).collect();
        let vat_rate_id = match rates.len() { 1 => rates.into_iter().next().cloned().flatten(), _ => None };

        let category = self.categories.iter().find(|c| c.account_id.as_deref() == Some(account_id.as_str()));
        let text = std::iter::once(e.entry.description.as_str())
            .chain(e.entry.reference.as_deref())
            .chain(e.lines.iter().filter_map(|l| l.description.as_deref()))
            .collect::<Vec<_>>()
            .join(" ");
        let supplier = super::books_match::supplier(&self.contacts, &text);

        let owed = -lines.iter().filter(|l| books.is_payables(l)).map(|l| l.debit_amount - l.credit_amount).sum::<Decimal>();
        let payable = owed > Decimal::ZERO;
        // Where the money came from, when the entry itself paid.
        let from = lines.iter().filter(|l| books.is_money(l) && l.credit_amount > Decimal::ZERO)
            .max_by_key(|l| l.credit_amount).map(|l| l.account_id.clone());
        let booked_total = -lines.iter().filter(|l| books.is_money(l)).map(|l| l.debit_amount - l.credit_amount).sum::<Decimal>();
        let payments = if payable {
            super::books_match::payments(books, &e.entry, owed, supplier.map(|c| c.name1.as_str()))
        } else {
            Vec::new()
        };
        let duplicate_of = self.unbooked.iter()
            .find(|x| x.total == total && (x.expense_date - e.entry.date).num_days().abs() <= 31)
            .map(|x| x.expense_number.clone().unwrap_or_else(|| x.description.clone()));
        let currency = foreign.unwrap_or(&self.base);

        Proposal {
            entry_id: e.entry.id.clone(),
            vat_entry_ids: extra.iter().map(|x| x.entry.id.clone()).collect(),
            date: e.entry.date,
            reference: e.entry.reference.clone(),
            description: e.entry.description.clone(),
            kind,
            account_id,
            account_number,
            account_name,
            category_id: category.map(|c| c.id.clone()),
            category_name: category.map(|c| c.name.clone()),
            contact_id: supplier.map(|c| c.id.clone()),
            contact_name: supplier.map(|c| c.name1.clone()),
            currency_id: currency.id.clone(),
            currency: currency.code.clone(),
            amount,
            vat_amount,
            total,
            vat_rate_id,
            payment: if payable { "payable" } else { "direct" },
            payment_account_id: from.filter(|_| !payable),
            payments,
            can_be_open: payable && owed == booked_total,
            duplicate_of,
        }
    }
}
