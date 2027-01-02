import client from './client';

export interface OpeningBooking {
  entry_id: string;
  date: string;
  description: string;
  account_number: number;
  account_name: string;
  amount: string;
  counted: boolean;
  decided: boolean;
}

export interface OpeningDifference {
  date: string;
  account_id: string;
  account_number: number;
  account_name: string;
  opening: string;
  carried: string;
}

export interface ReportNoticesData {
  openings: { bookings: OpeningBooking[]; differences: OpeningDifference[] };
  overlaps: { first: string; second: string; from: string; to: string }[];
}

export interface ReconciliationItem {
  kind: 'entry' | 'invoice' | 'expense';
  id: string;
  date: string;
  label: string;
  amount: string;
}

export interface ReconciliationCause {
  total: string;
  count: number;
  items: ReconciliationItem[];
}

export interface Reconciliation {
  account_id: string;
  account_number: number;
  account_name: string;
  ledger: string;
  list: string;
  difference: string;
  without_document: ReconciliationCause;
  not_booked: ReconciliationCause;
  booked_differently: ReconciliationCause;
}

export const reportNoticesApi = {
  get: () => client.get<ReportNoticesData>('/reports/notices'),
  decide: (entryId: string, counted: boolean | null) =>
    client.put<ReportNoticesData>(`/reports/opening-bookings/${entryId}`, { counted }),
  openItems: (kind: 'receivable' | 'payable') =>
    client.get<Reconciliation | null>('/reports/open-items', { params: { kind } }),
};
