import { formatAmount } from '@/lib/format';

export function BankAmount({ amount, currency }: { amount: string; currency?: string }) {
  return (
    <span className={`whitespace-nowrap font-mono ${parseFloat(amount) >= 0 ? 'text-green-600' : 'text-red-600'}`}>
      {formatAmount(amount)} {currency}
    </span>
  );
}
