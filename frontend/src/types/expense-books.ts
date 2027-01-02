export interface BookPayment {
  entry_id: string;
  date: string;
  reference: string | null;
  description: string;
  account_id: string | null;
  account_number: number | null;
}

export interface UnrecordedBooking {
  entry_id: string;
  date: string;
  reference: string | null;
  description: string;
  kind: 'purchase' | 'salary' | 'fee';
  account_number: number;
  account_name: string;
  category_id: string | null;
  category_name: string | null;
  contact_id: string | null;
  currency: string;
  amount: string;
  vat_amount: string;
  total: string;
  payment: 'direct' | 'payable';
  payments: BookPayment[];
  can_be_open: boolean;
  duplicate_of: string | null;
}

export interface UnrecordedFilter {
  year?: number;
  account_id?: string;
  salaries?: boolean;
  fees?: boolean;
  page?: number;
  per_page?: number;
}

export interface UnrecordedPage {
  items: UnrecordedBooking[];
  total: number;
  page: number;
  per_page: number;
  years: number[];
  accounts: { id: string; number: number; name: string }[];
  hidden_salaries: number;
  hidden_fees: number;
}

export interface BookingChoice {
  entry_id: string;
  contact_id?: string | null;
  status?: 'paid' | 'open';
  payment_entry_id?: string;
  not_a_duplicate?: boolean;
}

export interface RecordPlan {
  count: number;
  open_count: number;
  total: string;
}
