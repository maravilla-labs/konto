import { MESSAGES } from '@/i18n/messages';
import { normalizeLanguage } from '@/lib/language';

/** For code outside React components. The provider keeps the language in local storage. */
export function translate(key: string): string {
  const language = normalizeLanguage(window.localStorage.getItem('hope.ui_language')) ?? 'en';
  return MESSAGES[language][key] ?? MESSAGES.en[key] ?? key;
}
