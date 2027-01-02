import client from './client';
import type { EmailSettings, ProvidedEmail, UpdateEmailSettings, TestEmailRequest } from '@/types/email';

export const emailApi = {
  getSettings() {
    return client.get<EmailSettings | null>('/settings/email');
  },

  getProvided() {
    return client.get<ProvidedEmail | null>('/settings/email/provided');
  },

  updateSettings(data: UpdateEmailSettings) {
    return client.put<EmailSettings>('/settings/email', data);
  },

  sendTestEmail(data?: TestEmailRequest) {
    return client.post<{ message: string; to: string }>('/settings/email/test', data ?? {});
  },

  sendInvoiceTest(invoiceId: string, data: { to?: string; dunning_level_id?: string }) {
    return client.post<{ sent_to: string }>(`/invoices/${invoiceId}/test-email`, data);
  },

  emailInvoice(invoiceId: string) {
    return client.post<{ message: string }>(`/invoices/${invoiceId}/email`);
  },
};
