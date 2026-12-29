export interface AccountBalance {
  account_id: string;
  account_number: number;
  account_name: string;
  balance: string;
}

/** One row per account that has a balance in either period, by account number. */
export function compareAccounts(current: AccountBalance[], comparison: AccountBalance[] = []) {
  const byId = (list: AccountBalance[]) => new Map(list.map((a) => [a.account_id, a]));
  const now = byId(current);
  const before = byId(comparison);
  return [...new Map([...before, ...now]).values()]
    .sort((a, b) => a.account_number - b.account_number)
    .map((account) => {
      const cur = parseFloat(now.get(account.account_id)?.balance ?? '0');
      const prev = parseFloat(before.get(account.account_id)?.balance ?? '0');
      const variance = cur - prev;
      return { account, cur, prev, variance, percent: prev === 0 ? 0 : (variance / Math.abs(prev)) * 100 };
    });
}
