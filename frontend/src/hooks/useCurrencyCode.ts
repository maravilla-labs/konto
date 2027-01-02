import { useCurrencies } from './useApi';

/** The code of a document's currency; without one it is in the books currency. */
export function useCurrencyCode() {
  const { data } = useCurrencies();
  const base = data?.find((c) => c.is_primary);
  return {
    base: base?.code ?? '',
    code: (id?: string | null) => (id ? data?.find((c) => c.id === id)?.code : base?.code) ?? '',
    isForeign: (id?: string | null) => Boolean(id && base && id !== base.id),
  };
}
