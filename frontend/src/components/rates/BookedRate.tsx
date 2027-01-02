import { useCurrencyCode } from '@/hooks/useCurrencyCode';
import { useI18n } from '@/i18n';
import { formatAmount } from '@/lib/format';
import { fill } from './text';

/** The rate a document in another currency stands in the books at. */
export function BookedRate({ currencyId, rate, total }: { currencyId?: string | null; rate?: string | null; total: string }) {
  const { t } = useI18n();
  const { base, code, isForeign } = useCurrencyCode();
  if (!rate || !isForeign(currencyId)) return null;
  return (
    <p className="text-sm text-muted-foreground">
      {fill(t('rates.booked'), {
        currency: code(currencyId), base, rate: String(Number(rate)),
        value: formatAmount(Math.round(Number(total) * Number(rate) * 100) / 100),
      })}
    </p>
  );
}
