import { useContactVatInfo, useVatRates } from '@/hooks/useApi';

/**
 * The rate a line without its own one gets. The form shows it, so what is saved has to use it too.
 * German books name a rate for customers at home; Swiss books do not.
 */
export function useDefaultVatRate(chosen: string, contactId: string): string {
  const { data: rates } = useVatRates();
  const { data: info } = useContactVatInfo(contactId || undefined);
  const home = info?.resolved_mode === 'normal' ? info.default_vat_rate_id : null;
  const normal = rates?.find(
    (v) => v.is_active && v.vat_category !== 'acquisition' && v.vat_type === 'normal',
  );
  return chosen || home || normal?.id || '';
}
