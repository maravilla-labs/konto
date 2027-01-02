import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Switch } from '@/components/ui/switch';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { useI18n } from '@/i18n';
import type { UpdatePayrollSettings } from '@/types/payroll-settings';
import { monthName } from './months';

interface Props {
  form: UpdatePayrollSettings;
  onChange: (form: UpdatePayrollSettings) => void;
}

const MONTHS = Array.from({ length: 12 }, (_, i) => i + 1);

/** How part months and the 13th salary are paid. */
export function PayrollRulesCard({ form, onChange }: Props) {
  const { t, language } = useI18n();
  const payment = form.thirteenth_payment ?? '';

  function pick(field: string, value: string): UpdatePayrollSettings {
    const next = { ...form, [field]: value };
    const inOrder = (next.thirteenth_first_month ?? 6) < (next.thirteenth_month ?? 12);
    return value === 'halves' && !inOrder ? { ...next, thirteenth_first_month: 6, thirteenth_month: 12 } : next;
  }

  const choice = (
    field: 'part_month_method' | 'bvg_part_month' | 'thirteenth_payment',
    label: string,
    options: [string, string][],
    placeholder?: string,
  ) => (
    <div>
      <Label>{t(label)}</Label>
      <Select value={form[field] ?? ''} onValueChange={(v) => onChange(pick(field, v))}>
        <SelectTrigger><SelectValue placeholder={placeholder} /></SelectTrigger>
        <SelectContent>
          {options.map(([value, text]) => <SelectItem key={value} value={value}>{t(text)}</SelectItem>)}
        </SelectContent>
      </Select>
    </div>
  );

  const month = (field: 'thirteenth_month' | 'thirteenth_first_month', label: string, from: number, to: number) => (
    <div>
      <Label>{t(label)}</Label>
      <Select value={String(form[field] ?? '')} onValueChange={(v) => onChange({ ...form, [field]: Number(v) })}>
        <SelectTrigger><SelectValue /></SelectTrigger>
        <SelectContent>
          {MONTHS.filter((m) => m >= from && m <= to).map((m) => (
            <SelectItem key={m} value={String(m)}>{monthName(m, language)}</SelectItem>
          ))}
        </SelectContent>
      </Select>
    </div>
  );

  return (
    <>
      <Card>
        <CardHeader><CardTitle className="text-base">{t('payroll_settings.section_thirteenth')}</CardTitle></CardHeader>
        <CardContent className="space-y-3">
          <div className="grid gap-4 sm:grid-cols-3">
            {choice('thirteenth_payment', 'payroll_settings.thirteenth_payment', [
              ['once', 'payroll_settings.thirteenth_once'],
              ['halves', 'payroll_settings.thirteenth_halves'],
              ['monthly', 'payroll_settings.thirteenth_monthly'],
              ['off', 'payroll_settings.thirteenth_off'],
            ], t('payroll_settings.thirteenth_choose'))}
            {payment === 'halves' &&
              month('thirteenth_first_month', 'payroll_settings.thirteenth_first_month', 1, (form.thirteenth_month ?? 12) - 1)}
            {payment === 'halves' &&
              month('thirteenth_month', 'payroll_settings.thirteenth_second_month', (form.thirteenth_first_month ?? 6) + 1, 12)}
            {payment === 'once' && month('thirteenth_month', 'payroll_settings.thirteenth_month', 1, 12)}
          </div>
          <p className="text-xs text-muted-foreground">
            {t(payment ? 'payroll_settings.thirteenth_hint' : 'payroll_settings.thirteenth_undecided')}
          </p>
          {(payment === 'once' || payment === 'halves' || form.thirteenth_accrual) && (
            <div className="flex items-start gap-3 border-t pt-3">
              <Switch
                id="thirteenth-accrual" checked={form.thirteenth_accrual ?? false}
                onCheckedChange={(on) => onChange({ ...form, thirteenth_accrual: on })}
              />
              <div>
                <Label htmlFor="thirteenth-accrual">{t('payroll_settings.thirteenth_accrual')}</Label>
                <p className="text-xs text-muted-foreground">{t('payroll_settings.thirteenth_accrual_hint')}</p>
              </div>
            </div>
          )}
        </CardContent>
      </Card>

      <Card>
        <CardHeader><CardTitle className="text-base">{t('payroll_settings.section_part_months')}</CardTitle></CardHeader>
        <CardContent>
          <div className="grid gap-4 sm:grid-cols-2">
            <div>
              {choice('part_month_method', 'payroll_settings.part_month_method', [
                ['days_30', 'payroll_settings.part_days_30'],
                ['calendar_days', 'payroll_settings.part_calendar_days'],
                ['working_days', 'payroll_settings.part_working_days'],
              ])}
              <p className="mt-1 text-xs text-muted-foreground">{t('payroll_settings.part_month_hint')}</p>
            </div>
            <div>
              {choice('bvg_part_month', 'payroll_settings.bvg_part_month', [
                ['days', 'payroll_settings.bvg_days'],
                ['larger_part', 'payroll_settings.bvg_larger_part'],
              ])}
              <p className="mt-1 text-xs text-muted-foreground">{t('payroll_settings.bvg_part_month_hint')}</p>
            </div>
          </div>
        </CardContent>
      </Card>
    </>
  );
}

/** Free of AHV/IV/EO after the reference age. */
export function AllowanceField({ form, onChange }: Props) {
  const { t } = useI18n();
  return (
    <div>
      <Label>{t('payroll_settings.ahv_allowance')}</Label>
      <Input
        type="number" step="1" min={0} value={form.ahv_allowance_year ?? ''}
        onChange={(e) => onChange({ ...form, ahv_allowance_year: parseFloat(e.target.value) || 0 })}
      />
    </div>
  );
}
