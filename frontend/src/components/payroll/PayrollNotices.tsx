import { TriangleAlert } from 'lucide-react';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { useI18n } from '@/i18n';
import { formatAmount } from '@/lib/format';
import type { PayrollRunLine } from '@/types/payroll-run';
import { fill, monthName } from './months';

/** What the user should look at before approving, grouped by text. */
export function PayrollNotices({ lines }: { lines: PayrollRunLine[] }) {
  const { t, language } = useI18n();
  const people = new Map<string, string[]>();
  for (const line of lines) {
    for (const notice of line.details?.notices ?? []) {
      const text = fill(t(`payroll.notice_${notice.code}`), {
        months: notice.months.map((m) => monthName(m, language)).join(', '),
        amount: `CHF ${formatAmount(notice.amount ?? 0)}`,
      });
      people.set(text, [...(people.get(text) ?? []), line.employee_name || line.employee_id]);
    }
  }
  if (people.size === 0) return null;

  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="flex items-center gap-2 text-base">
          <TriangleAlert className="h-4 w-4 text-amber-500" /> {t('payroll.notices')}
        </CardTitle>
      </CardHeader>
      <CardContent>
        <ul className="space-y-2 text-sm">
          {[...people].map(([text, names]) => (
            <li key={text}><span className="font-medium">{names.join(', ')}:</span> {text}</li>
          ))}
        </ul>
      </CardContent>
    </Card>
  );
}
