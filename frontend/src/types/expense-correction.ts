export interface CorrectExpense {
  amount?: string;
  amount_includes_vat?: boolean;
  vat_rate_id?: string | null;
  category_id?: string | null;
  contact_id?: string | null;
  project_id?: string | null;
  currency_id?: string;
  description?: string;
  expense_date?: string;
  vat_return_filed?: boolean;
  bank_paid_new_total?: boolean;
  actual_base_amount?: string;
}

export interface CorrectionValues {
  description: string;
  expense_date: string;
  currency_id: string;
  category_id: string | null;
  contact_id: string | null;
  project_id: string | null;
  vat_rate_id: string | null;
  amount: string;
  vat_amount: string;
  total: string;
}

export interface CorrectionPreviewData {
  old: CorrectionValues;
  new: CorrectionValues;
  difference: string;
  entries: {
    kind: 'reversal' | 'booking' | 'payment';
    date: string;
    lines: { account_number: number; account_name: string; debit: string; credit: string }[];
  }[];
  open_difference: string;
  bank_matched: boolean;
  needs_vat_answer: boolean;
  needs_bank_answer: boolean;
  filed_corrections: { period_from: string; period_to: string; taxable_amount: string; vat_amount: string }[];
  warnings: string[];
}

export interface CorrectionHistoryData {
  open_difference: string;
  entries: {
    kind: 'corrected' | 'checked' | 'settled';
    at: string;
    user_name: string | null;
    old_total: string | null;
    new_total: string | null;
  }[];
}
