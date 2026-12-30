use sea_orm::*;

use crate::entities::bank_match::{self, Entity as BankMatchEntity};

pub struct BankMatchRepo;

impl BankMatchRepo {
    /// What these transactions are matched with now, without what was undone.
    pub async fn find_by_transactions(
        db: &impl ConnectionTrait,
        transaction_ids: Vec<String>,
    ) -> Result<Vec<bank_match::Model>, DbErr> {
        BankMatchEntity::find()
            .filter(bank_match::Column::BankTransactionId.is_in(transaction_ids))
            .filter(bank_match::Column::UndoneAt.is_null())
            .order_by_asc(bank_match::Column::CreatedAt)
            .all(db)
            .await
    }

    pub async fn find_by_entry(
        db: &impl ConnectionTrait,
        journal_entry_id: &str,
    ) -> Result<Option<bank_match::Model>, DbErr> {
        BankMatchEntity::find()
            .filter(bank_match::Column::JournalEntryId.eq(journal_entry_id))
            .filter(bank_match::Column::UndoneAt.is_null())
            .one(db)
            .await
    }

    pub async fn find_by_target(
        db: &impl ConnectionTrait,
        kind: &str,
        target_id: &str,
    ) -> Result<Vec<bank_match::Model>, DbErr> {
        BankMatchEntity::find()
            .filter(bank_match::Column::Kind.eq(kind))
            .filter(bank_match::Column::TargetId.eq(target_id))
            .filter(bank_match::Column::UndoneAt.is_null())
            .all(db)
            .await
    }

    pub async fn find_by_kind(
        db: &impl ConnectionTrait,
        kind: &str,
    ) -> Result<Vec<bank_match::Model>, DbErr> {
        BankMatchEntity::find()
            .filter(bank_match::Column::Kind.eq(kind))
            .filter(bank_match::Column::UndoneAt.is_null())
            .all(db)
            .await
    }
}
