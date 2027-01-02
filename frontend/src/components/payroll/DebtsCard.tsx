import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { useEmployees } from '@/hooks/useApi';
import { useI18n } from '@/i18n';
import { formatAmount } from '@/lib/format';
import { fill } from './months';
import { RepaymentDialog } from './RepaymentDialog';
import { usePayrollDebts } from './usePayrollDebts';

/** Everything employees still owe, with the way to record money that arrived. */
export function DebtsCard() {
  const { t } = useI18n();
  const debts = usePayrollDebts();
  const { data: employees } = useEmployees();
  const [paying, setPaying] = useState<{ id: string; name: string; owed: number } | null>(null);
  if (debts.size === 0) return null;

  return (
    <Card>
      <CardHeader className="pb-2"><CardTitle className="text-base">{t('debt.title')}</CardTitle></CardHeader>
      <CardContent className="space-y-3 text-sm">
        {[...debts].map(([id, owed]) => {
          const employee = employees?.find((e) => e.id === id);
          const name = employee ? `${employee.first_name} ${employee.last_name}` : id;
          return (
            <div key={id} className="flex flex-wrap items-center justify-between gap-2">
              <span>{fill(t('debt.owes'), { name, amount: `CHF ${formatAmount(owed)}` })}</span>
              <Button size="sm" variant="outline" onClick={() => setPaying({ id, name, owed })}>{t('debt.paid_back')}</Button>
            </div>
          );
        })}
        <p className="text-xs text-muted-foreground">{t('debt.paid_back_hint')}</p>
      </CardContent>
      {paying && <RepaymentDialog {...paying} onClose={() => setPaying(null)} />}
    </Card>
  );
}
