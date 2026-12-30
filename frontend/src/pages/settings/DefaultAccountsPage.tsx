import { useState, useEffect } from 'react';
import { useQuery, useMutation, useQueryClient } from '@tanstack/react-query';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { Skeleton } from '@/components/ui/skeleton';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { defaultAccountsApi } from '@/api/default-accounts';
import { useAccounts } from '@/hooks/useApi';
import { toast } from 'sonner';
import { Save } from 'lucide-react';
import { useI18n } from '@/i18n';
import { StickyToolbar, type ToolbarAction } from '@/components/ui/sticky-toolbar';
import type { DefaultAccount } from '@/types/default-account';
import { isGermanCompany, showAccountNumber } from '@/lib/books';

const BALANCE = [
  'ar_account', 'ap_account', 'vat_payable', 'vat_receivable', 'retained_earnings',
  'annual_result', 'opening_balance',
];

/** Payroll and the net tax rate exist only in Swiss books. */
function isSwissRole(key: string) {
  return isGermanCompany() && (groupOf(key) === 'accounts.group_payroll' || key === 'vat_difference');
}

function groupOf(key: string) {
  if (BALANCE.includes(key)) return 'accounts.group_balance';
  if (key.startsWith('payroll_') || key === 'wage_expense' || key === 'bank_default') return 'accounts.group_payroll';
  return 'accounts.group_result';
}

export function DefaultAccountsPage() {
  const { t } = useI18n();
  const queryClient = useQueryClient();
  const { data: defaults, isLoading } = useQuery({
    queryKey: ['default-accounts'],
    queryFn: () => defaultAccountsApi.list().then((r) => r.data),
  });
  const { data: accountsData } = useAccounts({ per_page: 500 });
  const accounts = accountsData?.data ?? [];

  const [edits, setEdits] = useState<Record<string, string | null>>({});
  const [hasChanges, setHasChanges] = useState(false);

  useEffect(() => {
    if (defaults) {
      const initial: Record<string, string | null> = {};
      defaults.forEach((d) => { initial[d.setting_key] = d.account_id; });
      setEdits(initial);
      setHasChanges(false);
    }
  }, [defaults]);

  const mutation = useMutation({
    mutationFn: (settings: { setting_key: string; account_id: string | null }[]) =>
      defaultAccountsApi.update(settings),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ['default-accounts'] });
      toast.success(t('accounts.saved'));
      setHasChanges(false);
    },
    onError: (error: { response?: { data?: { message?: string } } }) =>
      toast.error(t('accounts.failed'), { description: error.response?.data?.message }),
  });

  function handleChange(key: string, value: string) {
    const accountId = value === '__none__' ? null : value;
    setEdits((prev) => ({ ...prev, [key]: accountId }));
    setHasChanges(true);
  }

  function handleSave() {
    const settings = Object.entries(edits).map(([setting_key, account_id]) => ({
      setting_key,
      account_id,
    }));
    mutation.mutate(settings);
  }

  const groups = new Map<string, DefaultAccount[]>();
  // Konto books nothing to the cash account by itself.
  (defaults ?? []).filter((d) => d.setting_key !== 'cash_account' && !isSwissRole(d.setting_key)).forEach((d) => {
    const group = groupOf(d.setting_key);
    if (!groups.has(group)) groups.set(group, []);
    groups.get(group)!.push(d);
  });

  return (
    <div className="space-y-4">
      <StickyToolbar
        actions={[
          { icon: <Save className="h-4 w-4" />, label: t('common.save', 'Save Changes'), onClick: handleSave, disabled: !hasChanges || mutation.isPending, loading: mutation.isPending, primary: true, writes: true },
        ] satisfies ToolbarAction[]}
      >
        <span />
      </StickyToolbar>
      <p className="text-sm text-muted-foreground">{t('accounts.intro')}</p>

      {isLoading ? (
        <div className="space-y-2">
          {Array.from({ length: 5 }).map((_, i) => <Skeleton key={i} className="h-16 w-full" />)}
        </div>
      ) : (
        Array.from(groups.entries()).sort().map(([group, items]) => (
          <Card key={group}>
            <CardHeader className="pb-3">
              <CardTitle className="text-base">{t(group)}</CardTitle>
            </CardHeader>
            <CardContent className="space-y-4">
              {items.map((da) => {
                return (
                  <div key={da.setting_key} className="grid gap-2 sm:grid-cols-[1fr_300px] sm:items-center">
                    <p className="text-sm font-medium">{t(`account_role.${da.setting_key}`)}</p>
                    <Select
                      value={edits[da.setting_key] ?? '__none__'}
                      onValueChange={(v) => handleChange(da.setting_key, v)}
                    >
                      <SelectTrigger>
                        <SelectValue placeholder={t('accounts.choose')} />
                      </SelectTrigger>
                      <SelectContent>
                        <SelectItem value="__none__">{t('common.none')}</SelectItem>
                        {accounts.map((a) => (
                          <SelectItem key={a.id} value={a.id}>
                            {showAccountNumber(a.number)} · {a.name}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </div>
                );
              })}
            </CardContent>
          </Card>
        ))
      )}
    </div>
  );
}
