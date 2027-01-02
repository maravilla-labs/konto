import axios from 'axios';
import { extractErrorMessage } from '@/api/client';

/** Why an invoice was not issued, in the user's language. */
export function invoiceErrorMessage(error: unknown, t: (key: string, fallback?: string) => string): string {
  const message = extractErrorMessage(error);
  if (!axios.isAxiosError(error) || !['invoice_incomplete', 'einvoice_incomplete'].includes(error.response?.data?.error)) return message;
  const gaps = [...message.matchAll(/\[(\w+)\]/g)].map(([, key]) => t(`germany.missing_${key}`));
  const intro = error.response?.data.error === 'einvoice_incomplete' ? 'germany.einvoice_incomplete' : 'germany.incomplete';
  return `${t(intro)} ${gaps.join('; ')}`;
}
