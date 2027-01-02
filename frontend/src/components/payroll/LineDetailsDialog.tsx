import { failureText } from '@/api/client';
import { useState } from 'react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { useSetThirteenth } from '@/hooks/useApi';
import { useI18n } from '@/i18n';
import { formatAmount } from '@/lib/format';
import type { InsuredSalary, PayrollLineDetails, PayrollRunLine } from '@/types/payroll-run';
import { fill, monthName } from './months';

interface Props {
  line: PayrollRunLine;
  details: PayrollLineDetails;
  /** The 13th salary can be set by hand until the run is approved. */
  canChange: boolean;
  onClose: () => void;
}

/** How the figures of one employee came about. */
export function LineDetailsDialog({ line, details: d, canChange, onClose }: Props) {
  const { t, language } = useI18n();
  const thirteenth = d.thirteenth;
  const after = d.after_reference_age;
  const text = (key: string, values: Record<string, string | number>) => fill(t(`payroll.${key}`), values);

  const limit = (insured: InsuredSalary) =>
    insured.salary > 0 && text(d.ceilings_for_year ? 'how_limit_year' : 'how_limit', {
      limit: formatAmount(insured.limit), days: insured.days,
    });

  const origin = thirteenth && [
    thirteenth.previous_year && t('payroll.how_thirteenth_previous'),
    thirteenth.fixed && !thirteenth.previous_year && text('how_thirteenth_fixed', { amount: formatAmount(thirteenth.calculated) }),
    !thirteenth.fixed && text(
      thirteenth.from_month === thirteenth.to_month ? 'how_thirteenth_month' : 'how_thirteenth_months',
      {
        amount: formatAmount(thirteenth.salaries),
        from: monthName(thirteenth.from_month, language),
        to: monthName(thirteenth.to_month, language),
      },
    ),
    !thirteenth.fixed && thirteenth.already_paid !== 0 &&
      text('how_thirteenth_paid', { amount: formatAmount(thirteenth.already_paid) }),
  ].filter(Boolean).join(', ');

  const allowance = after && (after.waived
    ? t('payroll.how_waived')
    : text('how_allowance', { salary: formatAmount(line.gross_salary), allowance: formatAmount(after.allowance) }));

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-h-[85vh] max-w-xl overflow-y-auto">
        <DialogHeader>
          <DialogTitle>{t('payroll.how')}: {line.employee_name || line.employee_id}</DialogTitle>
        </DialogHeader>
        <dl className="divide-y text-sm">
          <Row label={t('payroll.how_base')} amount={d.base_salary}>
            {d.paid_days !== d.month_days &&
              text('how_days', { days: d.paid_days, of: d.month_days, amount: formatAmount(d.monthly_salary) })}
          </Row>
          {thirteenth && (
            <Row label={t('payroll.how_thirteenth')} amount={thirteenth.amount}>{origin}</Row>
          )}
          <Row label={t('payroll.how_ahv')} amount={d.ahv_basis}>{allowance}</Row>
          <Row label={t('payroll.how_alv')} amount={d.alv.basis}>{limit(d.alv)}</Row>
          <Row label={t('payroll.how_uvg')} amount={d.uvg.basis}>{limit(d.uvg)}</Row>
          <Row label={t('payroll.how_bvg')} amount={d.bvg_salary}>
            {d.bvg_salary > 0 && text('how_bvg_rate', { rate: d.bvg_rate, days: d.insured_days })}
          </Row>
          {d.withholding_basis > 0 && (
            <Row label={t('payroll.how_withholding')} amount={d.withholding_basis}>
              {line.child_allowance > 0 && t('payroll.how_withholding_basis')}
            </Row>
          )}
        </dl>
        {canChange && <ThirteenthByHand line={line} details={d} onDone={onClose} />}
      </DialogContent>
    </Dialog>
  );
}

function Row({ label, amount, children }: { label: string; amount: number; children?: React.ReactNode }) {
  return (
    <div className="flex items-start justify-between gap-4 py-2">
      <div>
        <dt>{label}</dt>
        {children && <dd className="text-xs text-muted-foreground">{children}</dd>}
      </div>
      <dd className="font-mono">{formatAmount(amount)}</dd>
    </div>
  );
}

function ThirteenthByHand({ line, details, onDone }: {
  line: PayrollRunLine;
  details: PayrollLineDetails;
  onDone: () => void;
}) {
  const { t } = useI18n();
  const change = useSetThirteenth();
  const [amount, setAmount] = useState(String(details.thirteenth?.amount ?? 0));
  const [previousYear, setPreviousYear] = useState(details.thirteenth?.previous_year ?? false);
  const value = parseFloat(amount);

  function save(next: number | null) {
    change.mutate({ runId: line.payroll_run_id, employeeId: line.employee_id, amount: next, previousYear }, {
      onSuccess: () => { toast.success(t('payroll.thirteenth_saved')); onDone(); },
      onError: (err) => toast.error(failureText(err, t('payroll.thirteenth_failed'))),
    });
  }

  return (
    <div className="space-y-2 rounded-lg border p-4">
      <Label htmlFor="thirteenth-amount">{t('payroll.thirteenth_amount')}</Label>
      <Input
        id="thirteenth-amount" type="number" step="0.01" min={0} value={amount}
        onChange={(e) => setAmount(e.target.value)}
      />
      <label className="flex items-center gap-2 text-sm">
        <Checkbox checked={previousYear} onCheckedChange={(on) => setPreviousYear(on === true)} />
        {t('payroll.thirteenth_previous_year')}
      </label>
      <div className="flex flex-wrap gap-2">
        <Button size="sm" onClick={() => save(value)} disabled={change.isPending || !(value >= 0)}>
          {t('payroll.thirteenth_set')}
        </Button>
        {details.thirteenth?.fixed && (
          <Button size="sm" variant="outline" onClick={() => save(null)} disabled={change.isPending}>
            {t('payroll.thirteenth_auto')}
          </Button>
        )}
      </div>
    </div>
  );
}
