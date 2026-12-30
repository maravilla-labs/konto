import { useI18n } from '@/i18n';
import { useBankStatus } from '@/hooks/useBankingApi';
import { formatAmount } from '@/lib/format';

/** Balance at the bank next to the balance in the ledger. */
export function BankStatusBar({ bankAccountId }: { bankAccountId: string }) {
  const { t } = useI18n();
  const status = useBankStatus().data?.find((s) => s.bank_account_id === bankAccountId);
  if (!status || (status.bank_balance === null && status.ledger_balance === null)) return null;
  const figures = [
    ['bank.bank_balance', status.bank_balance],
    ['bank.ledger_balance', status.ledger_balance],
    ['bank.difference', status.difference],
  ] as const;
  return (
    <div className="flex flex-wrap gap-x-8 gap-y-2 rounded-lg border p-3 text-sm">
      {figures.filter(([, value]) => value !== null).map(([label, value]) => (
        <div key={label}>
          <p className="text-xs text-muted-foreground">{t(label)}</p>
          <p className="font-mono">{formatAmount(value ?? 0)} {status.currency}</p>
        </div>
      ))}
      {status.as_of && <p className="self-end text-xs text-muted-foreground">{status.as_of}</p>}
    </div>
  );
}
