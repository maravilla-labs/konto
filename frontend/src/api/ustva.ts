import client from './client';

export interface UstvaBooking {
  entry_id: string;
  date: string;
  posting_number: number | null;
  description: string;
  amount: string;
}

export interface UstvaReturn {
  from: string;
  to: string;
  on_payment: boolean;
  small_business: boolean;
  figures: {
    field: number;
    is_base: boolean;
    amount: string;
    computed_tax: string | null;
    bookings: UstvaBooking[];
  }[];
  to_pay: string;
  without_code: UstvaBooking[];
  foreign_currency: boolean;
}

export function getVatReturn(params: { year: number; month?: number; quarter?: number }) {
  return client.get<UstvaReturn>('/reports/ustva', { params }).then((r) => r.data);
}
