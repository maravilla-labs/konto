import { translate } from '@/i18n/translate';

/** Why an email was not sent, if the server knows; else the given text. */
export function mailError(error: unknown, otherwise: string): string {
  const code = (error as { response?: { data?: { error?: string } } })?.response?.data?.error;
  if (!code?.startsWith('mail_')) return otherwise;
  const key = `mail.error_${code}`;
  const text = translate(key);
  return text === key ? otherwise : text;
}
