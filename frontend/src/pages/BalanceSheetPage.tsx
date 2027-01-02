import { ReportNotices } from '@/components/reports/ReportNotices';
import { LedgerLink } from '@/components/accounts/LedgerLink';
import { isoDate } from '@/lib/date';
import { useState, useMemo } from 'react';
import { useBalanceSheet } from '@/hooks/useApi';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Skeleton } from '@/components/ui/skeleton';
import {
  Table, TableBody, TableCell, TableHead, TableHeader, TableRow,
} from '@/components/ui/table';
import { StickyToolbar, type ToolbarAction, type ToolbarOverflowItem } from '@/components/ui/sticky-toolbar';
import { formatAmount } from '@/lib/format';
import { compareAccounts, type AccountBalance as Acct } from '@/lib/compare-accounts';
import { downloadCsv } from '@/lib/export';
import { Download, RefreshCw } from 'lucide-react';
import { showAccountNumber } from '@/lib/books';
import { useI18n } from '@/i18n';

export function BalanceSheetPage() {
  const { t } = useI18n();
  const today = isoDate();
  const [asOf, setAsOf] = useState(today);
  const [compAsOf, setCompAsOf] = useState('');
  const { data, isLoading, refetch } = useBalanceSheet({ as_of: asOf });
  const { data: compData, refetch: compRefetch } = useBalanceSheet(
    compAsOf ? { as_of: compAsOf } : undefined,
  );

  const comparing = !!(compAsOf && compData);

  const handleGenerate = () => {
    refetch();
    if (compAsOf) compRefetch();
  };

  const actions: ToolbarAction[] = [
    { icon: <RefreshCw className="h-4 w-4" />, label: t('x.generate'), onClick: handleGenerate, disabled: isLoading, loading: isLoading, primary: true },
  ];

  const overflow = useMemo<ToolbarOverflowItem[]>(() => [
    { icon: <Download className="h-4 w-4" />, label: t('x.export_csv'), onClick: () => downloadCsv('/reports/balance-sheet', { as_of: asOf }) },
  ], [asOf]);

  return (
    <div className="space-y-4">
      <StickyToolbar actions={actions} overflow={overflow}>
        <div className="flex items-center gap-1">
          <Label className="text-xs text-muted-foreground">{t('x.as_of')}</Label>
          <Input type="date" value={asOf} onChange={(e) => setAsOf(e.target.value)} className="h-8 text-sm w-36" />
        </div>
        <div className="flex items-center gap-1">
          <Label className="text-xs text-muted-foreground">{t('x.compare_to')}</Label>
          <Input type="date" value={compAsOf} onChange={(e) => setCompAsOf(e.target.value)} className="h-8 text-sm w-36" />
        </div>
      </StickyToolbar>

      <ReportNotices />

      {isLoading ? (
        <div className="space-y-2">
          {Array.from({ length: 3 }).map((_, i) => <Skeleton key={i} className="h-32 w-full" />)}
        </div>
      ) : data ? (
        <div className="space-y-4">
          <BSSection period={{ to: asOf }} title={t('x.assets')} accounts={data.assets} compAccounts={comparing ? compData?.assets : undefined} comparing={comparing} />
          <BSSection period={{ to: asOf }} title={t('x.liabilities')} accounts={data.liabilities} compAccounts={comparing ? compData?.liabilities : undefined} comparing={comparing} />
          <BSSection period={{ to: asOf }} title={t('x.equity')} accounts={data.equity} compAccounts={comparing ? compData?.equity : undefined} comparing={comparing} />

          <TotalCard label={t('x.total_assets')} current={data.total_assets} comp={compData?.total_assets} comparing={comparing} />
          <TotalCard label={t('x.total_liabilities_equity')} current={data.total_liabilities_equity}
            comp={compData?.total_liabilities_equity} comparing={comparing} />
        </div>
      ) : (
        <Card><CardContent className="py-8"><p className="text-center text-sm text-muted-foreground">{t('x.click_generate_to_view_the_balance_sheet')}</p></CardContent></Card>
      )}
    </div>
  );
}

function BSSection({ title, accounts, compAccounts, comparing, period }: {
  period: { to: string };
  title: string; accounts: Acct[]; compAccounts?: Acct[]; comparing: boolean;
}) {
  const { t } = useI18n();
  const total = accounts.reduce((s, a) => s + parseFloat(a.balance || '0'), 0);
  const compTotal = (compAccounts ?? []).reduce((s, a) => s + parseFloat(a.balance || '0'), 0);

  return (
    <Card>
      <CardHeader className="pb-2"><CardTitle className="text-base">{title}</CardTitle></CardHeader>
      <CardContent className="p-0">
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead className="w-20">{t('x.acct')}</TableHead>
              <TableHead>{t('x.account')}</TableHead>
              <TableHead className="text-right">{t('x.current')}</TableHead>
              {comparing && <TableHead className="text-right">{t('x.comparison')}</TableHead>}
              {comparing && <TableHead className="text-right">{t('x.variance')}</TableHead>}
              {comparing && <TableHead className="text-right">%</TableHead>}
            </TableRow>
          </TableHeader>
          <TableBody>
            {compareAccounts(accounts, compAccounts).map(({ account: a, cur, prev, variance: v, percent }) => (
              <TableRow key={a.account_id}>
                <TableCell className="font-mono text-sm text-muted-foreground"><LedgerLink accountId={a.account_id} {...period}>{showAccountNumber(a.account_number)}</LedgerLink></TableCell>
                <TableCell><LedgerLink accountId={a.account_id} {...period}>{a.account_name}</LedgerLink></TableCell>
                <TableCell className="text-right font-mono text-sm">{formatAmount(cur)}</TableCell>
                {comparing && <TableCell className="text-right font-mono text-sm">{formatAmount(prev)}</TableCell>}
                {comparing && <TableCell className={`text-right font-mono text-sm ${v >= 0 ? 'text-green-600' : 'text-red-600'}`}>{formatAmount(v)}</TableCell>}
                {comparing && <TableCell className={`text-right font-mono text-sm ${v >= 0 ? 'text-green-600' : 'text-red-600'}`}>{percent.toFixed(1)}%</TableCell>}
              </TableRow>
            ))}
            <TableRow className="bg-muted/50 font-bold">
              <TableCell colSpan={2}>{t('x.subtotal')}</TableCell>
              <TableCell className="text-right font-mono text-sm">{formatAmount(total.toFixed(2))}</TableCell>
              {comparing && <TableCell className="text-right font-mono text-sm">{formatAmount(compTotal.toFixed(2))}</TableCell>}
              {comparing && <VarianceCell current={total} comparison={compTotal} />}
              {comparing && <PctCell current={total} comparison={compTotal} />}
            </TableRow>
          </TableBody>
        </Table>
      </CardContent>
    </Card>
  );
}

function VarianceCell({ current, comparison }: { current: number; comparison: number }) {
  const v = current - comparison;
  return <TableCell className={`text-right font-mono text-sm ${v >= 0 ? 'text-green-600' : 'text-red-600'}`}>{formatAmount(v.toFixed(2))}</TableCell>;
}

function PctCell({ current, comparison }: { current: number; comparison: number }) {
  const v = current - comparison;
  const pct = comparison !== 0 ? (v / Math.abs(comparison)) * 100 : 0;
  return <TableCell className={`text-right font-mono text-sm ${v >= 0 ? 'text-green-600' : 'text-red-600'}`}>{pct.toFixed(1)}%</TableCell>;
}

function TotalCard({ label, current, comp, comparing }: { label: string; current: string; comp?: string; comparing: boolean }) {
  const curNum = parseFloat(current);
  const compNum = parseFloat(comp ?? '0');
  const v = curNum - compNum;
  return (
    <Card>
      <CardContent className="flex items-center justify-between py-4">
        <span className="font-semibold">{label}</span>
        <div className="flex items-center gap-4">
          <span className="font-mono font-bold">{formatAmount(current)}</span>
          {comparing && (
            <>
              <span className="text-sm text-muted-foreground">vs</span>
              <span className="font-mono text-sm">{formatAmount(comp ?? '0')}</span>
              <span className={`font-mono text-sm font-bold ${v >= 0 ? 'text-green-600' : 'text-red-600'}`}>
                ({v >= 0 ? '+' : ''}{formatAmount(v.toFixed(2))})
              </span>
            </>
          )}
        </div>
      </CardContent>
    </Card>
  );
}
