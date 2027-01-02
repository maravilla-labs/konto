import type { SupportedLanguage } from '@/lib/language';

export const EXTRA_SCREEN_MESSAGES: Record<SupportedLanguage, Record<string, string>> = {
  en: {
    'x.total_of': 'Total {name}',
    'x.dunning_done': 'Reminder run finished, reminders sent: {count}',
    'x.errors_occurred': 'Errors: {count}',
    'x.min_short': 'min',
    'x.chf_swiss_franc': 'CHF — Swiss Franc',
  },
  de: {
    'x.total_of': 'Total {name}',
    'x.dunning_done': 'Mahnlauf beendet, versendete Mahnungen: {count}',
    'x.errors_occurred': 'Fehler: {count}',
    'x.min_short': 'Min.',
    'x.chf_swiss_franc': 'CHF — Schweizer Franken',
  },
  fr: {
    'x.total_of': 'Total {name}',
    'x.dunning_done': 'Envoi des rappels terminé, rappels envoyés : {count}',
    'x.errors_occurred': 'Erreurs : {count}',
    'x.min_short': 'min',
    'x.chf_swiss_franc': 'CHF — Franc suisse',
  },
  it: {
    'x.total_of': 'Totale {name}',
    'x.dunning_done': 'Invio dei solleciti concluso, solleciti inviati: {count}',
    'x.errors_occurred': 'Errori: {count}',
    'x.min_short': 'min',
    'x.chf_swiss_franc': 'CHF — Franco svizzero',
  },
};
