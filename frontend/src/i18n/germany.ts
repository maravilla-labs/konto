import type { SupportedLanguage } from '@/lib/language';

/** What a company chooses at setup: currency, and account numbers in Germany. */
export const GERMANY_MESSAGES: Record<SupportedLanguage, Record<string, string>> = {
  en: {
    'germany.scope': 'Konto for Germany is a technology preview. This version is made for GmbH and UG with a turnover of up to EUR 800,000 a year and VAT due when invoiced. The limit is only information; nothing is locked above it.',
    'germany.currency': 'Currency of the books',
    'germany.currency_fixed': 'The currency of the books can only be changed until the first journal entry.',
    'germany.chart': 'Account numbers',
    'germany.chart_de-04': '04: ordered as in the annual accounts',
    'germany.chart_de-03': '03: ordered by process',
    'germany.chart_hint': 'Both contain the same accounts. If a tax adviser helps you, ask which numbers they use. This can only be changed until the first journal entry.',
  },
  de: {
    'germany.scope': 'Konto für Deutschland ist eine Technologievorschau. Diese Version ist für GmbH und UG mit bis zu 800.000 EUR Umsatz im Jahr und Umsatzsteuer nach vereinbarten Entgelten (Soll-Versteuerung) gemacht. Die Grenze ist nur ein Hinweis, darüber wird nichts gesperrt.',
    'germany.currency': 'Währung der Buchhaltung',
    'germany.currency_fixed': 'Die Währung der Buchhaltung lässt sich nur bis zur ersten Buchung ändern.',
    'germany.chart': 'Kontonummern',
    'germany.chart_de-04': '04: geordnet wie im Jahresabschluss',
    'germany.chart_de-03': '03: geordnet nach Abläufen',
    'germany.chart_hint': 'Beide enthalten dieselben Konten. Falls Sie eine Steuerberatung haben, fragen Sie dort nach den verwendeten Nummern. Ändern lässt sich das nur bis zur ersten Buchung.',
  },
  fr: {
    'germany.scope': 'Konto pour l’Allemagne est un aperçu technologique. Cette version s’adresse aux GmbH et UG dont le chiffre d’affaires ne dépasse pas 800 000 EUR par an et dont la TVA est due à la facturation. Cette limite est indicative, rien n’est bloqué au-delà.',
    'germany.currency': 'Monnaie de la comptabilité',
    'germany.currency_fixed': 'La monnaie de la comptabilité ne peut être modifiée que jusqu’à la première écriture.',
    'germany.chart': 'Numéros de compte',
    'germany.chart_de-04': '04 : dans l’ordre des comptes annuels',
    'germany.chart_de-03': '03 : dans l’ordre des processus',
    'germany.chart_hint': 'Les deux contiennent les mêmes comptes. Si un conseiller fiscal vous aide, demandez-lui quels numéros il utilise. Modifiable seulement jusqu’à la première écriture.',
  },
  it: {
    'germany.scope': 'Konto per la Germania è un’anteprima tecnologica. Questa versione è pensata per GmbH e UG con un fatturato fino a 800’000 EUR all’anno e IVA dovuta alla fatturazione. Il limite è solo indicativo, oltre non viene bloccato nulla.',
    'germany.currency': 'Valuta della contabilità',
    'germany.currency_fixed': 'La valuta della contabilità può essere modificata solo fino alla prima registrazione.',
    'germany.chart': 'Numeri di conto',
    'germany.chart_de-04': '04: nell’ordine del bilancio annuale',
    'germany.chart_de-03': '03: nell’ordine dei processi',
    'germany.chart_hint': 'Entrambi contengono gli stessi conti. Se vi assiste un consulente fiscale, chiedete quali numeri usa. Modificabile solo fino alla prima registrazione.',
  },
};
