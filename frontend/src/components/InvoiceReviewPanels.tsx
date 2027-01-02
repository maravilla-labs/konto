import { Link } from 'react-router-dom';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { useAccess } from '@/hooks/useAccess';
import { useAffectedInvoices, useOpenItemAction, usePendingReminders } from '@/hooks/useOpenItems';
import { extractErrorMessage } from '@/api/client';
import { formatAmount } from '@/lib/format';
import { useI18n } from '@/i18n';
import { OldFees } from '@/components/invoices/OldFees';

/** What a person has to look at before Konto goes on by itself. */
export function InvoiceReviewPanels() {
  const { t } = useI18n();
  const { canKeepBooks } = useAccess();
  const { data: pending } = usePendingReminders(canKeepBooks);
  const { data: affected } = useAffectedInvoices(canKeepBooks);
  const action = useOpenItemAction();
  const run = (path: string) => action.mutate(path, { onError: (err) => toast.error(extractErrorMessage(err)) });
  const held = pending?.invoices.filter((i) => i.held === 'unmatched_payment') ?? [];
  const review = pending && pending.invoices.length > 0 && (!pending.confirmed || held.length > 0);

  return (
    <>
      <OldFees />
      {review && (
        <Card>
          <CardHeader>
            <CardTitle className="text-base">{t('open.reminders_title')}</CardTitle>
            {!pending.confirmed && <p className="text-sm text-muted-foreground">{t('open.reminders_hint')}</p>}
          </CardHeader>
          <CardContent className="space-y-1 text-sm">
            {(pending.confirmed ? held : pending.invoices).map((i) => (
              <p key={i.invoice_id} className="flex flex-wrap justify-between gap-2">
                <Link to={`/invoices/${i.invoice_id}`} className="underline">
                  {i.invoice_number} · {i.contact_name} · {i.due_date}
                </Link>
                <span>
                  <span className="font-mono">{i.currency} {formatAmount(i.open)}</span>
                  {' · '}
                  {i.held ? t(`open.held_${i.held}`) : i.next_level ? `${t('open.level')} ${i.next_level}` : '—'}
                </span>
              </p>
            ))}
            {!pending.confirmed && (
              <div className="flex justify-end">
                <Button size="sm" disabled={action.isPending} onClick={() => run('/dunning/confirm')}>
                  {t('open.confirm_reminders')}
                </Button>
              </div>
            )}
          </CardContent>
        </Card>
      )}
      {!!affected?.length && (
        <Card>
          <CardHeader>
            <CardTitle className="text-base">{t('open.affected_title')}</CardTitle>
            <p className="text-sm text-muted-foreground">{t('open.affected_hint')}</p>
          </CardHeader>
          <CardContent className="space-y-2 text-sm">
            {affected.map((i) => (
              <div key={i.invoice_id} className="flex flex-wrap items-center justify-between gap-2">
                <Link to={`/invoices/${i.invoice_id}`} className="underline">{i.invoice_number}</Link>
                <span className="flex items-center gap-2">
                  <span className="font-mono">
                    {t('open.credited')} {i.currency} {formatAmount(i.credited)} · {t('open.invoice_open')} {i.currency} {formatAmount(i.open)}
                  </span>
                  {!Number(i.open) && (
                    <Button
                      size="sm" variant="outline" disabled={action.isPending}
                      onClick={() => run(`/credit-notes/affected-invoices/${i.invoice_id}/settle`)}
                    >
                      {t('open.settle')}
                    </Button>
                  )}
                </span>
              </div>
            ))}
          </CardContent>
        </Card>
      )}
    </>
  );
}
