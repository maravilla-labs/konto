import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { useI18n } from '@/i18n';
import type { UpdateCompanySettings } from '@/types/settings';

const FIELDS = ['tax_number', 'register_court', 'registered_seat', 'managing_directors', 'supervisory_chair'] as const;

/** What invoices of a German company have to say about it. */
export function GermanCompanyFields({ form, set }: {
  form: UpdateCompanySettings;
  set: (field: keyof UpdateCompanySettings, value: string) => void;
}) {
  const { t } = useI18n();
  return (
    <>
      {FIELDS.map((field) => (
        <div key={field}>
          <Label>{t(`germany.${field}`)}</Label>
          <Input value={form[field] ?? ''} onChange={(e) => set(field, e.target.value)} />
          <p className="mt-1 text-xs text-muted-foreground">{t(`germany.${field}_hint`)}</p>
        </div>
      ))}
    </>
  );
}
