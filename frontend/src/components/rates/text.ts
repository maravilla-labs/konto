/** Puts values into `{name}` places of a text. */
export function fill(text: string, values: Record<string, string>): string {
  return text.replace(/\{(\w+)\}/g, (all, name: string) => values[name] ?? all);
}

const SOURCES: Record<string, string> = {
  manual: 'rates.source_manual',
  'BAZG daily': 'rates.source_bazg_daily',
  'BAZG monthly': 'rates.source_bazg_monthly',
  invoice: 'rates.source_invoice',
  ECB: 'rates.source_ecb',
};

export function sourceLabel(t: (key: string) => string, source: string): string {
  return SOURCES[source] ? t(SOURCES[source]) : source;
}
