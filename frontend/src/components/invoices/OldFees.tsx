import { Link } from 'react-router-dom';
import { useQuery, useMutation, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import client, { extractErrorMessage } from '@/api/client';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { useAccess } from '@/hooks/useAccess';
import { formatAmount } from '@/lib/format';
import { useI18n } from '@/i18n';

interface OldFee {
  entry_id: string;
  invoice_id: string;
  invoice_number: string | null;
  contact_name: string;
  sent_at: string;
  fee_amount: string;
}

const DECISIONS = ['paid', 'open', 'waive'] as const;

/** Reminder fees nobody knows to be paid: a person decides, for one invoice or all. */
export function OldFees({ invoiceId }: { invoiceId?: string }) {
  const { t } = useI18n();
  const { canKeepBooks } = useAccess();
  const qc = useQueryClient();
  const { data } = useQuery({
    queryKey: ['invoices', 'old-fees'],
    queryFn: () => client.get<OldFee[]>('/dunning/old-fees').then((r) => r.data),
    enabled: canKeepBooks,
  });
  const decide = useMutation({
    mutationFn: ({ id, decision }: { id: string; decision: string }) =>
      client.post(`/dunning/old-fees/${id}`, { decision }),
    onError: (err) => toast.error(extractErrorMessage(err)),
    onSettled: () => qc.invalidateQueries({ queryKey: ['invoices'] }),
  });
  const fees = data?.filter((f) => !invoiceId || f.invoice_id === invoiceId) ?? [];
  if (!fees.length) return null;

  return (
    <Card>
      <CardHeader>
        <CardTitle className="text-base">{t('open.old_fees_title')}</CardTitle>
        <p className="text-sm text-muted-foreground">{t('open.old_fees_hint')}</p>
      </CardHeader>
      <CardContent className="space-y-2 text-sm">
        {fees.map((f) => (
          <div key={f.entry_id} className="flex flex-wrap items-center justify-between gap-2">
            <Link to={`/invoices/${f.invoice_id}`} className="underline">
              {f.invoice_number} · {f.contact_name} · {f.sent_at.slice(0, 10)}
            </Link>
            <span className="flex flex-wrap items-center gap-2">
              <span className="font-mono">{formatAmount(f.fee_amount)}</span>
              {DECISIONS.map((decision) => (
                <Button
                  key={decision} size="sm" variant="outline" disabled={decide.isPending}
                  onClick={() => decide.mutate({ id: f.entry_id, decision })}
                >
                  {t(`open.old_fee_${decision}`)}
                </Button>
              ))}
            </span>
          </div>
        ))}
      </CardContent>
    </Card>
  );
}
