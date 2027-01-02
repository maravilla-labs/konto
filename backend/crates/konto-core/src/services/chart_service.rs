//! Which chart of accounts the books use. It is chosen once, at setup.
use chrono::Utc;
use konto_common::account_class::AccountClass;
use konto_common::enums::AccountType;
use konto_common::error::AppError;
use konto_db::entities::{
    account, company_setting, credit_note, default_account, expense, expense_category, fixed_asset,
    invoice, recurring_invoice, vat_rate,
};
use sea_orm::sea_query::Expr;
use sea_orm::*;
use uuid::Uuid;

use super::chart_german::{ACCOUNTS, CATEGORIES};
use super::chart_german_vat;
use super::currency_service::ensure_not_booked;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartKind {
    /// Swiss chart for small and medium-sized companies
    Swiss,
    /// German numbers ordered by process
    GermanByProcess,
    /// German numbers ordered as in the annual accounts
    GermanByAccounts,
}

impl ChartKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Swiss => "ch-kmu",
            Self::GermanByProcess => "de-03",
            Self::GermanByAccounts => "de-04",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Self::Swiss, Self::GermanByProcess, Self::GermanByAccounts]
            .into_iter()
            .find(|k| k.as_str() == text)
    }

    pub fn is_german(self) -> bool {
        self != Self::Swiss
    }

    pub async fn of(db: &impl ConnectionTrait) -> Result<Self, AppError> {
        let settings = company_setting::Entity::find().one(db).await.map_err(db_err)?;
        Ok(settings.and_then(|s| Self::parse(&s.chart)).unwrap_or(Self::Swiss))
    }

    /// The number as people write it. German numbers have at least four digits.
    pub fn show(self, number: i32) -> String {
        if self.is_german() { format!("{number:04}") } else { number.to_string() }
    }

    /// Type and class of an account that comes without them.
    pub fn classify(self, number: i32) -> (AccountType, AccountClass) {
        let class = match self {
            Self::Swiss => {
                return (AccountType::from_account_number(number), AccountClass::from_swiss_number(number));
            }
            Self::GermanByProcess => by_process(number),
            Self::GermanByAccounts => by_accounts(number),
        };
        (type_of(class), class)
    }
}

fn type_of(class: AccountClass) -> AccountType {
    use AccountClass as C;
    match class {
        C::Cash | C::CurrentAsset | C::FixedAsset => AccountType::Asset,
        C::CurrentLiability | C::Loan => AccountType::Liability,
        C::Equity => AccountType::Equity,
        C::Revenue => AccountType::Revenue,
        C::Material | C::Expense | C::Other => AccountType::Expense,
        C::System => AccountType::System,
    }
}

fn by_process(number: i32) -> AccountClass {
    use AccountClass::*;
    match number {
        1..=599 => FixedAsset,
        600..=799 => Loan,
        800..=949 => Equity,
        950..=979 | 990..=999 => CurrentLiability,
        980..=989 => CurrentAsset,
        1000..=1299 | 1360..=1369 => Cash,
        1300..=1599 => CurrentAsset,
        1600..=1799 => CurrentLiability,
        1800..=1999 => Equity,
        2500..=2799 | 8000..=8999 => Revenue,
        3000..=3969 => Material,
        3970..=3999 | 7000..=7999 => CurrentAsset,
        2000..=6999 => Expense,
        _ => System,
    }
}

fn by_accounts(number: i32) -> AccountClass {
    use AccountClass::*;
    match number {
        1..=999 => FixedAsset,
        1460..=1469 | 1600..=1899 => Cash,
        1000..=1999 => CurrentAsset,
        2000..=2999 => Equity,
        3150..=3249 | 3510..=3549 => Loan,
        3000..=3999 => CurrentLiability,
        4000..=4999 | 7000..=7199 => Revenue,
        5000..=5999 => Material,
        6000..=7999 => Expense,
        _ => System,
    }
}

pub struct ChartService;

impl ChartService {
    /// Whether installing changes anything; an error if it is not possible.
    pub async fn can_install(db: &DatabaseConnection, kind: ChartKind) -> Result<bool, AppError> {
        if ChartKind::of(db).await? == kind {
            return Ok(false);
        }
        ensure_not_booked(db, "The chart of accounts").await?;
        if !kind.is_german() {
            return Err(AppError::Validation(
                "The Swiss chart of accounts is only available in new books".into(),
            ));
        }
        if has_records(db).await? {
            return Err(AppError::Validation(
                "The chart of accounts cannot be changed any more, because there are documents".into(),
            ));
        }
        Ok(true)
    }

    /// Replaces the chart a new database starts with. Expects the settings to
    /// exist. Accounts, roles and expense categories change together.
    pub async fn install(db: &DatabaseConnection, kind: ChartKind) -> Result<(), AppError> {
        if !Self::can_install(db, kind).await? {
            return Ok(());
        }
        let txn = db.begin().await.map_err(db_err)?;
        replace(&txn, kind).await.map_err(db_err)?;
        txn.commit().await.map_err(db_err)
    }
}

/// Documents refer to accounts, also before they are booked.
async fn has_records(db: &DatabaseConnection) -> Result<bool, AppError> {
    let counts = [
        invoice::Entity::find().count(db).await,
        expense::Entity::find().count(db).await,
        credit_note::Entity::find().count(db).await,
        recurring_invoice::Entity::find().count(db).await,
        fixed_asset::Entity::find().count(db).await,
    ];
    for count in counts {
        if count.map_err(db_err)? > 0 {
            return Ok(true);
        }
    }
    Ok(false)
}

async fn replace(db: &DatabaseTransaction, kind: ChartKind) -> Result<(), DbErr> {
    let none = || Expr::value(Option::<String>::None);
    let number = |by_process: i32, by_accounts: i32| {
        if kind == ChartKind::GermanByProcess { by_process } else { by_accounts }
    };
    use account::Column as A;
    account::Entity::update_many().col_expr(A::ParentId, none()).exec(db).await?;
    use default_account::Column as D;
    default_account::Entity::update_many().col_expr(D::AccountId, none()).exec(db).await?;
    use expense_category::Column as E;
    expense_category::Entity::update_many().col_expr(E::AccountId, none()).exec(db).await?;
    // Bank accounts are linked to an account of the old chart.
    db.execute_unprepared("UPDATE bank_accounts SET account_id = NULL").await?;
    account::Entity::delete_many().exec(db).await?;

    let now = Utc::now().naive_utc();
    let mut ids = std::collections::HashMap::new();
    for (by_process, by_accounts, name, class, role) in ACCOUNTS {
        let id = Uuid::new_v4().to_string();
        ids.insert(number(by_process, by_accounts), id.clone());
        let account_type = format!("{:?}", type_of(class)).to_lowercase();
        account::ActiveModel {
            id: Set(id.clone()),
            number: Set(number(by_process, by_accounts)),
            name: Set(name.to_string()),
            account_type: Set(account_type),
            account_class: Set(class.as_str().to_string()),
            description: Set(None),
            parent_id: Set(None),
            currency_id: Set(None),
            is_active: Set(true),
            created_at: Set(now),
            updated_at: Set(now),
        }
        .insert(db)
        .await?;
        if let Some(role) = role {
            default_account::Entity::update_many()
                .col_expr(D::AccountId, Expr::value(id.clone()))
                .filter(D::SettingKey.eq(role.key()))
                .exec(db)
                .await?;
        }
        for (category, p, a) in CATEGORIES {
            if (p, a) == (by_process, by_accounts) {
                expense_category::Entity::update_many()
                    .col_expr(E::AccountId, Expr::value(id.clone()))
                    .filter(E::Name.eq(category))
                    .exec(db)
                    .await?;
            }
        }
    }
    // Swiss tax rates mean nothing in Germany.
    vat_rate::Entity::update_many()
        .col_expr(vat_rate::Column::IsActive, Expr::value(false))
        .exec(db)
        .await?;
    chart_german_vat::install(db, kind == ChartKind::GermanByProcess, &ids).await?;
    use company_setting::Column as S;
    company_setting::Entity::update_many()
        .col_expr(S::Chart, Expr::value(kind.as_str()))
        .col_expr(S::NumberFormat, Expr::value("de"))
        .col_expr(S::TaxIdLabel, Expr::value("USt-IdNr."))
        .exec(db)
        .await?;
    Ok(())
}

fn db_err(e: DbErr) -> AppError {
    AppError::Database(e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_alone_give_the_same_class_as_the_chart() {
        for (by_process, by_accounts, name, class, _) in ACCOUNTS {
            if by_accounts == 9999 {
                continue; // The result of the year is Konto's own account.
            }
            assert_eq!(ChartKind::GermanByProcess.classify(by_process).1, class, "{by_process} {name}");
            assert_eq!(ChartKind::GermanByAccounts.classify(by_accounts).1, class, "{by_accounts} {name}");
        }
        assert_eq!(ChartKind::GermanByProcess.show(860), "0860");
        assert_eq!(ChartKind::Swiss.show(100), "100");
    }
}
