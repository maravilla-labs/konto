import { useQuery } from '@tanstack/react-query';
import { Card, CardContent } from '@/components/ui/card';
import client from '@/api/client';
import { formatAmount } from '@/lib/format';
import { useI18n } from '@/i18n';

interface CurrencySum {
  currency: string;
  receivable: string;
  payable: string;
}

/** The open amounts before conversion; shown once there is more than one currency. */
export function CurrencyTotals({ kind }: { kind: 'receivable' | 'payable' }) {
  const { t } = useI18n();
  const { data } = useQuery({
    queryKey: ['invoices', 'open-by-currency'],
    queryFn: () => client.get<CurrencySum[]>('/open-items/by-currency').then((r) => r.data),
  });
  const rows = (data ?? []).filter((row) => Number(row[kind]));
  if (rows.length < 2) return null;
  return (
    <Card>
      <CardContent className="space-y-1 py-3 text-sm">
        <p className="text-muted-foreground">{t('open.by_currency')}</p>
        {rows.map((row) => (
          <p key={row.currency} className="flex justify-between">
            <span>{row.currency}</span><span className="font-mono">{formatAmount(row[kind])}</span>
          </p>
        ))}
      </CardContent>
    </Card>
  );
}
