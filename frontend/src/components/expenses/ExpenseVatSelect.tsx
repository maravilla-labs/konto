import { Label } from '@/components/ui/label';
import {
  Select, SelectContent, SelectItem, SelectTrigger, SelectValue,
} from '@/components/ui/select';
import { useVatRates } from '@/hooks/useApi';
import { useI18n } from '@/i18n';

const NONE = 'none';

export function ExpenseVatSelect({ value, onChange }: {
  value: string;
  onChange: (id: string) => void;
}) {
  const { t } = useI18n();
  const { data: vatRates } = useVatRates();
  const rates = (vatRates ?? []).filter((v) => v.is_active || v.id === value);
  const isAcquisition = rates.find((v) => v.id === value)?.vat_category === 'acquisition';

  return (
    <div>
      <Label>{t('expenses.vat_rate')}</Label>
      <Select value={value || NONE} onValueChange={(v) => onChange(v === NONE ? '' : v)}>
        <SelectTrigger><SelectValue /></SelectTrigger>
        <SelectContent>
          <SelectItem value={NONE}>{t('expenses.no_vat')}</SelectItem>
          {rates.map((v) => (
            <SelectItem key={v.id} value={v.id}>
              {v.vat_category === 'acquisition'
                ? `${v.code} – ${t('vat.acquisition_tax')} (${v.rate}%)`
                : `${v.code} (${v.rate}%)`}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      {isAcquisition && (
        <p className="mt-1 text-xs text-muted-foreground">{t('expenses.acquisition_hint')}</p>
      )}
    </div>
  );
}
