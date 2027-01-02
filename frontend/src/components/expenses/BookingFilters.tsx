import { Checkbox } from '@/components/ui/checkbox';
import { Label } from '@/components/ui/label';
import { useI18n } from '@/i18n';
import { fill } from '@/lib/bookingChoice';
import type { UnrecordedFilter, UnrecordedPage } from '@/types/expense-books';

interface Props {
  filter: UnrecordedFilter;
  data: UnrecordedPage | undefined;
  onChange: (filter: UnrecordedFilter) => void;
}

const control = 'rounded-md border border-input bg-background px-2 py-1.5 text-sm';

export function BookingFilters({ filter, data, onChange }: Props) {
  const { t } = useI18n();
  const set = (part: UnrecordedFilter) => onChange({ ...filter, ...part, page: 1 });

  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-center gap-4">
        <select
          className={control}
          aria-label={t('books.year')}
          value={filter.year ?? ''}
          onChange={(e) => set({ year: e.target.value ? Number(e.target.value) : undefined })}
        >
          <option value="">{t('books.all_years')}</option>
          {data?.years.map((y) => <option key={y} value={y}>{y}</option>)}
        </select>
        <select
          className={control}
          aria-label={t('books.account')}
          value={filter.account_id ?? ''}
          onChange={(e) => set({ account_id: e.target.value || undefined })}
        >
          <option value="">{t('books.all_accounts')}</option>
          {data?.accounts.map((a) => <option key={a.id} value={a.id}>{a.number} {a.name}</option>)}
        </select>
        <Label className="flex items-center gap-1.5">
          <Checkbox checked={!!filter.salaries} onCheckedChange={(salaries) => set({ salaries })} />
          {t('books.salaries')}
        </Label>
        <Label className="flex items-center gap-1.5">
          <Checkbox checked={!!filter.fees} onCheckedChange={(fees) => set({ fees })} />
          {t('books.fees')}
        </Label>
      </div>
      {data && data.hidden_salaries + data.hidden_fees > 0 && (
        <p className="text-xs text-muted-foreground">
          {fill(t('books.hidden'), { salaries: data.hidden_salaries, fees: data.hidden_fees })}
        </p>
      )}
    </div>
  );
}
