import type { ExpenseType } from './expense';

/** An approved, unpaid expense as it would go into a payment file. */
export interface OpenPayment {
  expense_id: string;
  expense_number: string | null;
  expense_type: ExpenseType;
  description: string;
  due_date: string | null;
  payee_name: string | null;
  iban: string | null;
  /** IBAN at approval; null if there was none or it was not recorded. */
  approved_iban: string | null;
  /** `iban` is not the approved one, so the export needs a confirmation. */
  iban_changed: boolean;
  payee_iban: string | null;
  payment_reference: string | null;
  currency: string;
  amount: string;
  /** Code of what is missing or wrong, see i18n `expense_payments.problem_*`. */
  problem: string | null;
  last_exported_at: string | null;
}

export interface PaymentDetails {
  payee_iban: string;
  payment_reference: string;
}

export interface ExportPayments {
  expense_ids: string[];
  bank_account_id: string;
  execution_date: string;
  repeat_confirmed: boolean;
  /** Expense id to the IBAN accepted instead of the approved one. */
  confirmed_ibans: Record<string, string>;
}
