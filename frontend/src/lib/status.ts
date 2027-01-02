import { translate } from '@/i18n/translate';

/** The stored status as the user reads it; an unknown one stays as it is. */
export function statusLabel(status: string): string {
  const key = `status.${status}`;
  const text = translate(key);
  return text === key ? status : text;
}
