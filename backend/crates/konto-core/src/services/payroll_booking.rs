//! The journal entry of an approved payroll run.

use konto_common::error::AppError;
use konto_db::entities::{payroll_run, payroll_run_line};
use konto_db::repository::account_repo::AccountRepo;
use konto_db::repository::bank_account_repo::BankAccountRepo;
use rust_decimal::Decimal;
use sea_orm::ConnectionTrait;

use super::account_role::AccountRole;
use super::journal_service::JournalLineInput;
use super::payroll_details::PayrollLineDetails;
use super::payroll_run_service::PAYOUT_LINE;
use super::payroll_settlement::Split;
use super::payroll_settings_service::PayrollSettingsService;

/// Placeholders of `build`, each filled with the account of its role.
const ROLES: [(&str, AccountRole); 12] = [
    ("acct-5000", AccountRole::Wages),
    ("acct-5700", AccountRole::CostAhv),
    ("acct-5710", AccountRole::CostFak),
    ("acct-5720", AccountRole::CostBvg),
    ("acct-5730", AccountRole::CostUvg),
    ("acct-5740", AccountRole::CostKtg),
    ("acct-2270", AccountRole::OwedBvg),
    ("acct-2271", AccountRole::OwedAhv),
    ("acct-2272", AccountRole::OwedFak),
    ("acct-2273", AccountRole::OwedUvg),
    ("acct-2274", AccountRole::OwedKtg),
    (WITHHOLDING_TAX, AccountRole::OwedWithholdingTax),
];
const WITHHOLDING_TAX: &str = "acct-2279";
const OWED: &str = "acct-1091";
const CLEARING: i32 = 1091;

pub(super) async fn lines(
    db: &impl ConnectionTrait,
    run: &payroll_run::Model,
    lines: &[payroll_run_line::Model],
) -> Result<Vec<JournalLineInput>, AppError> {
    let pay_from = payment_ledger_account(db, run.period_year).await?;
    resolve(db, build(lines, &pay_from, false)).await
}

/// A journal entry to be written.
pub(super) struct Entry {
    /// The corrected month, as year and month. Empty for the salary entry.
    pub corrects: Option<(i32, i32)>,
    pub description: String,
    pub reference: String,
    pub lines: Vec<JournalLineInput>,
}

/// One entry per corrected month. They are paid together with the salary.
pub(super) async fn corrections(
    db: &impl ConnectionTrait,
    run: &payroll_run::Model,
    split: &Split,
) -> Result<Vec<Entry>, AppError> {
    let pay_from = payment_ledger_account(db, run.period_year).await?;
    let mut months: Vec<((i32, i32), Vec<JournalLineInput>)> = split
        .months
        .iter()
        .map(|(key, lines)| (*key, build(lines, &pay_from, true)))
        .collect();
    if let Some((_, last)) = months.last_mut() {
        // What the salary and the corrections together leave the employees owing.
        last.push(jl(OWED, split.owed, Decimal::ZERO, "Forderung an Mitarbeitende"));
        last.push(jl(&pay_from, Decimal::ZERO, split.owed, PAYOUT_LINE));
    }
    let mut entries = vec![];
    for (key, lines) in months {
        let month = format!("{:02}/{}", key.1, key.0);
        let lines = resolve(db, lines).await?;
        if !lines.is_empty() {
            entries.push(Entry {
                corrects: Some(key),
                description: format!("Payroll correction {month}"),
                reference: format!("PAYROLL-CORR-{month}"),
                lines,
            });
        }
    }
    Ok(entries)
}

/// Fill in the accounts that have another id in some books.
async fn resolve(
    db: &impl ConnectionTrait,
    mut entry: Vec<JournalLineInput>,
) -> Result<Vec<JournalLineInput>, AppError> {
    // A month without pay has no salary to book.
    entry.retain(|l| !l.debit_amount.is_zero() || !l.credit_amount.is_zero());
    // Several lines can name the same account: a run with a new debt of one
    // person and a set-off of another has two for 1091.
    // The accounts chosen for these roles (Settings, Default accounts).
    for (placeholder, role) in ROLES {
        if entry.iter().any(|l| l.account_id == placeholder) {
            let account = role.account(db).await?;
            name(&mut entry, placeholder, &account.id);
        }
    }
    if entry.iter().any(|l| l.account_id == OWED) {
        let account = AccountRepo::find_by_number(db, CLEARING)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .ok_or_else(|| {
                AppError::Validation("An employee owes the company money. Add account 1091 (payroll clearing) first.".into())
            })?;
        name(&mut entry, OWED, &account.id);
    }
    Ok(entry)
}

fn name(entry: &mut [JournalLineInput], placeholder: &str, account_id: &str) {
    for line in entry.iter_mut().filter(|l| l.account_id == placeholder) {
        line.account_id = account_id.to_string();
    }
}

/// The ledger account of the account salaries are paid from, as chosen in the
/// payroll settings.
async fn payment_ledger_account(db: &impl ConnectionTrait, year: i32) -> Result<String, AppError> {
    let settings = PayrollSettingsService::for_year(db, year).await?;
    let Some(id) = settings.payment_bank_account_id.filter(|id| !id.is_empty()) else {
        return Ok(AccountRole::Bank.account(db).await?.id);
    };
    let bank = BankAccountRepo::find_by_id(db, &id)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?
        .ok_or_else(|| AppError::Validation("The payment account for salaries no longer exists. Choose one in the payroll settings.".into()))?;
    bank.account_id.ok_or_else(|| {
        AppError::Validation(format!(
            "The payment account '{}' is not linked to a ledger account. Link one in the bank account settings.",
            bank.name
        ))
    })
}

/// `signed` keeps a negative payout on the payment account.
fn build(lines: &[payroll_run_line::Model], pay_from: &str, signed: bool) -> Vec<JournalLineInput> {
    let mut sg = Decimal::ZERO; // sum gross
    let mut sae = Decimal::ZERO; // sum ahv employee
    let mut sar = Decimal::ZERO; // sum ahv employer
    let mut sle = Decimal::ZERO; // sum alv employee
    let mut slr = Decimal::ZERO; // sum alv employer
    let mut sbe = Decimal::ZERO; // sum bvg employee
    let mut sbr = Decimal::ZERO; // sum bvg employer
    let mut sne = Decimal::ZERO; // sum nbu employee
    let mut sub = Decimal::ZERO; // sum bu employer
    let mut ske = Decimal::ZERO; // sum ktg employee
    let mut skr = Decimal::ZERO; // sum ktg employer
    let mut sfr = Decimal::ZERO; // sum fak employer
    let mut sc = Decimal::ZERO;  // sum child allowance
    let mut sp = Decimal::ZERO;  // sum payout
    let mut owed = Decimal::ZERO; // sum owed by employees

    for l in lines {
        sg += l.gross_salary;
        sae += l.ahv_employee; sar += l.ahv_employer;
        sle += l.alv_employee; slr += l.alv_employer;
        sbe += l.bvg_employee; sbr += l.bvg_employer;
        sne += l.nbu_employee; sub += l.bu_employer;
        ske += l.ktg_employee; skr += l.ktg_employer;
        sfr += l.fak_employer; sc += l.child_allowance;
        if signed {
            sp += l.payout_amount;
        } else {
            sp += l.payout_amount.max(Decimal::ZERO);
            owed -= l.payout_amount.min(Decimal::ZERO);
        }
    }

    let mut sq = Decimal::ZERO; // sum quellensteuer
    for l in lines {
        sq += l.quellensteuer;
    }

    let mut j = Vec::new();
    let z = Decimal::ZERO;

    // Debit side
    j.push(jl("acct-5000", sg, z, "Bruttolöhne"));
    let sv_ag = sar + slr; // AHV + ALV employer combined
    if !sv_ag.is_zero() { j.push(jl("acct-5700", sv_ag, z, "AHV/IV/EO/ALV AG")); }
    if !sfr.is_zero() { j.push(jl("acct-5710", sfr, z, "FAK AG")); }
    if !sbr.is_zero() { j.push(jl("acct-5720", sbr, z, "BVG AG")); }
    if !sub.is_zero() { j.push(jl("acct-5730", sub, z, "UVG/BU AG")); }
    if !skr.is_zero() { j.push(jl("acct-5740", skr, z, "KTG AG")); }

    // Credit side
    let kk_ahv = sae + sar + sle + slr;
    if !kk_ahv.is_zero() { j.push(jl("acct-2271", z, kk_ahv, "KK AHV/ALV")); }

    let kk_pk = sbe + sbr;
    if !kk_pk.is_zero() { j.push(jl("acct-2270", z, kk_pk, "KK PK/BVG")); }

    let kk_uvg = sne + sub;
    if !kk_uvg.is_zero() { j.push(jl("acct-2273", z, kk_uvg, "KK UVG")); }

    let kk_ktg = ske + skr;
    if !kk_ktg.is_zero() { j.push(jl("acct-2274", z, kk_ktg, "KK KTG")); }

    let kk_fak = sfr - sc;
    if kk_fak > z {
        j.push(jl("acct-2272", z, kk_fak, "KK FAK"));
    } else if kk_fak < z {
        j.push(jl("acct-2272", kk_fak.abs(), z, "KK FAK (Überschuss Kinderzulagen)"));
    }

    if !sq.is_zero() { j.push(jl(WITHHOLDING_TAX, z, sq, "Quellensteuer")); }

    if !sp.is_zero() { j.push(jl(pay_from, z, sp, PAYOUT_LINE)); }

    if !owed.is_zero() { j.push(jl(OWED, owed, z, "Forderung an Mitarbeitende")); }
    if !signed {
        let set_off: Decimal = lines.iter()
            .filter_map(|l| PayrollLineDetails::read(l.details.as_deref()))
            .map(|d| d.set_off)
            .sum();
        if !set_off.is_zero() { j.push(jl(OWED, z, set_off, "Verrechnung Forderung an Mitarbeitende")); }
    }

    j
}

/// A negative amount goes to the other side: contributions can be paid back when
/// the allowance after the reference age is worked out for the year.
pub(super) fn jl(account: &str, debit: Decimal, credit: Decimal, desc: &str) -> JournalLineInput {
    let balance = debit - credit;
    JournalLineInput {
        account_id: account.to_string(),
        debit_amount: balance.max(Decimal::ZERO),
        credit_amount: (-balance).max(Decimal::ZERO),
        description: Some(desc.to_string()),
        vat_rate_id: None,
    }
}
