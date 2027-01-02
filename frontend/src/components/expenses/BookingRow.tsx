import { Checkbox } from '@/components/ui/checkbox';
import { TableCell, TableRow } from '@/components/ui/table';
import { useI18n } from '@/i18n';
import { fill } from '@/lib/bookingChoice';
import { formatAmount } from '@/lib/format';
import type { BookingChoice, UnrecordedBooking } from '@/types/expense-books';

interface Props {
  booking: UnrecordedBooking;
  choice: BookingChoice;
  selected: boolean;
  suppliers: { id: string; name: string }[];
  onSelect: (selected: boolean) => void;
  onChange: (choice: BookingChoice) => void;
}

const control = 'w-full rounded-md border border-input bg-background px-2 py-1 text-sm';

export function BookingRow({ booking: b, choice, selected, suppliers, onSelect, onChange }: Props) {
  const { t } = useI18n();
  const answer = choice.payment_entry_id ?? choice.status ?? '';

  function setAnswer(value: string) {
    const rest = { ...choice, status: undefined, payment_entry_id: undefined };
    if (value === '') onChange(rest);
    else if (value === 'open' || value === 'paid') onChange({ ...rest, status: value });
    else onChange({ ...rest, status: 'paid', payment_entry_id: value });
  }

  return (
    <TableRow>
      <TableCell>
        <Checkbox checked={selected} onCheckedChange={onSelect} aria-label={b.description} />
      </TableCell>
      <TableCell className="whitespace-nowrap">{b.date}</TableCell>
      <TableCell className="min-w-48">
        <div>{b.description}</div>
        {b.reference && <div className="text-xs text-muted-foreground">{b.reference}</div>}
        {b.duplicate_of && (
          <div className="mt-1 text-xs text-destructive">
            <div>{fill(t('books.duplicate'), { number: b.duplicate_of })}</div>
            <label className="mt-1 flex items-center gap-1.5">
              <Checkbox
                checked={!!choice.not_a_duplicate}
                onCheckedChange={(v) => onChange({ ...choice, not_a_duplicate: v })}
              />
              {t('books.duplicate_confirm')}
            </label>
          </div>
        )}
      </TableCell>
      <TableCell className="min-w-44">
        <select
          className={control}
          aria-label={t('books.supplier')}
          value={choice.contact_id ?? ''}
          onChange={(e) => onChange({ ...choice, contact_id: e.target.value || null })}
        >
          <option value="">{t('books.no_supplier')}</option>
          {suppliers.map((s) => <option key={s.id} value={s.id}>{s.name}</option>)}
        </select>
      </TableCell>
      <TableCell>
        <div>{b.category_name ?? t('books.no_category')}</div>
        <div className="text-xs text-muted-foreground">{b.account_number} {b.account_name}</div>
      </TableCell>
      <TableCell className="whitespace-nowrap text-right font-mono">
        <div>{b.currency} {formatAmount(b.total)}</div>
        {Number(b.vat_amount) !== 0 && (
          <div className="text-xs text-muted-foreground">
            {fill(t('books.vat'), { amount: formatAmount(b.vat_amount) })}
          </div>
        )}
      </TableCell>
      <TableCell className="min-w-56">
        {b.payment === 'direct' ? (
          <span>{t('books.paid_by_booking')}</span>
        ) : (
          <select
            className={control}
            aria-label={t('books.payment')}
            value={answer}
            onChange={(e) => setAnswer(e.target.value)}
          >
            <option value="">{t('books.choose')}</option>
            {b.payments.map((p) => (
              <option key={p.entry_id} value={p.entry_id}>
                {fill(t('books.paid_on'), { date: p.date, text: p.description })}
              </option>
            ))}
            <option value="paid">{t('books.paid_no_booking')}</option>
            {b.can_be_open && <option value="open">{t('books.open')}</option>}
          </select>
        )}
      </TableCell>
    </TableRow>
  );
}
