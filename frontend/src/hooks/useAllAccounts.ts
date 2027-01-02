import { useQuery } from '@tanstack/react-query';
import { accountsApi } from '@/api/accounts';
import { useAccess } from '@/hooks/useAccess';
import type { Account } from '@/types/accounts';

/** The server gives at most this many per page. */
const PAGE = 200;

async function allAccounts(): Promise<Account[]> {
  const accounts: Account[] = [];
  for (let page = 1; ; page++) {
    const { data } = await accountsApi.list({ page, per_page: PAGE });
    accounts.push(...data.data);
    if (data.data.length < PAGE || accounts.length >= data.total) return accounts;
  }
}

/** Every account, for choosing one. */
export function useAllAccounts() {
  const { isEmployee } = useAccess();
  return useQuery({ queryKey: ['accounts', 'all'], queryFn: allAccounts, enabled: !isEmployee });
}
