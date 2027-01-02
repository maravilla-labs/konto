import { translate } from '@/i18n/translate';

/** Why a bank transaction could not be matched or undone, if the server knows. */
export function bankError(error: unknown, otherwise = translate('bank.failed')): string {
  const code = (error as { response?: { data?: { error?: string } } })?.response?.data?.error;
  if (!code?.startsWith('bank_') && code !== 'rate_missing') return otherwise;
  const key = `bank.error_${code}`;
  const text = translate(key);
  return text === key ? otherwise : text;
}
