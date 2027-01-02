import { Button } from '@/components/ui/button';
import { useI18n } from '@/i18n';

interface Rate {
  id: string;
  code: string;
  vat_category: string;
  is_active: boolean;
}

interface Props {
  vatMode?: string;
  rates: Rate[];
  /** The codes in use: of the lines, or the invoice's default. */
  used: string[];
  onUse: (from: string[], to: string) => void;
}

/** An export code on an invoice abroad: services belong in box 221 instead. Only offers. */
export function AbroadCodeHint({ vatMode, rates, used, onUse }: Props) {
  const { t } = useI18n();
  const abroad = rates.find((r) => r.is_active && r.vat_category === 'zero_abroad');
  const exports = rates.filter((r) => r.vat_category === 'zero_export' && used.includes(r.id)).map((r) => r.id);
  if (vatMode !== 'export_exempt' || !abroad || exports.length === 0) return null;
  return (
    <div className="flex flex-wrap items-center gap-2 text-sm text-amber-700 dark:text-amber-400">
      <span>{t('invoice_form.services_abroad_hint')}</span>
      <Button type="button" variant="outline" size="sm" onClick={() => onUse(exports, abroad.id)}>
        {t('invoice_form.services_abroad_use')} {abroad.code}
      </Button>
    </div>
  );
}
