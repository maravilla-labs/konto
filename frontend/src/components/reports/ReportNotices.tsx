import { useState } from 'react';
import { Link } from 'react-router-dom';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import { AlertTriangle, Info } from 'lucide-react';
import { failureText } from '@/api/client';
import { reportNoticesApi, type ReportNoticesData } from '@/api/report-notices';
import { Button } from '@/components/ui/button';
import { Card, CardContent } from '@/components/ui/card';
import { useAccess } from '@/hooks/useAccess';
import { useI18n } from '@/i18n';
import { formatAmount } from '@/lib/format';

function fill(text: string, values: Record<string, string | number>) {
  return Object.entries(values).reduce((t, [key, value]) => t.replace(`{${key}}`, String(value)), text);
}

/** What to know before relying on a report. Shows nothing when all is well. */
export function ReportNotices({ only }: { only?: 'overlaps' }) {
  const { data } = useQuery({
    queryKey: ['report-notices'],
    queryFn: () => reportNoticesApi.get().then((r) => r.data),
  });
  if (!data) return null;
  return (
    <>
      <Overlaps data={data} />
      {only !== 'overlaps' && data.openings.bookings.length > 0 && <Openings data={data} />}
    </>
  );
}

function Overlaps({ data }: { data: ReportNoticesData }) {
  const { t } = useI18n();
  if (data.overlaps.length === 0) return null;
  return (
    <Card className="border-amber-300 bg-amber-50 dark:bg-amber-950/30">
      <CardContent className="flex gap-3 p-4 text-sm">
        <AlertTriangle className="h-4 w-4 shrink-0 text-amber-600" />
        <div className="space-y-1">
          <p className="font-medium">{t('notices.overlap_title')}</p>
          {data.overlaps.map((o) => (
            <p key={`${o.first}-${o.second}`}>{fill(t('notices.overlap'), o)}</p>
          ))}
        </div>
      </CardContent>
    </Card>
  );
}

function Openings({ data }: { data: ReportNoticesData }) {
  const { t } = useI18n();
  const { canKeepBooks } = useAccess();
  const [open, setOpen] = useState(false);
  const client = useQueryClient();
  const decide = useMutation({
    mutationFn: (v: { id: string; counted: boolean | null }) => reportNoticesApi.decide(v.id, v.counted),
    onSuccess: () => client.invalidateQueries(),
    onError: (err) => toast.error(failureText(err, t('notices.failed'))),
  });
  const { bookings, differences } = data.openings;
  const counted = bookings.filter((b) => b.counted).length;

  return (
    <Card className={differences.length > 0 ? 'border-amber-300' : undefined}>
      <CardContent className="space-y-3 p-4 text-sm">
        <div className="flex gap-3">
          <Info className="h-4 w-4 shrink-0 text-muted-foreground" />
          <div className="space-y-1">
            <p className="font-medium">{t('notices.openings_title')}</p>
            <p className="text-muted-foreground">{t('notices.openings_hint')}</p>
            <p>{fill(t('notices.left_out'), { count: bookings.length - counted, counted })}</p>
          </div>
        </div>
        {differences.length > 0 && (
          <div className="space-y-1">
            <p className="font-medium">{t('notices.differences')}</p>
            <p className="text-muted-foreground">{t('notices.differences_hint')}</p>
            <div className="max-h-56 overflow-auto">
              <table className="w-full">
                <thead className="text-left text-xs text-muted-foreground">
                  <tr>
                    <th /><th />
                    <th className="text-right">{t('notices.opening')}</th>
                    <th className="text-right">{t('notices.carried')}</th>
                  </tr>
                </thead>
                <tbody>
                  {differences.map((d) => (
                    <tr key={`${d.date}-${d.account_id}`} className="border-t">
                      <td className="font-mono">{d.date}</td>
                      <td>{d.account_number} {d.account_name}</td>
                      <td className="text-right font-mono">{formatAmount(d.opening)}</td>
                      <td className="text-right font-mono">{formatAmount(d.carried)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        )}
        <Button variant="outline" size="sm" onClick={() => setOpen(!open)} aria-expanded={open}>
          {open ? t('notices.hide') : t('notices.show')}
        </Button>
        {open && (
          <div className="max-h-96 overflow-auto">
            <table className="w-full">
              <tbody>
                {bookings.map((b) => (
                  <tr key={b.entry_id} className="border-t">
                    <td className="font-mono">{b.date}</td>
                    <td>
                      <Link to={`/journal/${b.entry_id}`} className="hover:underline">
                        {b.account_number} {b.account_name}
                      </Link>
                    </td>
                    <td className="text-right font-mono">{formatAmount(b.amount)}</td>
                    <td className="px-2">{b.counted ? t('notices.is_counted') : t('notices.is_left_out')}</td>
                    {canKeepBooks && (
                      <td className="text-right">
                        <Button
                          variant="ghost"
                          size="sm"
                          disabled={decide.isPending}
                          onClick={() => decide.mutate({ id: b.entry_id, counted: b.decided ? null : !b.counted })}
                        >
                          {b.decided ? t('notices.automatic') : b.counted ? t('notices.leave_out') : t('notices.count')}
                        </Button>
                      </td>
                    )}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </CardContent>
    </Card>
  );
}
