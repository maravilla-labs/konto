use chrono::Utc;
use konto_common::account_class::AccountClass;
use konto_common::enums::AccountType;
use konto_common::error::AppError;
use konto_db::entities::account;
use konto_db::repository::account_repo::AccountRepo;
use sea_orm::{DatabaseConnection, Set};
use std::collections::HashMap;
use uuid::Uuid;

use super::accounts_csv::{parse_accounts_csv, type_name};
use crate::services::chart_service::ChartKind;

use super::outcome::ImportOutcome;

/// The chart of accounts during an import: number -> id.
pub struct Chart {
    ids: HashMap<i32, String>,
    kind: ChartKind,
}

impl Chart {
    pub async fn load(db: &DatabaseConnection) -> Result<Self, AppError> {
        let accounts =
            AccountRepo::find_all(db).await.map_err(|e| AppError::Database(e.to_string()))?;
        Ok(Self { ids: accounts.into_iter().map(|a| (a.number, a.id)).collect(), kind: ChartKind::of(db).await? })
    }

    pub fn id(&self, number: i32) -> Option<&String> {
        self.ids.get(&number)
    }

    pub async fn create(
        &mut self,
        db: &DatabaseConnection,
        number: i32,
        name: &str,
        account_type: &str,
        description: Option<String>,
    ) -> Result<String, AppError> {
        let now = Utc::now().naive_utc();
        let id = Uuid::new_v4().to_string();
        let model = account::ActiveModel {
            id: Set(id.clone()),
            number: Set(number),
            name: Set(name.to_string()),
            account_type: Set(account_type.to_string()),
            account_class: Set(self.class(number, account_type).as_str().to_string()),
            description: Set(description),
            parent_id: Set(self.parent_of(number)),
            currency_id: Set(None),
            is_active: Set(true),
            created_at: Set(now),
            updated_at: Set(now),
        };
        AccountRepo::create(db, model).await.map_err(|e| AppError::Database(e.to_string()))?;
        self.ids.insert(number, id.clone());
        Ok(id)
    }

    /// The account with this number, added to the chart when it is missing.
    pub async fn ensure(
        &mut self,
        db: &DatabaseConnection,
        number: i32,
        name: &str,
        out: &mut ImportOutcome,
    ) -> Result<String, AppError> {
        if let Some(id) = self.id(number) {
            return Ok(id.clone());
        }
        let name = if name.is_empty() { format!("Account {number}") } else { name.to_string() };
        let id = self.create(db, number, &name, &type_name(self.kind, number), None).await?;
        out.note(format!("Account {number} '{name}' was missing and has been added"));
        Ok(id)
    }

    /// The number decides, unless a German list gives another type.
    fn class(&self, number: i32, account_type: &str) -> AccountClass {
        let (usual, class) = self.kind.classify(number);
        let given = AccountType::parse(account_type).unwrap_or(usual);
        if self.kind.is_german() && given != usual { AccountClass::from_type(given) } else { class }
    }

    /// Swiss KMU hierarchy: 1020 belongs to 102, else 10, else 1.
    fn parent_of(&self, number: i32) -> Option<String> {
        if self.kind.is_german() {
            return None;
        }
        let groups = std::iter::successors(Some(number / 10), |n| Some(n / 10));
        groups.take_while(|n| *n > 0).find_map(|n| self.ids.get(&n).cloned())
    }
}

pub async fn execute_accounts_import(
    db: &DatabaseConnection,
    data: &[u8],
) -> Result<ImportOutcome, AppError> {
    let mut rows = parse_accounts_csv(data, ChartKind::of(db).await?)?;
    let mut out = ImportOutcome::new(rows.len());
    let mut chart = Chart::load(db).await?;

    // Parents have shorter numbers and must exist before their children.
    rows.sort_by_key(|r| r.number);
    for row in rows {
        let Some(number) = row.number else {
            out.error(format!("'{}': no account number", row.name));
            continue;
        };
        if chart.kind.is_german() && AccountType::parse(&row.account_type).is_none() {
            out.error(format!(
                "Account {number}: unknown type '{}'. Use asset, liability, equity, revenue, expense or system.",
                row.account_type
            ));
            continue;
        }
        if chart.id(number).is_some() {
            out.skip("already in the chart of accounts", number.to_string());
            continue;
        }
        match chart.create(db, number, &row.name, &row.account_type, row.description).await {
            Ok(_) => out.imported += 1,
            Err(e) => out.error(format!("Account {number}: {e}")),
        }
    }
    Ok(out)
}
