import { ReportNotices } from '@/components/reports/ReportNotices';
import { LedgerLink } from '@/components/accounts/LedgerLink';
import { isoDate } from '@/lib/date';
import { useState, useMemo } from 'react';
import { useTrialBalance } from '@/hooks/useApi';
import { Card, CardContent } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Skeleton } from '@/components/ui/skeleton';
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table';
import { StickyToolbar, type ToolbarAction, type ToolbarOverflowItem } from '@/components/ui/sticky-toolbar';
import { formatAmount } from '@/lib/format';
import { downloadCsv } from '@/lib/export';
import { Download, RefreshCw } from 'lucide-react';
import { showAccountNumber } from '@/lib/books';
import { useI18n } from '@/i18n';

export function TrialBalancePage() {
  const { t } = useI18n();
  const today = isoDate();
  const [asOf, setAsOf] = useState(today);
  const { data, isLoading, refetch } = useTrialBalance({ as_of: asOf });

  const totals = data?.reduce(
    (acc, row) => ({
      debit: acc.debit + parseFloat(row.total_debit || '0'),
      credit: acc.credit + parseFloat(row.total_credit || '0'),
    }),
    { debit: 0, credit: 0 }
  );

  const actions = useMemo<ToolbarAction[]>(() => [
    { icon: <RefreshCw className="h-4 w-4" />, label: t('x.generate'), onClick: () => refetch(), disabled: isLoading, loading: isLoading, primary: true },
  ], [isLoading]);

  const overflow = useMemo<ToolbarOverflowItem[]>(() => [
    { icon: <Download className="h-4 w-4" />, label: t('x.export_csv'), onClick: () => downloadCsv('/reports/trial-balance', { as_of: asOf }) },
  ], [asOf]);

  return (
    <div className="space-y-4">
      <StickyToolbar actions={actions} overflow={overflow}>
        <div className="flex items-center gap-1">
          <Label className="text-xs text-muted-foreground">{t('x.as_of')}</Label>
          <Input type="date" value={asOf} onChange={(e) => setAsOf(e.target.value)} className="h-8 text-sm w-36" />
        </div>
      </StickyToolbar>

      <ReportNotices />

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
                  <TableHead className="w-20">{t('x.acct')}</TableHead>
                  <TableHead>{t('x.account_name')}</TableHead>
                  <TableHead className="hidden sm:table-cell">{t('x.type')}</TableHead>
                  <TableHead className="text-right">{t('x.debit')}</TableHead>
                  <TableHead className="text-right">{t('x.credit')}</TableHead>
                  <TableHead className="text-right">{t('x.balance')}</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {data.map((row) => (
                  <TableRow key={row.account_id}>
                    <TableCell className="font-mono text-sm text-muted-foreground">
                      <LedgerLink accountId={row.account_id} to={asOf}>{showAccountNumber(row.account_number)}</LedgerLink>
                    </TableCell>
                    <TableCell className="font-medium">
                      <LedgerLink accountId={row.account_id} to={asOf}>{row.account_name}</LedgerLink>
                    </TableCell>
                    <TableCell className="hidden sm:table-cell text-muted-foreground">
                      {row.account_type}
                    </TableCell>
                    <TableCell className="text-right font-mono text-sm">
                      {formatAmount(row.total_debit)}
                    </TableCell>
                    <TableCell className="text-right font-mono text-sm">
                      {formatAmount(row.total_credit)}
                    </TableCell>
                    <TableCell className="text-right font-mono text-sm font-medium">
                      {formatAmount(row.balance)}
                    </TableCell>
                  </TableRow>
                ))}
                {totals && (
                  <TableRow className="bg-muted/50 font-bold">
                    <TableCell colSpan={3}>{t('x.totals')}</TableCell>
                    <TableCell className="text-right font-mono text-sm">
                      {formatAmount(totals.debit.toFixed(2))}
                    </TableCell>
                    <TableCell className="text-right font-mono text-sm">
                      {formatAmount(totals.credit.toFixed(2))}
                    </TableCell>
                    <TableCell />
                  </TableRow>
                )}
              </TableBody>
            </Table>
          ) : (
            <p className="py-8 text-center text-sm text-muted-foreground">
              {t('x.click_generate_to_view_the_trial_balance')}
            </p>
          )}
        </CardContent>
      </Card>
    </div>
  );
}
