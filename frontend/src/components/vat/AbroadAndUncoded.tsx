import { Link } from 'react-router-dom';
import { Card, CardContent } from '@/components/ui/card';
import { formatAmount } from '@/lib/format';
import { useI18n } from '@/i18n';
import type { VatReportResponse } from '@/types/report';

/** Boxes 220 and 221, and the revenue no box gets because it has no VAT code. */
export function AbroadAndUncoded({ report }: { report: VatReportResponse }) {
  const { t } = useI18n();
  const boxes = [
    ['vat.box_220', report.supplies_to_foreign],
    ['vat.box_221', report.supplies_abroad],
  ].filter(([, amount]) => parseFloat(amount) !== 0);
  return (
    <>
      {boxes.length > 0 && (
        <Card>
          <CardContent className="space-y-1 p-4 text-sm">
            {boxes.map(([key, amount]) => (
              <div key={key} className="flex justify-between gap-4">
                <span>{t(key)}</span>
                <span className="font-mono">{formatAmount(amount)}</span>
              </div>
            ))}
          </CardContent>
        </Card>
      )}
      {report.without_code.length > 0 && (
        <Card className="border-amber-500">
          <CardContent className="space-y-2 p-4 text-sm">
            <p role="alert" className="font-medium text-amber-700 dark:text-amber-400">{t('vat.without_code')}</p>
            {report.without_code.map((b) => (
              <div key={b.entry_id} className="flex justify-between gap-4">
                <Link to={`/journal/${b.entry_id}`} className="min-w-0 truncate underline">
                  {b.date} {b.description}
                </Link>
                <span className="font-mono">{formatAmount(b.amount)}</span>
              </div>
            ))}
          </CardContent>
        </Card>
      )}
    </>
  );
}
