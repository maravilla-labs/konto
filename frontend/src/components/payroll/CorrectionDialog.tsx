import { useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { payrollCorrectionsApi, type CorrectionRow } from '@/api/payroll-corrections';
import { useEmployees } from '@/hooks/useApi';
import { useI18n } from '@/i18n';
import { formatAmount } from '@/lib/format';
import type { PayrollRun } from '@/types/payroll-run';
import { CorrectionChanges } from './CorrectionChanges';
import { fill, monthName } from './months';

const FIGURES = ['gross', 'deductions', 'payout'] as const;

function figure(row: CorrectionRow, side: 'old' | 'new' | 'difference', name: (typeof FIGURES)[number]) {
  const amounts = row[side];
  if (name === 'gross') return amounts.gross_salary;
  if (name === 'payout') return amounts.payout_amount;
  return amounts.gross_salary - amounts.net_salary;
}

/** Calculate an approved month again and keep the difference for the next salary. */
export function CorrectionDialog({ runs, onClose }: { runs: PayrollRun[]; onClose: () => void }) {
  const { t, language } = useI18n();
  const qc = useQueryClient();
  const { data: employees } = useEmployees();
  const [runId, setRunId] = useState('');
  const [employeeId, setEmployeeId] = useState('');
  const [salary, setSalary] = useState('');
  const [reason, setReason] = useState('');
  const [today, setToday] = useState<string[]>([]);
  const [confirmed, setConfirmed] = useState<string[]>([]);
  const run = runs.find((r) => r.id === runId);
  const query = run && {
    year: run.period_year,
    month: run.period_month,
    employee_id: employeeId || undefined,
    monthly_salary: employeeId && salary !== '' ? Number(salary) : undefined,
    use_today: employeeId && today.length ? today.join(',') : undefined,
  };
  const { data: rows } = useQuery({
    queryKey: ['payroll-runs', 'correction-preview', query],
    queryFn: () => payrollCorrectionsApi.preview(query!).then((r) => r.data),
    enabled: !!query,
  });
  const confirm = useMutation({
    mutationFn: (row: CorrectionRow) => payrollCorrectionsApi.create({
      ...query!,
      employee_id: row.employee_id,
      payout_difference: row.difference.payout_amount,
      rates_confirmed: confirmed.includes(`${runId}/${row.employee_id}`),
      reason: reason || undefined,
    }),
    onSuccess: () => {
      toast.success(t('correction.done'));
      qc.invalidateQueries({ queryKey: ['payroll-runs'] });
      // Done, unless others who differ are still listed.
      if (employeeId || (shown?.length ?? 0) <= 1) onClose();
    },
    onError: (error: unknown) => {
      // The server's words for a second correction of the same month.
      const open = JSON.stringify((error as { response?: { data?: unknown } }).response?.data ?? '').includes('open correction');
      toast.error(t(open ? 'correction.already_open' : 'correction.failed'));
    },
  });
  const differs = (row: CorrectionRow) => FIGURES.some((name) => figure(row, 'difference', name) !== 0);
  // For one person also without a difference: a value of today may make one.
  const shown = rows?.filter((row) => differs(row) || (employeeId !== '' && row.changes.length > 0));
  const toggle = (list: string[], item: string, on: boolean) => on ? [...list, item] : list.filter((x) => x !== item);

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-h-[85vh] max-w-2xl grid-cols-[minmax(0,1fr)] overflow-y-auto">
        <DialogHeader><DialogTitle>{t('correction.new')}</DialogTitle></DialogHeader>
        <p className="text-xs text-muted-foreground">{t('correction.hint')}</p>
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 [&>div]:min-w-0">
          <div className="space-y-1.5">
            <Label>{t('correction.month')}</Label>
            <select className="h-9 w-full rounded-md border bg-background px-2 text-sm" value={runId} onChange={(e) => { setRunId(e.target.value); setToday([]); }}>
              <option value="">–</option>
              {runs.map((r) => (
                <option key={r.id} value={r.id}>{monthName(r.period_month, language)} {r.period_year}</option>
              ))}
            </select>
          </div>
          <div className="space-y-1.5">
            <Label>{t('correction.employee')}</Label>
            <select
              className="h-9 w-full rounded-md border bg-background px-2 text-sm" value={employeeId}
              onChange={(e) => { setEmployeeId(e.target.value); setSalary(''); setToday([]); }}
            >
              <option value="">{t('correction.everyone')}</option>
              {employees?.map((e) => <option key={e.id} value={e.id}>{e.first_name} {e.last_name}</option>)}
            </select>
          </div>
          {employeeId && (
            <div className="space-y-1.5">
              <Label>{t('correction.salary')}</Label>
              <Input type="number" min={0} step="0.05" value={salary} onChange={(e) => setSalary(e.target.value)} />
            </div>
          )}
          <div className="space-y-1.5">
            <Label>{t('correction.reason')}</Label>
            <Input value={reason} onChange={(e) => setReason(e.target.value)} />
          </div>
        </div>
        {shown?.length === 0 && <p className="text-sm text-muted-foreground">{t('correction.nothing')}</p>}
        {shown?.map((row) => (
          <div key={row.employee_id} className="space-y-2 rounded-lg border p-3 text-sm">
            <p className="font-medium">{row.employee_name}</p>
            <div className="overflow-x-auto">
              <table className="w-full font-mono text-[11px] sm:text-xs [&_td+td]:pl-1 [&_th+th]:pl-1 sm:[&_td+td]:pl-2 sm:[&_th+th]:pl-2">
                <thead>
                  <tr className="text-muted-foreground">
                    <th />
                    <th className="text-right">{t('correction.old')}</th>
                    <th className="text-right">{t('correction.new_value')}</th>
                    <th className="text-right">{t('correction.difference')}</th>
                    {row.payment && (
                      <th className="text-right">
                        {fill(t('correction.settled_with'), { month: `${String(row.payment.month).padStart(2, '0')}/${row.payment.year}` })}
                      </th>
                    )}
                  </tr>
                </thead>
                <tbody>
                  {FIGURES.map((name) => (
                    <tr key={name}>
                      <td className="font-sans">{t(`correction.${name}`)}</td>
                      <td className="text-right">{formatAmount(figure(row, 'old', name))}</td>
                      <td className="text-right">{formatAmount(figure(row, 'new', name))}</td>
                      <td className="text-right">{formatAmount(figure(row, 'difference', name))}</td>
                      {row.payment && (
                        <td className="text-right font-medium">
                          {formatAmount(figure({ ...row, difference: row.payment.amounts }, 'difference', name))}
                        </td>
                      )}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            <ul className="list-disc space-y-1 pl-4 text-xs text-muted-foreground">
              {row.notices.map((notice) => (
                <li key={notice.code}>
                  {fill(t(`payroll.notice_${notice.code}`), {
                    months: notice.months.map((m) => monthName(m, language)).join(', '),
                  })}
                </li>
              ))}
            </ul>
            <CorrectionChanges
              row={row}
              onToday={employeeId ? (group, on) => setToday(toggle(today, group, on)) : undefined}
              confirmed={confirmed.includes(`${runId}/${row.employee_id}`)}
              onConfirmed={(on) => setConfirmed(toggle(confirmed, `${runId}/${row.employee_id}`, on))}
            />
            <Button
              size="sm" onClick={() => confirm.mutate(row)}
              disabled={confirm.isPending || !differs(row) || (!!row.rates_to_confirm && !confirmed.includes(`${runId}/${row.employee_id}`))}
            >
              {t('correction.confirm')}
            </Button>
          </div>
        ))}
      </DialogContent>
    </Dialog>
  );
}
