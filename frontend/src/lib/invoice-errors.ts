import axios from 'axios';
import { extractErrorMessage } from '@/api/client';

/** Why an invoice was not issued, in the user's language. */
export function invoiceErrorMessage(error: unknown, t: (key: string, fallback?: string) => string): string {
  const message = extractErrorMessage(error);
  if (!axios.isAxiosError(error) || error.response?.data?.error !== 'invoice_incomplete') return message;
  const gaps = [...message.matchAll(/\[(\w+)\]/g)].map(([, key]) => t(`germany.missing_${key}`));
  return `${t('germany.incomplete')} ${gaps.join('; ')}`;
}
