import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { useI18n } from '@/i18n';
import { isGermanCompany } from '@/lib/books';
import type { InvoiceFormData } from './InvoiceFormTypes';

/** When the work was done, which a German invoice has to say. */
export function DeliveryDateFields({ form, setForm }: {
  form: InvoiceFormData;
  setForm: (form: InvoiceFormData) => void;
}) {
  const { t } = useI18n();
  if (!isGermanCompany()) return null;
  return (
    <>
      {(['service_date', 'service_date_end'] as const).map((field) => (
        <div key={field}>
          <Label>{t(field === 'service_date' ? 'germany.delivery_date' : 'germany.delivery_end')}</Label>
          <Input type="date" value={form[field]} onChange={(e) => setForm({ ...form, [field]: e.target.value })} />
        </div>
      ))}
    </>
  );
}
