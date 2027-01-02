use konto_db::entities::bank_transaction;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// What a bank transaction is matched with.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BankMatchResponse {
    /// invoice, expense, payout (a salary), account, entry (was in the journal
    /// already) or difference
    pub kind: String,
    pub target_id: Option<String>,
    /// Part of the transaction, with its sign.
    #[schema(value_type = String)]
    pub amount: Decimal,
    pub journal_entry_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BankTransactionResponse {
    pub id: String,
    pub bank_account_id: String,
    pub transaction_date: String,
    pub value_date: String,
    #[schema(value_type = String)]
    pub amount: Decimal,
    pub currency: String,
    pub description: String,
    pub counterparty_name: Option<String>,
    pub counterparty_iban: Option<String>,
    pub reference: Option<String>,
    pub bank_reference: Option<String>,
    pub end_to_end_id: Option<String>,
    pub status: String,
    pub matched_invoice_id: Option<String>,
    pub matched_expense_id: Option<String>,
    pub matched_journal_entry_id: Option<String>,
    pub import_batch_id: Option<String>,
    pub matches: Vec<BankMatchResponse>,
}

impl BankTransactionResponse {
    pub fn new(m: bank_transaction::Model, currency: String, matches: Vec<BankMatchResponse>) -> Self {
        Self {
            id: m.id,
            bank_account_id: m.bank_account_id,
            transaction_date: m.transaction_date.to_string(),
            value_date: m.value_date.to_string(),
            amount: m.amount,
            currency,
            description: m.description,
            counterparty_name: m.counterparty_name,
            counterparty_iban: m.counterparty_iban,
            reference: m.reference,
            bank_reference: m.bank_reference,
            end_to_end_id: m.end_to_end_id,
            status: m.status,
            matched_invoice_id: m.matched_invoice_id,
            matched_expense_id: m.matched_expense_id,
            matched_journal_entry_id: m.matched_journal_entry_id,
            import_batch_id: m.import_batch_id,
            matches,
        }
    }
}

/// A row of the CSV export.
#[derive(Debug, Serialize)]
pub struct BankTransactionRow {
    pub transaction_date: String,
    pub value_date: String,
    pub amount: Decimal,
    pub currency: String,
    pub description: String,
    pub counterparty_name: Option<String>,
    pub counterparty_iban: Option<String>,
    pub reference: Option<String>,
    pub bank_reference: Option<String>,
    pub status: String,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct BankTransactionListParams {
    pub page: Option<u64>,
    pub per_page: Option<u64>,
    pub bank_account_id: Option<String>,
    pub status: Option<String>,
    pub format: Option<String>,
}

impl BankTransactionListParams {
    pub fn page(&self) -> u64 {
        self.page.unwrap_or(1)
    }
    pub fn per_page(&self) -> u64 {
        self.per_page.unwrap_or(25)
    }
}

/// One of several things a transaction pays.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct MatchPart {
    /// invoice, expense, payout, payroll_run, account or entry
    pub target_type: String,
    pub target_id: String,
    /// Positive. Without it: what is open, or for an account the rest.
    #[schema(value_type = Option<String>)]
    pub amount: Option<Decimal>,
    /// Invoice in another currency than the bank account: the part of it, in the
    /// invoice's currency, that this payment settles. Without it: all of it.
    #[schema(value_type = Option<String>)]
    pub settles: Option<Decimal>,
}

/// Either `target_type` and `target_id`, or `parts` for several.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct ManualMatchRequest {
    /// invoice, expense, payout, payroll_run, account or entry
    pub target_type: Option<String>,
    pub target_id: Option<String>,
    /// Several things paid by one transaction.
    #[serde(default)]
    pub parts: Vec<MatchPart>,
    /// With `target_type`: as `settles` of a part.
    #[schema(value_type = Option<String>)]
    pub settles: Option<Decimal>,
    /// Account for what is left over or missing, such as bank fees. The invoice
    /// or expense then counts as paid in full.
    pub difference_account_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ReconcileItem {
    pub transaction_id: String,
    /// invoice, expense, payout, payroll_run, account, entry or ignore
    pub target_type: Option<String>,
    pub target_id: Option<String>,
    /// Several things paid by one transaction.
    #[serde(default)]
    pub parts: Vec<MatchPart>,
    pub difference_account_id: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ReconcileRequest {
    pub items: Vec<ReconcileItem>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReconcileResult {
    pub transaction_id: String,
    pub done: bool,
    /// Why it was not done. Nothing was booked for this transaction then.
    pub reason: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReconcileResponse {
    pub done_count: u64,
    pub failed_count: u64,
    pub results: Vec<ReconcileResult>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UndoResponse {
    pub transaction: BankTransactionResponse,
    pub reversed_journal_entry_ids: Vec<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateJournalFromTxRequest {
    pub debit_account_id: String,
    pub credit_account_id: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SuggestionResponse {
    /// invoice, expense, payout, payroll_run, account or entry
    pub target_type: String,
    pub target_id: String,
    pub label: String,
    #[schema(value_type = Option<String>)]
    pub open_amount: Option<Decimal>,
    pub currency: Option<String>,
    pub date: Option<String>,
    /// reference, number, amount, name, iban, already_booked, used_before
    pub reasons: Vec<String>,
    /// Sure enough to be matched automatically.
    pub certain: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TransactionSuggestions {
    pub transaction: BankTransactionResponse,
    pub suggestions: Vec<SuggestionResponse>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SuggestionParams {
    pub bank_account_id: String,
    pub page: Option<usize>,
}

/// 50 on a page, the oldest first.
#[derive(Debug, Serialize, ToSchema)]
pub struct OpenSuggestionsResponse {
    pub data: Vec<TransactionSuggestions>,
    pub total: u64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AutoMatchResponse {
    pub matched_count: u64,
    pub unmatched_count: u64,
    /// What was matched, and with what.
    pub matched: Vec<TransactionSuggestions>,
    /// The first 50 transactions left, with what they could be.
    pub open: Vec<TransactionSuggestions>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ImportedStatementResponse {
    pub bank_account_id: String,
    pub bank_account_name: String,
    pub from_date: Option<String>,
    pub to_date: Option<String>,
    /// Without balances in the file nobody can check that it is complete.
    #[schema(value_type = Option<String>)]
    pub opening_balance: Option<Decimal>,
    #[schema(value_type = Option<String>)]
    pub closing_balance: Option<Decimal>,
    pub imported_count: u64,
    pub skipped_count: u64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ImportResponse {
    pub imported_count: u64,
    /// Transactions left out because an earlier import already added them.
    pub skipped_count: u64,
    pub batch_id: String,
    pub statements: Vec<ImportedStatementResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BankStatusResponse {
    pub bank_account_id: String,
    pub bank_account_name: String,
    pub iban: String,
    pub currency: String,
    /// Without a ledger account nothing can be booked.
    pub ledger_account_id: Option<String>,
    pub unmatched_count: u64,
    #[schema(value_type = String)]
    pub unmatched_sum: Decimal,
    pub ignored_count: u64,
    /// The day the balances are from.
    pub as_of: Option<String>,
    #[schema(value_type = Option<String>)]
    pub bank_balance: Option<Decimal>,
    #[schema(value_type = Option<String>)]
    pub ledger_balance: Option<Decimal>,
    /// Bank minus ledger; nothing if it cannot be compared.
    #[schema(value_type = Option<String>)]
    pub difference: Option<Decimal>,
}
