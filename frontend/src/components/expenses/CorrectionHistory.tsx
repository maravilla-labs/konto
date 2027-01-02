import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { formatAmount } from '@/lib/format';
import { useI18n } from '@/i18n';
import type { CorrectionHistoryData } from '@/types/expense-correction';

export function CorrectionHistory({ history, currency }: { history: CorrectionHistoryData; currency: string }) {
  const { t } = useI18n();
  const open = Number(history.open_difference);
  if (history.entries.length === 0) return null;
  return (
    <Card>
      <CardHeader><CardTitle className="text-base">{t('correct.history')}</CardTitle></CardHeader>
      <CardContent className="space-y-1 text-sm">
        {open !== 0 && (
          <p className="font-medium">
            {t(open > 0 ? 'correct.open_owed' : 'correct.open_claim')} {currency} {formatAmount(Math.abs(open))}
          </p>
        )}
        {history.entries.map((e, i) => (
          <p key={i}>
            {e.at.slice(0, 16)} · {e.user_name ?? '—'} · {t(`correct.kind_${e.kind}`)}
            {e.old_total && e.new_total && ` · ${currency} ${formatAmount(e.old_total)} → ${formatAmount(e.new_total)}`}
          </p>
        ))}
      </CardContent>
    </Card>
  );
}
