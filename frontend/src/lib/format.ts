import { amountLocale, isGermanCompany } from '@/lib/books';

const chfFormatter = new Intl.NumberFormat('de-CH', {
  style: 'currency',
  currency: 'CHF',
  minimumFractionDigits: 2,
  maximumFractionDigits: 2,
});

export function formatCHF(value: string | number): string {
  const num = typeof value === 'string' ? parseFloat(value) : value;
  if (isNaN(num)) return 'CHF 0.00';
  return chfFormatter.format(num);
}

export function formatAmount(value: string | number): string {
  const num = typeof value === 'string' ? parseFloat(value) : value;
  if (isNaN(num)) return '0.00';
  return new Intl.NumberFormat(amountLocale(), {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  }).format(num);
}

export function formatDate(value: string): string {
  if (!value) return '—';
  return value;
}

/** An amount in a table or a sum: 1234.50 as before, 1.234,50 for a German company. */
export function showAmount(value: number): string {
  return isGermanCompany() ? formatAmount(value) : value.toFixed(2);
}
