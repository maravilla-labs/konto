/**
 * The ledger of one account. Without `from` it starts at the first entry, as the
 * balances of the chart of accounts, trial balance and balance sheet do.
 */
export function ledgerPath(accountId: string, period: { from?: string; to?: string } = {}): string {
  const params = new URLSearchParams({ account_id: accountId, from: period.from ?? '' });
  if (period.to) params.set('to', period.to);
  return `/reports/account-ledger?${params}`;
}
