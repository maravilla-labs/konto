import type { CompanySettings } from '@/types/settings';

/** Pages that follow Swiss rules and mean nothing for a German company. */
const SWISS_ONLY = [
  '/payroll',
  '/reports/annual-report',
  '/reports/salary-certificates',
  '/reports/vat-report',
  '/settings/payroll-settings',
  '/settings/shareholders',
];

let german = false;

/** The chart of accounts is fixed once something is booked, so this is no state to watch. */
export function rememberBooks(settings: CompanySettings) {
  german = isGermanChart(settings.chart);
}

export function isGermanChart(chart: string): boolean {
  return chart.startsWith('de-');
}

export function isGermanCompany(): boolean {
  return german;
}

export function isHiddenPage(pathname: string): boolean {
  return german && SWISS_ONLY.some((path) => pathname === path || pathname.startsWith(`${path}/`));
}

/** German account numbers have at least four digits: 860 is written 0860. */
export function showAccountNumber(number: number): string {
  return german ? String(number).padStart(4, '0') : String(number);
}

/** How amounts are written where the company's number format is not used. */
export function amountLocale(): string {
  return german ? 'de-DE' : 'de-CH';
}
