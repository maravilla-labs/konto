import { useI18n } from '@/i18n';
import { formatAmount } from '@/lib/format';
import type { BankSuggestion } from '@/types/bank-transaction';

/** What a transaction could be, and why. */
export function SuggestionText({ item }: { item: BankSuggestion }) {
  const { t } = useI18n();
  const about = [item.date, ...item.reasons.map((reason) => t(`bank.reason_${reason}`))].filter(Boolean).join(' · ');
  return (
    <span className="flex min-w-0 flex-1 items-center gap-2 text-left">
      <span className="min-w-0 flex-1">
        <span className="block truncate">{t(`bank.type_${item.target_type}`)}: {item.label}</span>
        <span className="block truncate text-xs text-muted-foreground">{about}</span>
      </span>
      {item.open_amount !== null && (
        <span className="whitespace-nowrap font-mono text-sm">{formatAmount(item.open_amount)} {item.currency}</span>
      )}
    </span>
  );
}
