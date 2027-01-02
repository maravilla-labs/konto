import { localeForLanguage } from '@/lib/i18n-locale';

export function monthName(month: number, language: string): string {
  const day = new Date(Date.UTC(2000, month - 1, 1));
  return day.toLocaleDateString(localeForLanguage(language), { month: 'long', timeZone: 'UTC' });
}

/** Put values into a text such as "{days} of {of} days". */
export function fill(text: string, values: Record<string, string | number>): string {
  return text.replace(/\{(\w+)\}/g, (whole, name: string) => String(values[name] ?? whole));
}
