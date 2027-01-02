import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Card, CardContent } from '@/components/ui/card';
import { useAccess } from '@/hooks/useAccess';
import { useOpenItemAction, type InvoiceBalance } from '@/hooks/useOpenItems';
import { extractErrorMessage } from '@/api/client';
import { formatAmount } from '@/lib/format';
import { useI18n } from '@/i18n';

/** Shown when a credit note or a reminder fee changes what is open. */
export function InvoiceBalanceCard({ invoiceId, balance }: { invoiceId: string; balance: InvoiceBalance }) {
  const { t } = useI18n();
  const { canKeepBooks } = useAccess();
  const action = useOpenItemAction();
  const fee = Number(balance.fee_open);
  if (!Number(balance.credited) && !fee && !Number(balance.customer_credit)) return null;
  const rows: [string, string][] = [
    [t('open.credited'), balance.credited],
    [t('open.invoice_open'), balance.open],
    [t('open.fee_open'), balance.fee_open],
    [t('open.total_open'), String(Number(balance.open) + fee)],
    [t('open.customer_credit'), balance.customer_credit],
  ];
  return (
    <Card>
      <CardContent className="space-y-1 py-3 text-sm">
        {rows.filter(([, amount]) => Number(amount)).map(([label, amount]) => (
          <p key={label} className="flex justify-between">
            <span>{label}</span><span className="font-mono">{formatAmount(amount)}</span>
          </p>
        ))}
        {canKeepBooks && fee > 0 && (
          <div className="flex justify-end">
            <Button
              size="sm" variant="outline" disabled={action.isPending}
              onClick={() => action.mutate(`/invoices/${invoiceId}/waive-fees`, {
                onSuccess: () => toast.success(t('open.waived')),
                onError: (err) => toast.error(extractErrorMessage(err)),
              })}
            >
              {t('open.waive')}
            </Button>
          </div>
        )}
      </CardContent>
    </Card>
  );
}
