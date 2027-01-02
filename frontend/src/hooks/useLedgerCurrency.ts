import { useCurrencies } from '@/hooks/useApi';

/** Code of the currency the books are kept in. */
export function useLedgerCurrency(): string {
  const { data } = useCurrencies();
  return data?.find((c) => c.is_primary)?.code ?? '';
}
