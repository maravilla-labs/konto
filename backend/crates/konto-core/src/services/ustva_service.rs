//! The figures of the German advance VAT return (Umsatzsteuer-Voranmeldung),
//! by the field numbers of the official form USt 1 A 2027 (BMF, 22 December
//! 2026), which differs from the 2026 form only editorially. Nothing is sent;
//! the figures are there to be copied. Read 30 December 2026: the form and its
//! instructions, §§ 13 (1) and 20 UStG.

use chrono::{Days, Months, NaiveDate};
use konto_common::enums::JournalStatus;
use konto_common::error::AppError;
use konto_db::entities::{account, journal_entry, journal_line, vat_rate};
use rust_decimal::{Decimal, RoundingStrategy};
use sea_orm::*;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

use super::account_role::AccountRole;
use super::books_service::german_company;
use super::exchange_rate_service::ExchangeRateService;
use super::sales_booking::round;
use super::ustva_receipts::{counted_entries, Counted};

/// Years whose form is known.
const FORMS: [i32; 2] = [2026, 2027];

#[derive(Debug, Clone, Serialize)]
pub struct Booking {
    pub entry_id: String,
    pub date: NaiveDate,
    pub posting_number: Option<i64>,
    pub description: String,
    pub amount: Decimal,
}

#[derive(Debug, Clone, Serialize)]
pub struct Figure {
    /// Kennzahl of the form
    pub field: u8,
    /// A base is entered in whole euros, a tax with cents
    pub is_base: bool,
    pub amount: Decimal,
    /// Tax the form computes itself from a base, shown for checking
    pub computed_tax: Option<Decimal>,
    pub bookings: Vec<Booking>,
}

#[derive(Debug, Serialize)]
pub struct VatReturn {
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Output VAT counts when the money arrives (§ 20 UStG)
    pub on_payment: bool,
    /// Small businesses file no advance return
    pub small_business: bool,
    pub figures: Vec<Figure>,
    /// Field 83: what is to be paid; negative is a refund
    pub to_pay: Decimal,
    /// Revenue booked without a VAT code; it is in no field
    pub without_code: Vec<Booking>,
    /// Bookings in another currency are counted, at the rate of their own day.
    /// § 16 (6) UStG asks for the monthly average of the BMF, which is not built.
    pub foreign_currency: bool,
}

fn database(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

/// A month (1-12) or a quarter (`quarter` 1-4) of a year.
pub fn period(year: i32, month: Option<u32>, quarter: Option<u32>) -> Result<(NaiveDate, NaiveDate), AppError> {
    let invalid = || AppError::Validation("Choose one month or one quarter".into());
    if !FORMS.contains(&year) {
        return Err(AppError::Validation(format!("The VAT return form for {year} is not known yet")));
    }
    let (first, months) = match (month, quarter) {
        (Some(m @ 1..=12), None) => (m, 1),
        (None, Some(q @ 1..=4)) => (q * 3 - 2, 3),
        _ => return Err(invalid()),
    };
    let from = NaiveDate::from_ymd_opt(year, first, 1).ok_or_else(invalid)?;
    let to = from.checked_add_months(Months::new(months)).and_then(|d| d.checked_sub_days(Days::new(1)));
    Ok((from, to.ok_or_else(invalid)?))
}

/// Field of the base of a sale, by the category and rate of its VAT code.
fn sales_field(rate: &vat_rate::Model) -> Option<u8> {
    Some(match rate.vat_category.as_str() {
        "zero_eu_supply" => 41,
        "zero_export" => 43,
        "zero_reverse_charge" => 21,
        "zero_reverse_charge_domestic" => 60,
        "zero_outside" => 45,
        "exempt" => 48,
        "small_business" => return None,
        _ if rate.rate == Decimal::from(19) => 81,
        _ if rate.rate == Decimal::from(7) => 86,
        _ if rate.rate.is_zero() => 87,
        _ => 35,
    })
}

/// Fields of base and tax of something the company owes the tax on itself.
fn acquisition_fields(rate: &vat_rate::Model) -> (u8, Option<u8>) {
    match rate.id.as_str() {
        "vat-de-eu19" => (89, None),
        "vat-de-eu7" => (93, None),
        id if id.starts_with("vat-de-eub") => (46, Some(47)),
        _ => (84, Some(85)),
    }
}

/// Field of the deductible input tax of a purchase code.
fn input_field(rate: &vat_rate::Model) -> u8 {
    match rate.id.as_str() {
        "vat-de-eu19" | "vat-de-eu7" => 61,
        _ if rate.vat_category == "acquisition" => 67,
        _ => 66,
    }
}

#[derive(Default)]
struct Sums(BTreeMap<u8, Vec<Booking>>);

impl Sums {
    fn add(&mut self, field: u8, entry: &journal_entry::Model, amount: Decimal) {
        if amount.is_zero() {
            return;
        }
        let bookings = self.0.entry(field).or_default();
        match bookings.last_mut().filter(|b| b.entry_id == entry.id) {
            Some(booking) => booking.amount += amount,
            None => bookings.push(booking(entry, amount)),
        }
    }
}

fn booking(entry: &journal_entry::Model, amount: Decimal) -> Booking {
    Booking {
        entry_id: entry.id.clone(),
        date: entry.date,
        posting_number: entry.posting_number,
        description: entry.description.clone(),
        amount,
    }
}

pub async fn vat_return(
    db: &DatabaseConnection,
    year: i32,
    month: Option<u32>,
    quarter: Option<u32>,
) -> Result<VatReturn, AppError> {
    let (from, to) = period(year, month, quarter)?;
    let company = german_company(db)
        .await?
        .ok_or_else(|| AppError::Validation("This report is for German companies".into()))?;
    let mut report = VatReturn {
        from,
        to,
        on_payment: company.vat_on_payment,
        small_business: company.vat_method == "exempt",
        figures: Vec::new(),
        to_pay: Decimal::ZERO,
        without_code: Vec::new(),
        foreign_currency: false,
    };
    if report.small_business {
        return Ok(report);
    }

    let rates: HashMap<String, vat_rate::Model> =
        vat_rate::Entity::find().all(db).await.map_err(database)?.into_iter().map(|r| (r.id.clone(), r)).collect();
    let accounts: HashMap<String, account::Model> =
        account::Entity::find().all(db).await.map_err(database)?.into_iter().map(|a| (a.id.clone(), a)).collect();
    // Where input tax of a purchase code is booked, without a code of its own the general account.
    let general_input = AccountRole::InputVat.account(db).await?.id;

    let dated = journal_entry::Entity::find()
        .filter(journal_entry::Column::Status.eq(JournalStatus::Posted.as_str()))
        .filter(journal_entry::Column::Date.between(from, to))
        .all(db)
        .await
        .map_err(database)?;
    let entries = counted_entries(db, company.vat_on_payment, from, to, dated).await?;

    let base = ExchangeRateService::base_currency(db).await?.id;
    report.foreign_currency = entries.iter().any(|c| c.shown.currency_id.as_ref().is_some_and(|id| *id != base));

    let mut sums = Sums::default();
    for Counted { entry, shown, share, taxed_sales_only, untaxed_only, skip_eu, skip_other } in &entries {
        let lines = journal_line::Entity::find()
            .filter(journal_line::Column::JournalEntryId.eq(&entry.id))
            .all(db)
            .await
            .map_err(database)?;
        let mut inputs: BTreeMap<String, u8> = BTreeMap::new();
        for line in &lines {
            let Some(acct) = accounts.get(&line.account_id) else { continue };
            let debit = line.debit_amount - line.credit_amount;
            let Some(rate) = line.vat_rate_id.as_ref().and_then(|id| rates.get(id)) else {
                if acct.account_type == "revenue" && !taxed_sales_only && !skip_other && !debit.is_zero() {
                    report.without_code.push(booking(shown, -debit));
                }
                continue;
            };
            let purchase = rate.vat_type == "input" || rate.vat_category == "acquisition";
            if purchase {
                if *taxed_sales_only {
                    continue;
                }
                if rate.vat_category == "acquisition" {
                    let (base, tax) = acquisition_fields(rate);
                    sums.add(base, shown, debit);
                    if let Some(tax) = tax {
                        sums.add(tax, shown, round(debit * rate.rate / Decimal::ONE_HUNDRED));
                    }
                }
                if !rate.rate.is_zero() {
                    let account = rate.input_account_id.clone().unwrap_or_else(|| general_input.clone());
                    inputs.insert(account, input_field(rate));
                }
                continue;
            }
            let taxed = !rate.rate.is_zero();
            let skipped = if rate.vat_category == "zero_eu_supply" { *skip_eu } else { *skip_other };
            if skipped || (taxed && *untaxed_only) || (!taxed && *taxed_sales_only) {
                continue;
            }
            if let Some(field) = sales_field(rate) {
                let amount = if taxed { round(-debit * *share) } else { -debit };
                sums.add(field, shown, amount);
                if field == 35 {
                    sums.add(36, shown, round(amount * rate.rate / Decimal::ONE_HUNDRED));
                }
            }
        }
        // Deductible input tax is what was booked to the input tax accounts.
        for line in &lines {
            if let Some(field) = inputs.get(&line.account_id).filter(|_| line.vat_rate_id.is_none()) {
                sums.add(*field, shown, line.debit_amount - line.credit_amount);
            }
        }
    }

    for (field, mut bookings) in sums.0 {
        bookings.sort_by_key(|b| (b.date, b.posting_number));
        let total: Decimal = bookings.iter().map(|b| b.amount).sum();
        let is_base = !matches!(field, 36 | 47 | 61 | 66 | 67 | 85);
        // The form takes bases without cents.
        let amount = if is_base { total.round_dp_with_strategy(0, RoundingStrategy::ToZero) } else { total };
        let percent = match field {
            81 | 89 => Some(19),
            86 | 93 => Some(7),
            _ => None,
        };
        let computed_tax = percent.map(|p| round(amount * Decimal::from(p) / Decimal::ONE_HUNDRED));
        report.figures.push(Figure { field, is_base, amount, computed_tax, bookings });
    }
    report.to_pay = report.figures.iter().fold(Decimal::ZERO, |sum, f| match f.field {
        36 | 47 | 85 => sum + f.amount,
        61 | 66 | 67 => sum - f.amount,
        _ => sum + f.computed_tax.unwrap_or_default(),
    });
    report.without_code.sort_by_key(|b| (b.date, b.posting_number));
    Ok(report)
}
