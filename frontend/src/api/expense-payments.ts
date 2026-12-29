import client from './client';
import type { ExportPayments, OpenPayment, PaymentDetails } from '@/types/expense-payment';

export const expensePaymentsApi = {
  list() {
    return client.get<OpenPayment[]>('/expense-payments');
  },

  updateDetails(expenseId: string, data: PaymentDetails) {
    return client.put(`/expenses/${expenseId}/payment-details`, data);
  },

  /** Returns the XML as text; errors stay readable JSON. */
  export(data: ExportPayments) {
    return client.post<string>('/expense-payments/export', data);
  },
};
