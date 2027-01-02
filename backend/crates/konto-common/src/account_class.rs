use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::enums::AccountType;

/// What an account is used for in reports. Finer than the account type, and
/// stored with the account, so that reports do not depend on its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AccountClass {
    /// Cash, bank and transfer accounts
    Cash,
    /// Receivables, stock, accruals
    CurrentAsset,
    FixedAsset,
    /// Payables, VAT, social insurance, accruals
    CurrentLiability,
    /// Loans and other financing
    Loan,
    Equity,
    Revenue,
    /// Goods, material and services bought for resale
    Material,
    Expense,
    /// Opening and closing accounts
    System,
    /// Not part of any report by class
    Other,
}

/// Where a movement against cash belongs in the cash flow statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CashFlow {
    Operating,
    Investing,
    Financing,
    Exclude,
}

impl AccountClass {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cash => "cash",
            Self::CurrentAsset => "current_asset",
            Self::FixedAsset => "fixed_asset",
            Self::CurrentLiability => "current_liability",
            Self::Loan => "loan",
            Self::Equity => "equity",
            Self::Revenue => "revenue",
            Self::Material => "material",
            Self::Expense => "expense",
            Self::System => "system",
            Self::Other => "other",
        }
    }

    pub fn parse(text: &str) -> Self {
        match text {
            "cash" => Self::Cash,
            "current_asset" => Self::CurrentAsset,
            "fixed_asset" => Self::FixedAsset,
            "current_liability" => Self::CurrentLiability,
            "loan" => Self::Loan,
            "equity" => Self::Equity,
            "revenue" => Self::Revenue,
            "material" => Self::Material,
            "expense" => Self::Expense,
            "system" => Self::System,
            _ => Self::Other,
        }
    }

    /// The class of a number in the Swiss chart of accounts for SMEs.
    pub fn from_swiss_number(number: i32) -> Self {
        match number {
            1000..=1099 => Self::Cash,
            1100..=1399 | 1800..=1999 => Self::CurrentAsset,
            1400..=1799 => Self::FixedAsset,
            2000..=2099 | 2200..=2399 => Self::CurrentLiability,
            2100..=2199 | 2400..=2799 => Self::Loan,
            2800..=2999 => Self::Equity,
            3000..=3999 => Self::Revenue,
            4000..=4999 => Self::Material,
            5000..=8999 => Self::Expense,
            9000..=9999 => Self::System,
            _ => Self::Other,
        }
    }

    /// The usual class of an account of this type.
    pub fn from_type(account_type: AccountType) -> Self {
        match account_type {
            AccountType::Asset => Self::CurrentAsset,
            AccountType::Liability => Self::CurrentLiability,
            AccountType::Equity => Self::Equity,
            AccountType::Revenue => Self::Revenue,
            AccountType::Expense => Self::Expense,
            AccountType::System => Self::System,
        }
    }

    pub const COSTS: [Self; 2] = [Self::Material, Self::Expense];

    pub fn cash_flow(self) -> CashFlow {
        match self {
            Self::Cash | Self::System => CashFlow::Exclude,
            Self::FixedAsset => CashFlow::Investing,
            Self::Loan | Self::Equity => CashFlow::Financing,
            _ => CashFlow::Operating,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swiss_numbers_and_texts() {
        for (number, class) in [
            (999, "other"), (1000, "cash"), (1099, "cash"), (1100, "current_asset"),
            (1399, "current_asset"), (1400, "fixed_asset"), (1799, "fixed_asset"),
            (1800, "current_asset"), (2000, "current_liability"), (2100, "loan"),
            (2200, "current_liability"), (2399, "current_liability"), (2400, "loan"),
            (2799, "loan"), (2800, "equity"), (3999, "revenue"), (4999, "material"),
            (5000, "expense"), (8999, "expense"), (9000, "system"), (10000, "other"),
        ] {
            let c = AccountClass::from_swiss_number(number);
            assert_eq!(c.as_str(), class, "{number}");
            assert_eq!(AccountClass::parse(class), c);
        }
    }
}
