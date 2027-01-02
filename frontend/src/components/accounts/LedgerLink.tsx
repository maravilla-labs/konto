import { Link } from 'react-router-dom';
import { ledgerPath } from '@/lib/ledger-link';
import { cn } from '@/lib/utils';

/** An account's number or name that opens its ledger for a period. */
export function LedgerLink({ accountId, from, to, className, children }: {
  accountId: string;
  from?: string;
  to?: string;
  className?: string;
  children: React.ReactNode;
}) {
  return (
    <Link to={ledgerPath(accountId, { from, to })} className={cn('hover:text-primary hover:underline', className)}>
      {children}
    </Link>
  );
}
