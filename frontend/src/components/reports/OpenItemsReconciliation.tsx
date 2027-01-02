import { Link } from 'react-router-dom';
import { useQuery } from '@tanstack/react-query';
import { reportNoticesApi, type ReconciliationCause } from '@/api/report-notices';
import { LedgerLink } from '@/components/accounts/LedgerLink';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { useI18n } from '@/i18n';
import { formatAmount } from '@/lib/format';

const PATHS = { entry: '/journal', invoice: '/invoices', expense: '/expenses' } as const;

/** The list of open items against the ledger account, and why they differ. */
export function OpenItemsReconciliation({ kind }: { kind: 'receivable' | 'payable' }) {
  const { t } = useI18n();
  const { data } = useQuery({
    queryKey: ['open-items-reconciliation', kind],
    queryFn: () => reportNoticesApi.openItems(kind).then((r) => r.data),
  });
  if (!data) return null;
  const line = (label: string, value: string, bold = false) => (
    <div className={`flex justify-between ${bold ? 'border-t pt-1 font-semibold' : ''}`}>
      <span>{label}</span>
      <span className="font-mono">{formatAmount(value)}</span>
    </div>
  );
  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="text-base">
          <LedgerLink accountId={data.account_id}>
            {t('reconcile.title').replace('{account}', `${data.account_number} ${data.account_name}`)}
          </LedgerLink>
        </CardTitle>
      </CardHeader>
      <CardContent className="space-y-1 text-sm">
        {line(t('reconcile.ledger'), data.ledger)}
        {line(t('reconcile.list'), data.list)}
        {line(t('reconcile.difference'), data.difference, true)}
        {Number(data.difference) === 0 && <p className="text-muted-foreground">{t('reconcile.agrees')}</p>}
        <Cause title={t('reconcile.without_document')} cause={data.without_document} />
        <Cause title={t('reconcile.not_booked')} cause={data.not_booked} />
        <Cause title={t('reconcile.booked_differently')} cause={data.booked_differently} />
      </CardContent>
    </Card>
  );
}

function Cause({ title, cause }: { title: string; cause: ReconciliationCause }) {
  const { t } = useI18n();
  if (cause.count === 0) return null;
  return (
    <details className="pt-2">
      <summary className="flex cursor-pointer justify-between gap-2">
        <span>{title} ({cause.count})</span>
        <span className="font-mono">{formatAmount(cause.total)}</span>
      </summary>
      <div className="mt-1 max-h-72 overflow-auto pl-4">
        {cause.items.map((item) => (
          <div key={`${item.kind}-${item.id}`} className="flex justify-between gap-2 border-t py-1">
            <Link to={`${PATHS[item.kind]}/${item.id}`} className="hover:underline">
              {item.date} {item.label}
            </Link>
            <span className="font-mono">{formatAmount(item.amount)}</span>
          </div>
        ))}
        {cause.count > cause.items.length && (
          <p className="pt-1 text-muted-foreground">
            {t('reconcile.more').replace('{shown}', String(cause.items.length)).replace('{count}', String(cause.count))}
          </p>
        )}
      </div>
    </details>
  );
}
