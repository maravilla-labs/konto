import { isoDate } from '@/lib/date';
import { useMemo } from 'react';
import { Link, useSearchParams } from 'react-router-dom';
import { useAccountLedger } from '@/hooks/useApi';
import { Card, CardContent } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Skeleton } from '@/components/ui/skeleton';
import { AccountPicker } from '@/components/ui/AccountPicker';
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table';
import { StickyToolbar, type ToolbarAction } from '@/components/ui/sticky-toolbar';
import { formatAmount } from '@/lib/format';
import { RefreshCw } from 'lucide-react';
import { useI18n } from '@/i18n';

function firstOfMonth(): string {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-01`;
}

export function AccountLedgerPage() {
  const { t } = useI18n();
  // The address holds the choice, so that links, reload and back keep it.
  const [search, setSearch] = useSearchParams();
  const accountId = search.get('account_id') ?? '';
  const from = search.get('from') ?? firstOfMonth();
  const to = search.get('to') ?? isoDate();
  function set(key: string, value: string, replace = true) {
    const next = new URLSearchParams(search);
    next.set(key, value);
    setSearch(next, { replace });
  }

  const params = accountId
    ? { account_id: accountId, from_date: from || undefined, to_date: to || undefined }
    : null;
  const { data, isLoading, refetch } = useAccountLedger(params);

  const actions = useMemo<ToolbarAction[]>(() => [
    { icon: <RefreshCw className="h-4 w-4" />, label: t('x.generate'), onClick: () => refetch(), disabled: isLoading || !accountId, loading: isLoading, primary: true },
  ], [isLoading, accountId]);

  return (
    <div className="space-y-4">
      <StickyToolbar actions={actions}>
        <div className="w-full sm:w-72">
          <AccountPicker
            value={accountId}
            onChange={(id) => { if (id !== accountId) set('account_id', id, false); }}
            placeholder={t('x.select_account')}
            className="h-8 text-sm"
          />
        </div>
        <div className="flex items-center gap-1">
          <Label className="text-xs text-muted-foreground">{t('x.from')}</Label>
          <Input type="date" value={from} onChange={(e) => set('from', e.target.value)} className="h-8 text-sm w-36" />
        </div>
        <div className="flex items-center gap-1">
          <Label className="text-xs text-muted-foreground">{t('x.to')}</Label>
          <Input type="date" value={to} onChange={(e) => set('to', e.target.value)} className="h-8 text-sm w-36" />
        </div>
      </StickyToolbar>

      <Card>
        <CardContent className="p-0">
          {isLoading ? (
            <div className="space-y-2 p-4">
              {Array.from({ length: 5 }).map((_, i) => (
                <Skeleton key={i} className="h-10 w-full" />
              ))}
            </div>
          ) : data && data.length > 0 ? (
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>{t('x.date')}</TableHead>
                  <TableHead>{t('x.description')}</TableHead>
                  <TableHead className="text-right">{t('x.debit')}</TableHead>
                  <TableHead className="text-right">{t('x.credit')}</TableHead>
                  <TableHead className="text-right">{t('x.balance')}</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {data.map((row, i) => (
                  <TableRow key={`${row.entry_id}-${i}`}>
                    <TableCell className="font-mono text-sm">{row.date}</TableCell>
                    <TableCell>
                      <Link to={`/journal/${row.entry_id}`} className="hover:text-primary hover:underline">{row.description}</Link>
                      {!row.counted && (
                        <span className="ml-2 text-xs text-muted-foreground">({t('notices.not_counted')})</span>
                      )}
                    </TableCell>
                    <TableCell className="text-right font-mono text-sm">
                      {formatAmount(row.debit)}
                    </TableCell>
                    <TableCell className="text-right font-mono text-sm">
                      {formatAmount(row.credit)}
                    </TableCell>
                    <TableCell className="text-right font-mono text-sm font-medium">
                      {formatAmount(row.running_balance)}
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          ) : (
            <p className="py-8 text-center text-sm text-muted-foreground">
              {accountId
                ? t('x.click_generate_to_view_the_ledger')
                : t('x.select_an_account_to_view_its_ledger')}
            </p>
          )}
        </CardContent>
      </Card>
    </div>
  );
}
