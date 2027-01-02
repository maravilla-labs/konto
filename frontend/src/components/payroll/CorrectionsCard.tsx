import { useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Trash2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { payrollCorrectionsApi } from '@/api/payroll-corrections';
import { useEmployees } from '@/hooks/useApi';
import { useAccess } from '@/hooks/useAccess';
import { useI18n } from '@/i18n';
import { confirmDelete } from '@/lib/confirm';
import { formatAmount } from '@/lib/format';
import type { PayrollRun } from '@/types/payroll-run';
import { CorrectionDialog } from './CorrectionDialog';
import { monthName } from './months';

/** Corrections of approved months, open and paid. */
export function CorrectionsCard({ runs }: { runs: PayrollRun[] }) {
  const { t, language } = useI18n();
  const qc = useQueryClient();
  const isAdmin = useAccess().role === 'admin';
  const { data: employees } = useEmployees();
  const { data: corrections } = useQuery({
    queryKey: ['payroll-runs', 'corrections'],
    queryFn: () => payrollCorrectionsApi.list().then((r) => r.data),
  });
  const [open, setOpen] = useState(false);
  const remove = useMutation({
    mutationFn: (id: string) => payrollCorrectionsApi.delete(id),
    onSuccess: () => qc.invalidateQueries({ queryKey: ['payroll-runs'] }),
  });
  const approved = runs.filter((r) => r.status === 'approved' || r.status === 'paid');
  if (approved.length === 0) return null;

  const name = (id: string) => {
    const found = employees?.find((e) => e.id === id);
    return found ? `${found.first_name} ${found.last_name}` : id;
  };

  async function handleDelete(id: string) {
    if (await confirmDelete(t('correction.delete_confirm'))) remove.mutate(id);
  }

  return (
    <Card>
      <CardHeader className="flex flex-row items-center justify-between gap-2">
        <CardTitle className="text-base">{t('correction.title')}</CardTitle>
        {isAdmin && <Button size="sm" variant="outline" onClick={() => setOpen(true)}>{t('correction.new')}</Button>}
      </CardHeader>
      {!!corrections?.length && (
        <CardContent>
          <ul className="space-y-1 text-sm">
            {corrections.map((c) => (
              <li key={c.id} className="flex flex-wrap items-center justify-between gap-2">
                <span>{name(c.employee_id)}, {monthName(c.month, language)} {c.year}{c.reason ? `: ${c.reason}` : ''}</span>
                <span className="flex items-center gap-3">
                  <span className="font-mono">CHF {formatAmount(c.difference.payout_amount)}</span>
                  <span className="text-muted-foreground">{t(c.settled_run_id ? 'correction.paid' : 'correction.open')}</span>
                  {isAdmin && !c.settled_run_id && (
                    <Button variant="ghost" size="icon" className="h-7 w-7" title={t('correction.delete')} onClick={() => handleDelete(c.id)}>
                      <Trash2 className="h-3.5 w-3.5" />
                    </Button>
                  )}
                </span>
              </li>
            ))}
          </ul>
        </CardContent>
      )}
      {open && <CorrectionDialog runs={approved} onClose={() => setOpen(false)} />}
    </Card>
  );
}
