//! The accounts Konto books to by itself. Bookings name a role; which account
//! has it is stored in `default_accounts` and can be changed in the settings.
use konto_common::enums::AccountType;
use konto_common::error::AppError;
use konto_db::entities::account;
use konto_db::repository::account_repo::AccountRepo;
use konto_db::repository::default_account_repo::DefaultAccountRepo;
use sea_orm::{ConnectionTrait, DbErr};

use super::chart_service::ChartKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountRole {
    Receivables,
    Payables,
    Bank,
    VatOwed,
    InputVat,
    /// What the net tax rate method leaves to the company
    VatDifference,
    Revenue,
    Expense,
    FxGain,
    FxLoss,
    ReminderFees,
    RetainedEarnings,
    AnnualResult,
    OpeningBalance,
    Wages,
    CostAhv,
    CostFak,
    CostBvg,
    CostUvg,
    CostKtg,
    OwedAhv,
    OwedFak,
    OwedBvg,
    OwedUvg,
    OwedKtg,
    OwedWithholdingTax,
}

use AccountRole::*;

impl AccountRole {
    pub const ALL: [Self; 26] = [
        Receivables, Payables, Bank, VatOwed, InputVat, VatDifference, Revenue, Expense, FxGain,
        FxLoss, ReminderFees, RetainedEarnings, AnnualResult, OpeningBalance, Wages, CostAhv,
        CostFak, CostBvg, CostUvg, CostKtg, OwedAhv, OwedFak, OwedBvg, OwedUvg, OwedKtg,
        OwedWithholdingTax,
    ];

    /// Key in `default_accounts`.
    pub fn key(self) -> &'static str {
        self.definition().0
    }

    /// Numbers in the Swiss chart, the first existing one counts. They are used
    /// when no account is chosen, as before accounts had roles. Those that had to
    /// be chosen already then have none.
    fn usual_numbers(self) -> &'static [i32] {
        self.definition().1
    }

    fn account_type(self) -> AccountType {
        self.definition().2
    }

    fn definition(self) -> (&'static str, &'static [i32], AccountType) {
        use AccountType as T;
        match self {
            Receivables => ("ar_account", &[1100], T::Asset),
            Payables => ("ap_account", &[2000], T::Liability),
            Bank => ("bank_default", &[1020], T::Asset),
            VatOwed => ("vat_payable", &[2200], T::Liability),
            InputVat => ("vat_receivable", &[1170], T::Asset),
            VatDifference => ("vat_difference", &[3809], T::Revenue),
            Revenue => ("revenue_default", &[], T::Revenue),
            Expense => ("expense_default", &[4400], T::Expense),
            FxGain => ("fx_gain_account", &[], T::Revenue),
            FxLoss => ("fx_loss_account", &[], T::Expense),
            ReminderFees => ("reminder_fees", &[8590, 8000], T::Revenue),
            RetainedEarnings => ("retained_earnings", &[2970], T::Equity),
            AnnualResult => ("annual_result", &[2979], T::Equity),
            OpeningBalance => ("opening_balance", &[9100], T::System),
            Wages => ("wage_expense", &[5000], T::Expense),
            CostAhv => ("payroll_cost_ahv", &[5700], T::Expense),
            CostFak => ("payroll_cost_fak", &[5710], T::Expense),
            CostBvg => ("payroll_cost_bvg", &[5720], T::Expense),
            CostUvg => ("payroll_cost_uvg", &[5730], T::Expense),
            CostKtg => ("payroll_cost_ktg", &[5740], T::Expense),
            OwedBvg => ("payroll_owed_bvg", &[2270], T::Liability),
            OwedAhv => ("payroll_owed_ahv", &[2271], T::Liability),
            OwedFak => ("payroll_owed_fak", &[2272], T::Liability),
            OwedUvg => ("payroll_owed_uvg", &[2273], T::Liability),
            OwedKtg => ("payroll_owed_ktg", &[2274], T::Liability),
            OwedWithholdingTax => ("payroll_owed_tax", &[2279], T::Liability),
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.key() == key)
    }

    /// Whether an account of this type can take the role. Gains and losses may
    /// sit on either side of the income statement.
    pub(super) fn accepts(self, account_type: &str) -> bool {
        let result = |t: &str| matches!(t, "revenue" | "expense");
        let wanted = format!("{:?}", self.account_type()).to_lowercase();
        account_type == wanted || (result(&wanted) && result(account_type))
    }

    /// The account with this role, if there is one.
    pub async fn find(self, db: &impl ConnectionTrait) -> Result<Option<account::Model>, AppError> {
        let setting = DefaultAccountRepo::find_by_key(db, self.key()).await.map_err(db_err)?;
        if let Some(id) = setting.and_then(|s| s.account_id) {
            return AccountRepo::find_by_id(db, &id).await.map_err(db_err);
        }
        // In other charts these numbers mean something else.
        if ChartKind::of(db).await? != ChartKind::Swiss {
            return Ok(None);
        }
        for number in self.usual_numbers() {
            if let Some(found) = AccountRepo::find_by_number(db, *number).await.map_err(db_err)? {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    /// The account with this role; without one nothing can be booked.
    pub async fn account(self, db: &impl ConnectionTrait) -> Result<account::Model, AppError> {
        self.find(db).await?.ok_or_else(|| {
            AppError::Validation(format!(
                "No account is chosen for '{}' (Settings, Default accounts)",
                self.key()
            ))
        })
    }
}

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}
