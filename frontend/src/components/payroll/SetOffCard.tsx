import { failureText } from '@/api/client';
import { useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { payrollDebtsApi } from '@/api/payroll-corrections';
import { useI18n } from '@/i18n';
import { formatAmount } from '@/lib/format';
import type { PayrollRunLine } from '@/types/payroll-run';
import { fill } from './months';
import { usePayrollDebts } from './usePayrollDebts';

/** What employees in this run still owe, to take off their pay. */
export function SetOffCard({ runId, lines }: { runId: string; lines: PayrollRunLine[] }) {
  const { t } = useI18n();
  const qc = useQueryClient();
  const debts = usePayrollDebts();
  const [amounts, setAmounts] = useState<Record<string, string>>({});
  const save = useMutation({
    mutationFn: ({ employeeId, amount }: { employeeId: string; amount: number | null }) =>
      payrollDebtsApi.setOff(runId, employeeId, amount),
    onSuccess: () => qc.invalidateQueries({ queryKey: ['payroll-runs'] }),
    onError: (err) => toast.error(failureText(err, t('debt.failed'))),
  });
  const owing = lines.filter((line) => debts.has(line.employee_id));
  if (owing.length === 0) return null;

  return (
    <Card>
      <CardHeader className="pb-2"><CardTitle className="text-base">{t('debt.title')}</CardTitle></CardHeader>
      <CardContent className="space-y-3 text-sm">
        {owing.map((line) => {
          const owed = debts.get(line.employee_id) ?? 0;
          const taken = line.details?.set_off ?? 0;
          // In full, as far as the pay reaches.
          const most = Math.max(0, Math.min(owed, Math.round((line.payout_amount + taken) * 100) / 100));
          const value = amounts[line.employee_id] ?? String(most);
          return (
            <div key={line.employee_id} className="flex flex-wrap items-center gap-2">
              <span className="grow">
                {fill(t('debt.owes'), { name: line.employee_name || line.employee_id, amount: `CHF ${formatAmount(owed)}` })}
                {taken > 0 && <span className="block text-xs text-muted-foreground">{fill(t('debt.taken'), { amount: `CHF ${formatAmount(taken)}` })}</span>}
              </span>
              <Input
                type="number" step="0.05" min={0} max={most} className="h-8 w-32" value={value}
                onChange={(e) => setAmounts({ ...amounts, [line.employee_id]: e.target.value })}
              />
              <Button size="sm" disabled={save.isPending || most === 0} onClick={() => save.mutate({ employeeId: line.employee_id, amount: Number(value) })}>
                {t('debt.set_off')}
              </Button>
              {taken > 0 && (
                <Button size="sm" variant="ghost" disabled={save.isPending} onClick={() => save.mutate({ employeeId: line.employee_id, amount: null })}>
                  {t('debt.remove')}
                </Button>
              )}
            </div>
          );
        })}
        <p className="text-xs text-muted-foreground">{t('debt.hint')}</p>
      </CardContent>
    </Card>
  );
}
