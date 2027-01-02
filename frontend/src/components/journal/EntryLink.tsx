import { Link } from 'react-router-dom';
import { useAccess } from '@/hooks/useAccess';
import { useJournalDetail } from '@/hooks/useApi';
import { useI18n } from '@/i18n';

/** A journal entry named by its number, date and description, opening it. */
export function EntryLink({ id, label }: { id: string; label?: string }) {
  const { t } = useI18n();
  const { isEmployee } = useAccess();
  const { data, isError } = useJournalDetail(isEmployee ? undefined : id);
  const entry = data?.entry;
  // The journal is not open to every role; an id would tell them nothing.
  if (isEmployee) return null;
  const name = entry
    ? [
        entry.posting_number ? `${t('entry_link.number')} ${entry.posting_number}` : t('entry_link.draft'),
        entry.date,
        entry.description,
      ].join(' · ')
    : t(isError ? 'entry_link.open' : 'entry_link.loading');
  return (
    <span className="flex min-w-0 flex-wrap items-baseline gap-x-2">
      {label && <span className="text-muted-foreground">{label}</span>}
      <Link to={`/journal/${id}`} title={name} className="max-w-full truncate text-primary underline-offset-2 hover:underline">
        {name}
      </Link>
    </span>
  );
}
