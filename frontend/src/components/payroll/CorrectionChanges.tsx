import type { CorrectionChange, CorrectionRow } from '@/api/payroll-corrections';
import { useI18n } from '@/i18n';

interface Props {
  row: CorrectionRow;
  /** Set when the values of today can be chosen, for one person at a time. */
  onToday?: (group: CorrectionChange['code'], use: boolean) => void;
  confirmed: boolean;
  onConfirmed: (confirmed: boolean) => void;
}

/** What differs from how the month was calculated, and the rates to confirm. */
export function CorrectionChanges({ row, onToday, confirmed, onConfirmed }: Props) {
  const { t } = useI18n();
  const value = (text: string) => (text === 'yes' || text === 'no' ? t(`correction.${text}`) : text);
  const groups = [...new Set(row.changes.map((change) => change.code))];
  return (
    <>
      {groups.length > 0 && (
        <div className="space-y-2 text-xs">
          <p className="font-medium">{t('correction.changed')}</p>
          {groups.map((group) => {
            const changes = row.changes.filter((change) => change.code === group);
            return (
              <div key={group} className="space-y-0.5 break-words">
                {changes.map((change) => (
                  <p key={change.field ?? group}>
                    <span className="text-muted-foreground">{t(`correction.field_${change.field ?? group}`)}: </span>
                    {value(change.then)} → {value(change.now)}
                  </p>
                ))}
                {group === 'days' || group === 'earlier_months' ? (
                  <p className="text-muted-foreground">{t(`correction.${group}_applied`)}</p>
                ) : onToday ? (
                  <label className="flex items-start gap-2">
                    <input type="checkbox" checked={changes[0].applied} onChange={(e) => onToday(group, e.target.checked)} />
                    {t('correction.use_today')}
                  </label>
                ) : (
                  <p className="text-muted-foreground">{t('correction.choose_person')}</p>
                )}
              </div>
            );
          })}
        </div>
      )}
      {row.rates_to_confirm && (
        <div className="space-y-1 rounded-md border border-amber-500/50 p-2 text-xs">
          <p>{t('correction.rates_unknown')}</p>
          <p className="break-words font-mono">{row.rates_to_confirm}</p>
          <label className="flex items-start gap-2">
            <input type="checkbox" checked={confirmed} onChange={(e) => onConfirmed(e.target.checked)} />
            {t('correction.rates_confirm')}
          </label>
        </div>
      )}
    </>
  );
}
