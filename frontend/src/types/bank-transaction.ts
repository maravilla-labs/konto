export type BankMatchKind = 'invoice' | 'expense' | 'payout' | 'account' | 'entry' | 'difference';

export interface BankMatch {
  kind: BankMatchKind;
  target_id: string | null;
  amount: string;
  journal_entry_id: string | null;
}

export type BankTransactionStatus = 'unmatched' | 'matched' | 'ignored';

export interface BankTransaction {
  id: string;
  bank_account_id: string;
  transaction_date: string;
  value_date: string;
  amount: string;
  currency: string;
  description: string;
  counterparty_name: string | null;
  counterparty_iban: string | null;
  reference: string | null;
  bank_reference: string | null;
  end_to_end_id: string | null;
  status: BankTransactionStatus;
  matched_invoice_id: string | null;
  matched_expense_id: string | null;
  matched_journal_entry_id: string | null;
  import_batch_id: string | null;
  matches: BankMatch[];
}

export type MatchTarget = 'invoice' | 'expense' | 'payout' | 'payroll_run' | 'account' | 'entry';

export interface ManualMatchData {
  target_type: MatchTarget;
  target_id: string;
  difference_account_id?: string;
  /** The part of an invoice in another currency that this pays, in its currency. */
  settles?: string;
}

export interface BankSuggestion {
  target_type: MatchTarget;
  target_id: string;
  label: string;
  open_amount: string | null;
  currency: string | null;
  date: string | null;
  reasons: string[];
  certain: boolean;
}

export interface TransactionSuggestions {
  transaction: BankTransaction;
  suggestions: BankSuggestion[];
}

export interface OpenSuggestions {
  data: TransactionSuggestions[];
  total: number;
}

export interface BankStatus {
  bank_account_id: string;
  currency: string;
  unmatched_count: number;
  as_of: string | null;
  bank_balance: string | null;
  ledger_balance: string | null;
  difference: string | null;
}

export interface AutoMatchResult {
  matched_count: number;
  unmatched_count: number;
}

export interface ImportedStatement {
  bank_account_id: string;
  opening_balance: string | null;
  closing_balance: string | null;
}

export interface ImportResult {
  imported_count: number;
  skipped_count: number;
  batch_id: string;
  statements: ImportedStatement[];
}

export interface BankTransactionListParams {
  page?: number;
  per_page?: number;
  bank_account_id?: string;
  status?: string;
  format?: string;
}
