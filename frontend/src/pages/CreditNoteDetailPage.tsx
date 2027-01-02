import { EntryLink } from '@/components/journal/EntryLink';
import { statusLabel } from '@/lib/status';
import { useParams, useNavigate, Link } from 'react-router-dom';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { Button } from '@/components/ui/button';
import { Badge } from '@/components/ui/badge';
import { Skeleton } from '@/components/ui/skeleton';
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table';
import {
  useCreditNote,
  useIssueCreditNote,
  useApplyCreditNote,
  useCancelCreditNote,
  useDeleteCreditNote,
} from '@/hooks/useApi';
import { formatAmount } from '@/lib/format';
import { useState } from 'react';
import { useLocation } from 'react-router-dom';
import { useInvoice } from '@/hooks/useApi';
import { useCurrencyCode } from '@/hooks/useCurrencyCode';
import { DocumentRateDialog } from '@/components/rates/DocumentRateDialog';
import { BookedRate } from '@/components/rates/BookedRate';
import { useI18n } from '@/i18n';
import { extractErrorMessage, failureText } from '@/api/client';
import { toast } from 'sonner';
import { isGermanCompany } from '@/lib/books';
import { saveXRechnung } from '@/lib/xrechnung';
import { creditNotesApi } from '@/api/credit-notes';
import { Pencil, CheckCircle, XCircle, Trash2, Download, Stamp } from 'lucide-react';
import { FiledNotice } from '@/components/vat/FiledReturns';

const statusVariant: Record<string, 'default' | 'secondary' | 'destructive' | 'outline'> = {
  draft: 'secondary',
  issued: 'default',
  applied: 'outline',
  cancelled: 'destructive',
};

export function CreditNoteDetailPage() {
  const { id } = useParams<{ id: string }>();
  const navigate = useNavigate();
  const { t } = useI18n();
  const { data, isLoading } = useCreditNote(id);
  const issueCreditNote = useIssueCreditNote();
  const applyCreditNote = useApplyCreditNote();
  const cancelCreditNote = useCancelCreditNote();
  const deleteCreditNote = useDeleteCreditNote();
  const { code: currencyCode, isForeign } = useCurrencyCode();
  const [rateOpen, setRateOpen] = useState(Boolean((useLocation().state as { issue?: boolean } | null)?.issue));
  const { data: corrected } = useInvoice(data?.invoice_id ?? undefined);

  if (isLoading) {
    return (
      <div className="space-y-4">
        <Skeleton className="h-8 w-48" />
        <Skeleton className="h-64 w-full" />
      </div>
    );
  }

  if (!data) {
    return <p className="text-center text-muted-foreground">{t('x.credit_note_not_found')}</p>;
  }

  const currency = currencyCode(data.currency_id);

  function issue(rate?: string) {
    issueCreditNote.mutate({ id: id!, rate }, {
      onSuccess: () => { toast.success(t('rates.note_issued')); setRateOpen(false); },
      onError: (err) => toast.error(extractErrorMessage(err)),
    });
  }

  function handleIssue() {
    if (isForeign(data?.currency_id)) setRateOpen(true);
    else issue();
  }

  function handleApply() {
    applyCreditNote.mutate(id!, {
      onSuccess: () => toast.success(t('x.credit_note_applied')),
      onError: (err) => toast.error(failureText(err, t('x.failed_to_apply_credit_note'))),
    });
  }

  function handleCancel() {
    cancelCreditNote.mutate(id!, {
      onSuccess: () => toast.success(t('x.credit_note_cancelled')),
      onError: (err) => toast.error(failureText(err, t('x.failed_to_cancel_credit_note'))),
    });
  }

  function handleDelete() {
    deleteCreditNote.mutate(id!, {
      onSuccess: () => { toast.success(t('x.credit_note_deleted')); navigate('/credit-notes'); },
      onError: (err) => toast.error(failureText(err, t('x.failed_to_delete_credit_note'))),
    });
  }

  async function handleDownloadPdf() {
    try {
      const res = await creditNotesApi.downloadPdf(id!);
      const blob = new Blob([res.data], { type: 'application/pdf' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `credit-note-${data?.credit_note_number ?? 'draft'}.pdf`;
      a.click();
      URL.revokeObjectURL(url);
    } catch {
      toast.error(t('x.failed_to_download_pdf'));
    }
  }

  return (
    <div className="space-y-4">
      <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <div>
          <h2 className="text-lg font-semibold">
            {t('x.credit_note')} {data.credit_note_number ?? t('x.draft_2')}
          </h2>
          <p className="text-sm text-muted-foreground">
            {data.contact_name ?? data.contact_id}
          </p>
        </div>
        <div className="flex flex-wrap gap-2">
          {data.status !== 'draft' && (
            <Button variant="outline" size="sm" onClick={handleDownloadPdf}>
              <Download className="mr-1 h-3.5 w-3.5" /> {t('x.download_pdf')}
            </Button>
          )}
          {isGermanCompany() && data.status !== 'draft' && data.status !== 'cancelled' && (
            <Button variant="outline" size="sm" onClick={() =>
              void saveXRechnung(creditNotesApi.downloadXRechnung(id!), `xrechnung-${data.credit_note_number}.xml`, t)}>
              <Download className="mr-1 h-3.5 w-3.5" /> {t('germany.xrechnung')}
            </Button>
          )}
          {data.status === 'draft' && (
            <>
              <Button asChild variant="outline" size="sm">
                <Link to={`/credit-notes/${id}/edit`}>
                  <Pencil className="mr-1 h-3.5 w-3.5" /> {t('x.edit')}
                </Link>
              </Button>
              <Button size="sm" onClick={handleIssue} disabled={issueCreditNote.isPending}>
                <Stamp className="mr-1 h-3.5 w-3.5" /> {t('x.issue')}
              </Button>
              <Button
                variant="destructive"
                size="sm"
                onClick={handleDelete}
                disabled={deleteCreditNote.isPending}
              >
                <Trash2 className="mr-1 h-3.5 w-3.5" /> {t('x.delete')}
              </Button>
            </>
          )}
          {data.status === 'issued' && (
            <>
              <Button size="sm" onClick={handleApply} disabled={applyCreditNote.isPending}>
                <CheckCircle className="mr-1 h-3.5 w-3.5" /> {t('x.mark_applied')}
              </Button>
              <Button
                variant="destructive"
                size="sm"
                onClick={handleCancel}
                disabled={cancelCreditNote.isPending}
              >
                <XCircle className="mr-1 h-3.5 w-3.5" /> {t('x.void')}
              </Button>
            </>
          )}
        </div>
      </div>

      <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
        <InfoCard label={t('x.status')}>
          <Badge variant={statusVariant[data.status] ?? 'outline'}>{statusLabel(data.status)}</Badge>
        </InfoCard>
        <InfoCard label={t('x.issue_date')}>{data.issue_date}</InfoCard>
        <InfoCard label={t('x.total')}>
          <span className="font-mono font-bold">{currency} {formatAmount(data.total)}</span>
        </InfoCard>
        {data.invoice_number && (
          <InfoCard label={t('x.linked_invoice')}>
            <Link
              to={`/invoices/${data.invoice_id}`}
              className="font-mono text-sm text-primary hover:underline"
            >
              {data.invoice_number}
            </Link>
          </InfoCard>
        )}
      </div>

      <FiledNotice date={data.issue_date} />

      {data.notes && (
        <Card>
          <CardContent className="py-4">
            <p className="mt-1 text-sm text-muted-foreground">{data.notes}</p>
          </CardContent>
        </Card>
      )}

      <Card>
        <CardHeader>
          <CardTitle className="text-base">{t('x.line_items')}</CardTitle>
        </CardHeader>
        <CardContent className="p-0">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead className="w-12">#</TableHead>
                <TableHead>{t('x.description')}</TableHead>
                <TableHead className="text-right">{t('x.qty')}</TableHead>
                <TableHead className="text-right">{t('x.unit_price')}</TableHead>
                <TableHead className="text-right">{t('x.vat')}</TableHead>
                <TableHead className="text-right">{t('x.total')}</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {data.lines.map((line) => (
                <TableRow key={line.id}>
                  <TableCell className="text-muted-foreground">{line.sort_order}</TableCell>
                  <TableCell>{line.description}</TableCell>
                  <TableCell className="text-right font-mono text-sm">
                    {formatAmount(line.quantity)}
                  </TableCell>
                  <TableCell className="text-right font-mono text-sm">
                    {formatAmount(line.unit_price)}
                  </TableCell>
                  <TableCell className="text-right font-mono text-sm">
                    {formatAmount(line.vat_amount)}
                  </TableCell>
                  <TableCell className="text-right font-mono text-sm font-medium">
                    {formatAmount(line.line_total)}
                  </TableCell>
                </TableRow>
              ))}
              <TableRow className="bg-muted/50">
                <TableCell colSpan={5} className="text-right font-medium">
                  {t('x.subtotal')}
                </TableCell>
                <TableCell className="text-right font-mono text-sm font-medium">
                  {formatAmount(data.subtotal)}
                </TableCell>
              </TableRow>
              <TableRow className="bg-muted/50">
                <TableCell colSpan={5} className="text-right font-medium">
                  {t('x.vat')}
                </TableCell>
                <TableCell className="text-right font-mono text-sm font-medium">
                  {formatAmount(data.vat_amount)}
                </TableCell>
              </TableRow>
              <TableRow className="bg-muted/50 font-bold">
                <TableCell colSpan={5} className="text-right">{t('x.total')}</TableCell>
                <TableCell className="text-right font-mono text-sm">
                  {currency} {formatAmount(data.total)}
                </TableCell>
              </TableRow>
            </TableBody>
          </Table>
        </CardContent>
      </Card>

      {data.journal_entry_id && (
        <Card>
          <CardHeader>
            <CardTitle className="text-base">{t('x.linked_journal_entry')}</CardTitle>
          </CardHeader>
          <CardContent className="text-sm">
            <EntryLink id={data.journal_entry_id} label={t('x.journal_entry')} />
          </CardContent>
        </Card>
      )}
      <BookedRate currencyId={data.currency_id} rate={data.exchange_rate} total={data.total} />
      {rateOpen && data.status === 'draft' && isForeign(data.currency_id) && (
        <DocumentRateDialog
          currencyId={data.currency_id!} date={data.issue_date} amount={data.total} action={t('rates.issue_note')}
          fixed={corrected?.currency_id === data.currency_id && corrected?.exchange_rate
            ? String(Number(corrected.exchange_rate)) : undefined}
          pending={issueCreditNote.isPending} onConfirm={issue} onClose={() => setRateOpen(false)}
        />
      )}
    </div>
  );
}

function InfoCard({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <Card>
      <CardContent className="py-3">
        <p className="text-xs text-muted-foreground">{label}</p>
        <div className="mt-1">{children}</div>
      </CardContent>
    </Card>
  );
}
