import { formatAmount } from '@/lib/format';
import { useCurrencies } from '@/hooks/useApi';
import { useI18n } from '@/i18n';
import type { CorrectionPreviewData, CorrectionValues } from '@/types/expense-correction';

/** Old and new values, and the journal entries in plain words. */
export function CorrectionPreview({ preview }: { preview: CorrectionPreviewData }) {
  const { t } = useI18n();
  const { data: currencies } = useCurrencies();
  const money = (values: CorrectionValues, amount: string) =>
    `${currencies?.find((c) => c.id === values.currency_id)?.code ?? ''} ${formatAmount(amount)}`;
  const rows: [string, string, string][] = [
    [t('correct.date'), preview.old.expense_date, preview.new.expense_date],
    [t('correct.net'), money(preview.old, preview.old.amount), money(preview.new, preview.new.amount)],
    [t('correct.vat'), money(preview.old, preview.old.vat_amount), money(preview.new, preview.new.vat_amount)],
    [t('correct.total'), money(preview.old, preview.old.total), money(preview.new, preview.new.total)],
    [t('correct.description'), preview.old.description, preview.new.description],
  ];
  const open = Number(preview.open_difference);

  return (
    <div className="space-y-3 text-sm">
      <table className="w-full">
        <thead>
          <tr className="text-left text-muted-foreground">
            <th /><th>{t('correct.old')}</th><th>{t('correct.new')}</th>
          </tr>
        </thead>
        <tbody>
          {rows.map(([label, before, after]) => (
            <tr key={label} className={before === after ? '' : 'font-medium'}>
              <td className="pr-2 text-muted-foreground">{label}</td><td>{before}</td><td>{after}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p>{t('correct.difference')}: <span className="font-mono">{money(preview.new, preview.difference)}</span></p>
      {preview.entries.length === 0 && <p>{t('correct.no_entries')}</p>}
      {preview.entries.map((entry, i) => (
        <div key={i}>
          <p className="font-medium">{t(`correct.entry_${entry.kind}`)} ({entry.date})</p>
          <ul className="text-muted-foreground">
            {entry.lines.map((line, j) => (
              <li key={j}>
                {line.account_number} {line.account_name}: {t(Number(line.debit) ? 'correct.debit' : 'correct.credit')}{' '}
                <span className="font-mono">{formatAmount(Number(line.debit) ? line.debit : line.credit)}</span>
              </li>
            ))}
          </ul>
        </div>
      ))}
      {open !== 0 && (
        <p className="font-medium">
          {t(open > 0 ? 'correct.open_owed' : 'correct.open_claim')} {money(preview.new, String(Math.abs(open)))}
        </p>
      )}
      {preview.filed_corrections.length > 0 && (
        <div>
          <p className="font-medium">{t('correct.filed_title')}</p>
          {preview.filed_corrections.map((c) => (
            <p key={c.period_from}>
              {c.period_from} – {c.period_to}: {t('correct.filed_taxable')} <span className="font-mono">{formatAmount(c.taxable_amount)}</span>,{' '}
              {t('correct.vat')} <span className="font-mono">{formatAmount(c.vat_amount)}</span>
            </p>
          ))}
          <p className="text-muted-foreground">{t('correct.filed_how')}</p>
        </div>
      )}
      {preview.bank_matched && <p>{t('correct.bank_matched')}</p>}
      {preview.warnings.map((w) => (
        <p key={w} className="text-amber-700 dark:text-amber-400">{t(`correct.warning_${w}`)}</p>
      ))}
    </div>
  );
}
