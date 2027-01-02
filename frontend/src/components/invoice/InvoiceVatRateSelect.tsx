import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { useContactVatInfo, useVatRates } from '@/hooks/useApi';
import { useI18n } from '@/i18n';

interface Props {
  contactId: string;
  /** Empty: the usual rate for this customer. */
  value: string;
  onChange: (id: string) => void;
}

/** The VAT rate of all lines of an invoice made from logged time. */
export function InvoiceVatRateSelect({ contactId, value, onChange }: Props) {
  const { t } = useI18n();
  const { data: rates } = useVatRates();
  const { data: info } = useContactVatInfo(contactId || undefined);
  const choices = (rates ?? []).filter(
    (r) => r.is_active && r.vat_type === 'output' && r.vat_category !== 'acquisition',
  );
  return (
    <div>
      <Label>{t('invoice_form.vat_rate', 'VAT')}</Label>
      <Select value={value || info?.sales_vat_rate_id || ''} onValueChange={onChange}>
        <SelectTrigger aria-label={t('invoice_form.vat_rate', 'VAT')}>
          <SelectValue placeholder={t('expenses.no_vat', 'No VAT')} />
        </SelectTrigger>
        <SelectContent>
          {choices.map((r) => (
            <SelectItem key={r.id} value={r.id}>{r.code} — {r.name}</SelectItem>
          ))}
        </SelectContent>
      </Select>
    </div>
  );
}
