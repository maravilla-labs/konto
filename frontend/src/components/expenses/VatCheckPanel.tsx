import { Link } from 'react-router-dom';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { useAccess } from '@/hooks/useAccess';
import { useCurrencies } from '@/hooks/useApi';
import { useExpensesToCheck, useMarkChecked } from '@/hooks/useExpenseCorrections';
import { extractErrorMessage } from '@/api/client';
import { formatAmount } from '@/lib/format';
import { useI18n } from '@/i18n';

/** Expenses whose VAT may have been added on top of the receipt total. */
export function VatCheckPanel() {
  const { t } = useI18n();
  const { canKeepBooks } = useAccess();
  const { data } = useExpensesToCheck(canKeepBooks);
  const { data: currencies } = useCurrencies();
  const markChecked = useMarkChecked();
  if (!data?.length) return null;
  return (
    <Card>
      <CardHeader>
        <CardTitle className="text-base">{t('correct.check_title')}</CardTitle>
        <p className="text-sm text-muted-foreground">{t('correct.check_hint')}</p>
      </CardHeader>
      <CardContent className="space-y-2 text-sm">
        {data.map((e) => {
          const code = currencies?.find((c) => c.id === e.currency_id)?.code ?? '';
          return (
            <div key={e.id} className="flex flex-wrap items-center justify-between gap-2">
              <Link to={`/expenses/${e.id}`} className="underline">
                {e.expense_number} · {e.expense_date} · {e.description}
              </Link>
              <span className="flex flex-wrap items-center gap-2">
                <span className="font-mono">
                  {t('correct.check_recorded')} {code} {formatAmount(e.total)} · {t('correct.check_likely')}{' '}
                  {formatAmount(e.amount)}
                </span>
                <Button asChild size="sm" variant="outline">
                  <Link to={`/expenses/${e.id}?correct=${e.amount}`}>{t('correct.button')}</Link>
                </Button>
                <Button
                  size="sm" variant="ghost" disabled={markChecked.isPending}
                  onClick={() => markChecked.mutate(e.id, { onError: (err) => toast.error(extractErrorMessage(err)) })}
                >
                  {t('correct.check_ok')}
                </Button>
              </span>
            </div>
          );
        })}
      </CardContent>
    </Card>
  );
}
