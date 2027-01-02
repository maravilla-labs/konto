import { MESSAGES } from '@/i18n/messages';
import { germanWording } from '@/lib/german-wording';
import { normalizeLanguage } from '@/lib/language';

/** For code outside React components. The provider keeps the language in local storage. */
export function translate(key: string): string {
  const language = normalizeLanguage(window.localStorage.getItem('hope.ui_language')) ?? 'en';
  return germanWording(MESSAGES[language][key] ?? MESSAGES.en[key] ?? key, language);
}
