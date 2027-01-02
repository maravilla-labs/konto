import { EntryLink } from '@/components/journal/EntryLink';
import { Link } from 'react-router-dom';
import { useI18n } from '@/i18n';
import type { BankMatch, BankTransaction } from '@/types/bank-transaction';

function address(match: BankMatch): string | null {
  if (match.kind === 'invoice' && match.target_id) return `/invoices/${match.target_id}`;
  if (match.kind === 'expense' && match.target_id) return `/expenses/${match.target_id}`;
  return match.journal_entry_id ? `/journal/${match.journal_entry_id}` : null;
}

/** Matches from earlier versions have no parts. */
function parts(tx: BankTransaction): BankMatch[] {
  if (tx.matches.length || tx.status !== 'matched') return tx.matches;
  const kind = tx.matched_invoice_id ? 'invoice' : tx.matched_expense_id ? 'expense' : 'entry';
  const target_id = tx.matched_invoice_id ?? tx.matched_expense_id;
  return [{ kind, target_id, amount: tx.amount, journal_entry_id: tx.matched_journal_entry_id }];
}

/** What a transaction is matched with, as links. */
export function MatchedWith({ tx }: { tx: BankTransaction }) {
  const { t } = useI18n();
  return (
    <span className="flex flex-wrap gap-x-2">
      {parts(tx).map((match, i) => {
        const to = address(match);
        const text = t(`bank.type_${match.kind}`);
        // Matched with the books only: name the entry it is.
        if (match.journal_entry_id && to?.startsWith('/journal/')) {
          return <EntryLink key={i} id={match.journal_entry_id} label={text} />;
        }
        return to
          ? <Link key={i} to={to} className="text-primary underline-offset-2 hover:underline">{text}</Link>
          : <span key={i}>{text}</span>;
      })}
    </span>
  );
}
