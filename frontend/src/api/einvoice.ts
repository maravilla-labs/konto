import client from './client';

export interface EInvoice {
  number: string;
  issue_date: string;
  delivery_date: string | null;
  due_date: string | null;
  currency: string;
  seller: { name: string; street: string | null; postal_code: string | null; city: string | null; vat_id: string | null; tax_number: string | null };
  buyer: { name: string };
  lines: { name: string; quantity: string | null; net: string }[];
  taxes: { category: string; rate: string; basis: string; amount: string }[];
  gross_total: string;
  payable: string;
  iban: string | null;
}

export function receiveEInvoice(file: File) {
  const form = new FormData();
  form.append('file', file);
  return client.post<{ expense_id: string; warnings: string[] }>('/expenses/e-invoice', form, {
    headers: { 'Content-Type': 'multipart/form-data' },
  }).then((r) => r.data);
}

export function confirmIban(expenseId: string, iban: string) {
  return client.post(`/expenses/${expenseId}/confirm-iban`, { iban });
}

export function getEInvoice(expenseId: string) {
  return client.get<EInvoice | null>(`/expenses/${expenseId}/e-invoice`).then((r) => r.data);
}
