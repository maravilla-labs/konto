import { extractErrorMessage } from '@/api/client';
import { translate } from '@/i18n/translate';

/** Why a bank transaction could not be matched or undone, if the server says. */
export function bankError(error: unknown, otherwise = translate('bank.failed')): string {
  const data = (error as { response?: { data?: unknown } })?.response?.data;
  return data && typeof data === 'object' ? extractErrorMessage(error) : otherwise;
}
