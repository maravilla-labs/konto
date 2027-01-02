import { useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import client, { extractErrorMessage } from '@/api/client';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { useAccess } from '@/hooks/useAccess';
import { isoDate } from '@/lib/date';
import { formatAmount } from '@/lib/format';
import { useI18n } from '@/i18n';

export interface PriorCorrection {
  period_from: string;
  period_to: string;
  kind: string;
  vat_code: string;
  rate: string;
  taxable_amount: string;
  vat_amount: string;
}

interface Filed {
  id: string;
  from_date: string;
  to_date: string;
  filed_on: string;
}

/** Whether the return of the chosen period was handed in: a person says so. */
export function FiledMark({ from, to }: { from: string; to: string }) {
  const { t } = useI18n();
  const { canKeepBooks } = useAccess();
  const qc = useQueryClient();
  const [date, setDate] = useState(isoDate());
  const { data } = useQuery({
    queryKey: ['vat-returns'],
    queryFn: () => client.get<Filed[]>('/vat-returns').then((r) => r.data),
  });
  const change = useMutation({
    mutationFn: (id: string | null) =>
      id
        ? client.delete(`/vat-returns/${id}`)
        : client.post('/vat-returns', { from_date: from, to_date: to, filed_on: date }),
    onError: (err) => toast.error(extractErrorMessage(err)),
    onSettled: () => qc.invalidateQueries({ queryKey: ['vat-returns'] }),
  });
  if (!data || !from || !to) return null;
  const filed = data.find((r) => r.from_date <= to && from <= r.to_date);

  return (
    <Card>
      <CardContent className="flex flex-wrap items-center gap-2 p-4 text-sm">
        {filed ? (
          <>
            <span>
              {filed.from_date} – {filed.to_date}: {t('correct.filed_on')} {filed.filed_on}
            </span>
            {canKeepBooks && (
              <Button size="sm" variant="ghost" disabled={change.isPending} onClick={() => change.mutate(filed.id)}>
                {t('correct.filed_undo')}
              </Button>
            )}
          </>
        ) : (
          canKeepBooks && (
            <>
              <span>{t('correct.filed_date')}</span>
              <Input type="date" value={date} onChange={(e) => setDate(e.target.value)} className="h-8 w-40" />
              <Button size="sm" variant="outline" disabled={change.isPending || !date} onClick={() => change.mutate(null)}>
                {t('correct.filed_mark')}
              </Button>
            </>
          )
        )}
      </CardContent>
    </Card>
  );
}

/** Booked in this period, but declared for an earlier one. */
export function PriorCorrections({ corrections }: { corrections: PriorCorrection[] }) {
  const { t } = useI18n();
  if (!corrections.length) return null;
  return (
    <Card>
      <CardHeader>
        <CardTitle className="text-base">{t('correct.filed_list')}</CardTitle>
        <p className="text-sm text-muted-foreground">{t('correct.filed_how')}</p>
      </CardHeader>
      <CardContent className="space-y-1 text-sm">
        {corrections.map((c) => (
          <div key={`${c.period_from}-${c.kind}-${c.vat_code}`} className="flex flex-wrap justify-between gap-2">
            <span>
              {c.period_from} – {c.period_to} · {c.vat_code}
            </span>
            <span className="font-mono">
              {t('correct.filed_taxable')} {formatAmount(c.taxable_amount)} · {t('correct.vat')} {formatAmount(c.vat_amount)}
            </span>
          </div>
        ))}
      </CardContent>
    </Card>
  );
}

/** Before a document dated in a handed-in period is saved, booked or cancelled. */
export function FiledNotice({ date, bill }: { date?: string; bill?: boolean }) {
  const { t } = useI18n();
  const { data } = useQuery({
    queryKey: ['vat-returns'],
    queryFn: () => client.get<Filed[]>('/vat-returns').then((r) => r.data),
  });
  if (!date || !data?.some((r) => r.from_date <= date && date <= r.to_date)) return null;
  return (
    <p className="text-sm text-amber-700 dark:text-amber-400">
      {t('correct.filed_notice')} {bill && t('correct.filed_late_bill')}
    </p>
  );
}
