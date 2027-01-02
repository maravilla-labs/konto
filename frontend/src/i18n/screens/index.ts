import type { SupportedLanguage } from '@/lib/language';
import { SHELL_SCREEN_MESSAGES } from './shell';
import { SALES_SCREEN_MESSAGES } from './sales';
import { DOCUMENTS_SCREEN_MESSAGES } from './documents';
import { DOCUMENTS_2_SCREEN_MESSAGES } from './documents-2';
import { FINANCE_SCREEN_MESSAGES } from './finance';
import { FINANCE_2_SCREEN_MESSAGES } from './finance-2';
import { SETTINGS_SCREEN_MESSAGES } from './settings';
import { SETTINGS_2_SCREEN_MESSAGES } from './settings-2';
import { EXTRA_SCREEN_MESSAGES } from './extra';
import { KEYED_SCREEN_MESSAGES } from './keyed';
import { KEYED_2_SCREEN_MESSAGES } from './keyed-2';
import { ERROR_MESSAGES } from './errors';

const parts = [
  ERROR_MESSAGES,
  KEYED_2_SCREEN_MESSAGES,
  KEYED_SCREEN_MESSAGES,
  EXTRA_SCREEN_MESSAGES,
  SHELL_SCREEN_MESSAGES,
  SALES_SCREEN_MESSAGES,
  DOCUMENTS_SCREEN_MESSAGES,
  DOCUMENTS_2_SCREEN_MESSAGES,
  FINANCE_SCREEN_MESSAGES,
  FINANCE_2_SCREEN_MESSAGES,
  SETTINGS_SCREEN_MESSAGES,
  SETTINGS_2_SCREEN_MESSAGES,
];

const merge = (language: SupportedLanguage): Record<string, string> =>
  Object.assign({}, ...parts.map((part) => part[language]));

export const SCREEN_MESSAGES: Record<SupportedLanguage, Record<string, string>> = {
  en: merge('en'),
  de: merge('de'),
  fr: merge('fr'),
  it: merge('it'),
};
