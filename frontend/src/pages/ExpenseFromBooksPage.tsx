import { useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { ArrowLeft } from 'lucide-react';
import { toast } from 'sonner';
import { extractErrorMessage } from '@/api/client';
import { BookingFilters } from '@/components/expenses/BookingFilters';
import { BookingRow } from '@/components/expenses/BookingRow';
import { Button } from '@/components/ui/button';
import {
  Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle,
} from '@/components/ui/dialog';
import { Pagination } from '@/components/ui/pagination';
import { Skeleton } from '@/components/ui/skeleton';
import { Table, TableBody, TableHead, TableHeader, TableRow } from '@/components/ui/table';
import { useContacts } from '@/hooks/useApi';
import { useAccess } from '@/hooks/useAccess';
import { unrecordedPage, useCreateRecords, usePreviewRecords, useUnrecorded } from '@/hooks/useExpenseBooks';
import { useI18n } from '@/i18n';
import { fill, proposedChoice, undecided } from '@/lib/bookingChoice';
import { formatAmount } from '@/lib/format';
import type { BookingChoice, UnrecordedBooking, UnrecordedFilter } from '@/types/expense-books';

const MOST = 500;

export function ExpenseFromBooksPage() {
  const { t } = useI18n();
  const navigate = useNavigate();
  const { canKeepBooks } = useAccess();
  const [filter, setFilter] = useState<UnrecordedFilter>({ page: 1 });
  const { data, isLoading } = useUnrecorded(filter);
  const contacts = useContacts({ per_page: 500 });
  // What the person changed, and what is selected, survive paging and filtering.
  const [changed, setChanged] = useState<Record<string, BookingChoice>>({});
  const [selected, setSelected] = useState<Map<string, UnrecordedBooking>>(new Map());
  const preview = usePreviewRecords();
  const create = useCreateRecords();

  const suppliers = (contacts.data?.data ?? []).map((c) => ({
    id: c.id,
    name: c.name2 ? `${c.name1} (${c.name2})` : c.name1,
  }));

  /** Suggestions, oldest first, so that one payment is offered only once. */
  function choicesFor(bookings: UnrecordedBooking[]): Map<string, BookingChoice> {
    const taken = new Set(Object.values(changed).flatMap((c) => c.payment_entry_id ?? []));
    return new Map(bookings.map((b) => [b.entry_id, changed[b.entry_id] ?? proposedChoice(b, taken)]));
  }

  const onPage = data?.items ?? [];
  const known = [...selected.values()];
  const choices = choicesFor([...known, ...onPage.filter((b) => !selected.has(b.entry_id))]);
  const chosen = known.map((b) => ({ booking: b, choice: choices.get(b.entry_id)! }));
  const waiting = chosen.filter((c) => undecided(c.booking, c.choice)).length;

  function select(bookings: UnrecordedBooking[], on: boolean) {
    const next = new Map(selected);
    for (const b of bookings) {
      if (on) next.set(b.entry_id, b);
      else next.delete(b.entry_id);
    }
    setSelected(next);
  }

  async function selectAll() {
    const all: UnrecordedBooking[] = [];
    for (let page = 1; all.length < Math.min(data?.total ?? 0, MOST); page += 1) {
      const next = await unrecordedPage({ ...filter, page, per_page: 200 });
      if (next.items.length === 0) break;
      all.push(...next.items);
    }
    // Possible doubles are looked at one by one.
    select(all.filter((b) => !b.duplicate_of).slice(0, MOST), true);
  }

  function ask() {
    preview.mutate(chosen.map((c) => c.choice), { onError: (err) => toast.error(extractErrorMessage(err)) });
  }

  function confirm(total: string) {
    create.mutate(
      { items: chosen.map((c) => c.choice), expected_total: total },
      {
        onSuccess: (made) => {
          toast.success(fill(t(made.created === 1 ? 'books.done_one' : 'books.done'), { count: made.created }));
          setSelected(new Map());
          setChanged({});
          preview.reset();
        },
        onError: (err) => { toast.error(extractErrorMessage(err)); preview.reset(); },
      },
    );
  }

  const plan = preview.data;

  return (
    <div className="space-y-4">
      <div className="flex items-center gap-2">
        <Button variant="ghost" size="sm" onClick={() => navigate('/expenses')} aria-label={t('correct.back')}>
          <ArrowLeft className="h-4 w-4" />
        </Button>
        <h2 className="text-lg font-semibold">{t('books.title')}</h2>
      </div>
      <p className="text-sm text-muted-foreground">{t('books.intro')}</p>

      <BookingFilters filter={filter} data={data} onChange={setFilter} />

      {isLoading ? (
        <Skeleton className="h-64 w-full" />
      ) : onPage.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t('books.empty')}</p>
      ) : (
        <>
          {canKeepBooks && (
            <div className="flex flex-wrap gap-2">
              <Button variant="outline" size="sm" onClick={() => select(onPage.filter((b) => !b.duplicate_of), true)}>
                {t('books.select_page')}
              </Button>
              <Button variant="outline" size="sm" onClick={() => void selectAll()}>
                {fill(t('books.select_all'), { count: Math.min(data?.total ?? 0, MOST) })}
              </Button>
              {selected.size > 0 && (
                <Button variant="ghost" size="sm" onClick={() => setSelected(new Map())}>
                  {t('books.select_none')}
                </Button>
              )}
            </div>
          )}
          <div className="overflow-x-auto rounded-md border">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead />
                  <TableHead>{t('books.date')}</TableHead>
                  <TableHead>{t('books.booking')}</TableHead>
                  <TableHead>{t('books.supplier')}</TableHead>
                  <TableHead>{t('books.category')}</TableHead>
                  <TableHead className="text-right">{t('books.total')}</TableHead>
                  <TableHead>{t('books.payment')}</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {onPage.map((b) => (
                  <BookingRow
                    key={b.entry_id}
                    booking={b}
                    choice={choices.get(b.entry_id)!}
                    selected={selected.has(b.entry_id)}
                    suppliers={suppliers}
                    onSelect={(on) => select([b], on)}
                    onChange={(c) => setChanged((all) => ({ ...all, [b.entry_id]: c }))}
                  />
                ))}
              </TableBody>
            </Table>
          </div>
          <Pagination
            page={data?.page ?? 1}
            totalPages={Math.max(1, Math.ceil((data?.total ?? 0) / (data?.per_page ?? 50)))}
            onPageChange={(page) => setFilter({ ...filter, page })}
          />
        </>
      )}

      {canKeepBooks && selected.size > 0 && (
        <div className="sticky bottom-0 flex flex-wrap items-center gap-3 border-t bg-background py-3">
          <span className="text-sm font-medium">{fill(t(selected.size === 1 ? 'books.selected_one' : 'books.selected'), { count: selected.size })}</span>
          {waiting > 0 && <span className="text-sm text-destructive">{fill(t(waiting === 1 ? 'books.undecided_one' : 'books.undecided'), { count: waiting })}</span>}
          {selected.size > MOST && <span className="text-sm text-destructive">{t('books.too_many')}</span>}
          <Button className="ml-auto" onClick={ask} disabled={waiting > 0 || selected.size > MOST || preview.isPending}>
            {t('books.create')}
          </Button>
        </div>
      )}

      <Dialog open={!!plan} onOpenChange={(open) => !open && preview.reset()}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>{t('books.confirm_title')}</DialogTitle>
            <DialogDescription>
              {plan && fill(t(plan.count === 1 ? 'books.confirm_text_one' : 'books.confirm_text'), { count: plan.count, open: plan.open_count, total: formatAmount(plan.total) })}
            </DialogDescription>
          </DialogHeader>
          {plan && plan.open_count > 0 && <p className="text-sm">{t('books.confirm_open')}</p>}
          <DialogFooter>
            <Button variant="outline" onClick={() => preview.reset()}>{t('correct.back')}</Button>
            <Button onClick={() => plan && confirm(plan.total)} disabled={create.isPending}>
              {plan && fill(t(plan.count === 1 ? 'books.confirm_one' : 'books.confirm'), { count: plan.count })}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
