import { useQuery } from '@tanstack/react-query';
import { exchangeRatesApi } from '@/api/exchange-rates';
import { useI18n } from '@/i18n';
import { fill, sourceLabel } from './text';

/** The rate a draft in another currency would be booked at. */
export function RatePreview({ currencyId, date }: { currencyId: string; date: string }) {
  const { t } = useI18n();
  const { data } = useQuery({
    queryKey: ['rate-for-date', currencyId, date],
    queryFn: () => exchangeRatesApi.forDate(currencyId, date).then((r) => r.data),
    enabled: Boolean(currencyId && date),
  });
  if (!data?.needed) return null;
  const words = { currency: data.currency ?? '', base: data.base_currency ?? '', date };

  return (
    <div className="rounded-md border px-3 py-2 text-sm text-muted-foreground">
      {data.rate && data.source && data.rate_date
        ? `${fill(t('rates.rate'), words)}: ${Number(data.rate)} (${fill(t('rates.from'), {
          source: sourceLabel(t, data.source), date: data.rate_date,
        })})`
        : fill(t('rates.missing_later'), words)}
    </div>
  );
}
