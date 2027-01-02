import { EntryLink } from '@/components/journal/EntryLink';
import { invoiceErrorMessage } from '@/lib/invoice-errors';
import { isoDate } from '@/lib/date';
import { useState } from 'react';
import { useParams, useNavigate, useLocation } from 'react-router-dom';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { Badge } from '@/components/ui/badge';
import { Skeleton } from '@/components/ui/skeleton';
import { Progress } from '@/components/ui/progress';
import { MarkdownPreview } from '@/components/ui/markdown-preview';
import { StickyToolbar } from '@/components/ui/sticky-toolbar';
import type { ToolbarAction, ToolbarOverflowItem } from '@/components/ui/sticky-toolbar';
import {
  Table, TableBody, TableCell, TableHead, TableHeader, TableRow,
} from '@/components/ui/table';
import {
  useInvoice, useSendInvoice, usePayInvoice, useCancelInvoice,
  useDeleteInvoice, useInvoiceDunning, useDunningLevels,
  useSendReminder, useInvoicePayments, useRecordPayment,
} from '@/hooks/useApi';
import { formatAmount } from '@/lib/format';
import { toast } from 'sonner';
import { extractErrorMessage, failureText } from '@/api/client';
import { invoicesApi } from '@/api/invoices';
import { useEmailInvoice } from '@/hooks/useEmailApi';
import { mailError } from '@/lib/mail-error';
import { ReminderDialog, MarkPaidDialog, RecordPaymentDialog } from '@/components/invoices/InvoiceDialogs';
import { TestMailDialog } from '@/components/invoices/TestMailDialog';
import { PdfPreviewDialog } from '@/components/invoice/PdfPreviewDialog';
import { saveFile } from '@/lib/native';
import { isGermanCompany } from '@/lib/books';
import { saveXRechnung } from '@/lib/xrechnung';
import { useI18n } from '@/i18n';
import { useSettings, useBankAccounts } from '@/hooks/useSettingsApi';
import { formatDate } from '@/lib/locale';
import {
  Pencil, Send, CreditCard, XCircle, Trash2, Download, Mail,
  ReceiptText,
  FileCode, Bell, Plus, Copy, Eye,
} from 'lucide-react';
import { InvoiceBalanceCard } from '@/components/invoices/InvoiceBalanceCard';
import { OldFees } from '@/components/invoices/OldFees';
import { useInvoiceBalance } from '@/hooks/useOpenItems';
import { FiledNotice } from '@/components/vat/FiledReturns';
import { useCurrencyCode } from '@/hooks/useCurrencyCode';
import { DocumentRateDialog } from '@/components/rates/DocumentRateDialog';
import { BookedRate } from '@/components/rates/BookedRate';

const statusVariant: Record<string, 'default' | 'secondary' | 'destructive' | 'outline'> = {
  draft: 'secondary', sent: 'default', partial: 'default',
  paid: 'outline', credited: 'outline', overdue: 'destructive', cancelled: 'destructive',
};

export function InvoiceDetailPage() {
  const { t } = useI18n();
  const { data: settings } = useSettings();
  const { id } = useParams<{ id: string }>();
  const navigate = useNavigate();
  const { code: currencyCode, base: baseCurrency, isForeign } = useCurrencyCode();
  // Coming from "Save & issue" with another currency, the rate is asked at once.
  const [rateOpen, setRateOpen] = useState(Boolean((useLocation().state as { issue?: boolean } | null)?.issue));
  const { data, isLoading } = useInvoice(id);
  const sendInvoice = useSendInvoice();
  const payInvoice = usePayInvoice();
  const cancelInvoice = useCancelInvoice();
  const deleteInvoice = useDeleteInvoice();
  const emailInvoice = useEmailInvoice();
  const { data: dunningHistory } = useInvoiceDunning(id);
  const { data: dunningLevels } = useDunningLevels();
  const sendReminder = useSendReminder();
  const { data: payments } = useInvoicePayments(id);
  const recordPayment = useRecordPayment();
  const { data: balance } = useInvoiceBalance(id);

  const [reminderOpen, setReminderOpen] = useState(false);
  const [testOpen, setTestOpen] = useState(false);
  const [reminderLevelId, setReminderLevelId] = useState('');
  const [payOpen, setPayOpen] = useState(false);
  const [payDate, setPayDate] = useState(isoDate());
  const [payBankAccountId, setPayBankAccountId] = useState('');
  const [payActualBaseAmount, setPayActualBaseAmount] = useState('');
  const [recordOpen, setRecordOpen] = useState(false);
  const [recordForm, setRecordForm] = useState({
    amount: '', payment_date: isoDate(),
    bank_account_id: '', actual_base_amount: '', payment_method: '', reference: '',
  });
  const [pdfOpen, setPdfOpen] = useState(false);
  const [savingPdf, setSavingPdf] = useState(false);

  const { data: bankAccountsData } = useBankAccounts();
  const bankAccounts = bankAccountsData ?? [];

  const totalPaid = (payments ?? []).reduce((sum, p) => sum + parseFloat(p.amount), 0);
  const invoiceTotal = data ? parseFloat(data.total) : 0;
  const remaining = Number(balance?.open ?? Math.max(0, invoiceTotal - totalPaid));
  const feeOpen = Number(balance?.fee_open ?? 0);
  const paidPercent = invoiceTotal > 0 ? Math.min(100, (totalPaid / invoiceTotal) * 100) : 0;
  const dateFormat = settings?.date_format ?? 'dd.MM.yyyy';

  if (isLoading) {
    return (
      <div className="space-y-4">
        <Skeleton className="h-8 w-48" />
        <Skeleton className="h-64 w-full" />
      </div>
    );
  }

  if (!data) {
    return <p className="text-center text-muted-foreground">{t('invoices.not_found', 'Invoice not found.')}</p>;
  }

  const status = data.status;

  // --- Handlers ---

  const currency = currencyCode(data.currency_id);

  function issue(rate?: string) {
    sendInvoice.mutate({ id: id!, rate }, {
      onSuccess: () => { toast.success(t('invoices.issued')); setRateOpen(false); },
      onError: (err) => toast.error(invoiceErrorMessage(err, t)),
    });
  }

  function handleSend() {
    if (isForeign(data?.currency_id)) setRateOpen(true);
    else issue();
  }

  function handlePay() {
    payInvoice.mutate(
      {
        id: id!,
        data: {
          payment_date: payDate,
          bank_account_id: payBankAccountId,
          actual_base_amount: payActualBaseAmount ? parseFloat(payActualBaseAmount) : undefined,
        },
      },
      {
        onSuccess: () => { toast.success(t('invoices.marked_paid', 'Invoice marked as paid')); setPayOpen(false); },
        onError: (err) => toast.error(extractErrorMessage(err)),
      },
    );
  }

  function handleCancel() {
    cancelInvoice.mutate(id!, {
      onSuccess: () => toast.success(t('invoices.cancelled_success', 'Invoice cancelled')),
      onError: (err) => toast.error(extractErrorMessage(err)),
    });
  }

  function handleSendReminder() {
    if (!reminderLevelId) return;
    sendReminder.mutate(
      { invoiceId: id!, data: { dunning_level_id: reminderLevelId, send_email: true } },
      {
        onSuccess: () => { toast.success(t('invoice_dialogs.reminder.sent', 'Reminder sent')); setReminderOpen(false); },
        onError: (e) => toast.error(mailError(e, t('invoice_dialogs.reminder.failed', 'Failed to send reminder'))),
      },
    );
  }

  function handleDelete() {
    deleteInvoice.mutate(id!, {
      onSuccess: () => { toast.success(t('invoices.deleted', 'Invoice deleted')); navigate('/invoices'); },
      onError: (err) => toast.error(failureText(err, t('common.delete_failed', 'Failed to delete'))),
    });
  }

  function handleRecordPayment() {
    const amount = parseFloat(recordForm.amount);
    if (!amount || amount <= 0 || !recordForm.bank_account_id) {
      toast.error(t('invoice_dialogs.amount_and_account_required', 'Amount and payment account are required'));
      return;
    }
    recordPayment.mutate(
      {
        invoiceId: id!,
        data: {
          amount,
          payment_date: recordForm.payment_date,
          bank_account_id: recordForm.bank_account_id,
          actual_base_amount: recordForm.actual_base_amount ? parseFloat(recordForm.actual_base_amount) : undefined,
          payment_method: recordForm.payment_method || undefined,
          reference: recordForm.reference || undefined,
        },
      },
      {
        onSuccess: () => {
          toast.success(t('invoice_dialogs.recorded', 'Payment recorded'));
          setRecordOpen(false);
          setRecordForm({ amount: '', payment_date: isoDate(), bank_account_id: '', actual_base_amount: '', payment_method: '', reference: '' });
        },
        onError: (err) => toast.error(extractErrorMessage(err)),
      },
    );
  }

  async function handleDuplicate() {
    try {
      const res = await invoicesApi.duplicate(id!);
      toast.success(t('invoices.duplicated', 'Invoice duplicated'));
      navigate(`/invoices/${res.data.id}`);
    } catch {
      toast.error(t('invoices.duplicate_failed', 'Failed to duplicate invoice'));
    }
  }

  async function handleSavePdf() {
    setSavingPdf(true);
    try {
      const res = await invoicesApi.downloadPdf(id!);
      const blob = new Blob([res.data], { type: 'application/pdf' });
      const filename = `invoice-${data?.invoice_number ?? 'draft'}.pdf`;
      await saveFile(blob, filename);
    } catch {
      toast.error(t('invoices.download_pdf_failed', 'Failed to download PDF'));
    } finally {
      setSavingPdf(false);
    }
  }

  function onEmail() {
    emailInvoice.mutate(id!, {
      onSuccess: () => toast.success(t('invoices.emailed', 'Invoice emailed')),
      onError: (e) => toast.error(mailError(e, t('invoices.email_failed', 'Failed to email invoice'))),
    });
  }

  // --- Build toolbar actions ---

  const actions: ToolbarAction[] = [
    {
      icon: <Eye className="h-4 w-4" />,
      label: t('invoices.preview', 'Preview'),
      onClick: () => setPdfOpen(true),
    },
    {
      icon: <Download className="h-4 w-4" />,
      label: t('common.save', 'Save'),
      onClick: handleSavePdf,
      loading: savingPdf,
    },
  ];

  if (status === 'draft') {
    actions.push({
      icon: <Pencil className="h-4 w-4" />,
      label: t('invoices.edit', 'Edit'),
      onClick: () => navigate(`/invoices/${id}/edit`),
      writes: true,
    });
    actions.push({
      icon: <Send className="h-4 w-4" />,
      label: t('invoices.issue'),
      onClick: handleSend,
      primary: true,
      writes: true,
      loading: sendInvoice.isPending,
    });
  }

  if (status === 'sent' || status === 'overdue' || status === 'partial') {
    actions.push({
      icon: <CreditCard className="h-4 w-4" />,
      label: t('invoices.mark_fully_paid', 'Mark Paid'),
      onClick: () => setPayOpen(true),
      primary: true,
      writes: true,
    });
    actions.push({
      icon: <Plus className="h-4 w-4" />,
      label: t('invoice_dialogs.record.action', 'Record Payment'),
      onClick: () => {
        setRecordForm({ ...recordForm, amount: remaining.toFixed(2) });
        setRecordOpen(true);
      },
      writes: true,
    });
  } else if (feeOpen > 0) {
    actions.push({
      icon: <Plus className="h-4 w-4" />,
      label: t('invoice_dialogs.record.action', 'Record Payment'),
      onClick: () => {
        setRecordForm({ ...recordForm, amount: feeOpen.toFixed(2) });
        setRecordOpen(true);
      },
      writes: true,
    });
  }

  // --- Build overflow items ---

  const overflow: ToolbarOverflowItem[] = [
    {
      icon: <Mail className="h-4 w-4" />,
      label: t('common.email', 'Email'),
      onClick: onEmail,
      writes: true,
    },
    {
      icon: <Mail className="h-4 w-4" />,
      label: t('testmail.action', 'Send a test to myself'),
      onClick: () => setTestOpen(true),
      writes: true,
    },
    {
      icon: <Copy className="h-4 w-4" />,
      label: t('invoices.duplicate', 'Duplicate'),
      onClick: handleDuplicate,
      writes: true,
    },
  ];

  if (isGermanCompany() && status !== 'draft' && status !== 'cancelled') {
    overflow.push({
      icon: <FileCode className="h-4 w-4" />,
      label: t('germany.xrechnung'),
      onClick: () =>
        void saveXRechnung(invoicesApi.downloadXRechnung(id!), `xrechnung-${data?.invoice_number}.xml`, t),
    });
  }

  if (status === 'sent' || status === 'overdue' || status === 'partial') {
    overflow.push({
      icon: <Bell className="h-4 w-4" />,
      label: t('invoice_dialogs.reminder.send', 'Send Reminder'),
      onClick: () => setReminderOpen(true),
      writes: true,
    });
  }

  if (status === 'sent' || status === 'paid' || status === 'overdue' || status === 'partial') {
    overflow.push({
      icon: <ReceiptText className="h-4 w-4" />,
      label: t('nav.credit-notes', 'Credit Note'),
      onClick: () => navigate(`/credit-notes/new?invoice_id=${id}`),
      writes: true,
    });
  }

  if (status === 'sent' || status === 'overdue' || status === 'partial') {
    overflow.push({
      icon: <XCircle className="h-4 w-4" />,
      label: t('common.cancel', 'Cancel Invoice'),
      onClick: handleCancel,
      writes: true,
      destructive: true,
      separator: true,
    });
  }

  if (status === 'draft') {
    overflow.push({
      icon: <Trash2 className="h-4 w-4" />,
      label: t('common.delete', 'Delete'),
      onClick: handleDelete,
      writes: true,
      destructive: true,
      separator: true,
    });
  }

  return (
    <div className="space-y-6">
      {/* Sticky toolbar */}
      <StickyToolbar actions={actions} overflow={overflow}>
        <h2 className="text-2xl font-bold truncate">
          {data.invoice_number ?? t('invoices.draft_label', 'DRAFT')}
        </h2>
        <Badge variant={statusVariant[status] ?? 'outline'}>
          {t(`status.${status}`, status)}
        </Badge>
      </StickyToolbar>

      {/* Subtitle */}
      <p className="text-sm text-muted-foreground -mt-3">
        {data.contact_name ?? data.contact_id}
        {data.project_name && ` — ${data.project_name}`}
      </p>

      {/* Metrics row */}
      <div className="grid gap-4 grid-cols-2 lg:grid-cols-4">
        <InfoCard label={t('common.issue_date', 'Issue Date')}>{formatDate(data.issue_date, dateFormat)}</InfoCard>
        <InfoCard label={t('common.due_date', 'Due Date')}>{formatDate(data.due_date, dateFormat)}</InfoCard>
        <InfoCard label={t('invoice_form.subtotal', 'Subtotal')}>
          <span className="font-mono">{currency} {formatAmount(data.subtotal)}</span>
        </InfoCard>
        <InfoCard label={t('common.total', 'Total')}>
          <span className="font-mono font-bold">{currency} {formatAmount(data.total)}</span>
        </InfoCard>
      </div>
      <BookedRate currencyId={data.currency_id} rate={data.exchange_rate} total={data.total} />
      {rateOpen && status === 'draft' && isForeign(data.currency_id) && (
        <DocumentRateDialog
          currencyId={data.currency_id!} date={data.issue_date} amount={data.total}
          action={t('invoices.issue')} pending={sendInvoice.isPending}
          onConfirm={issue} onClose={() => setRateOpen(false)}
        />
      )}

      <FiledNotice date={data.issue_date} />
      <OldFees invoiceId={id} />
      {balance && <InvoiceBalanceCard invoiceId={id!} balance={balance} />}

      {/* Payment progress */}
      {status !== 'draft' && (payments ?? []).length > 0 && (
        <Card>
          <CardHeader><CardTitle className="text-base">{t('invoices.payment_progress', 'Payment Progress')}</CardTitle></CardHeader>
          <CardContent className="space-y-3">
            <div className="flex items-center justify-between text-sm">
              <span>{t('status.paid', 'Paid')}: <span className="font-mono font-medium">{formatAmount(totalPaid.toFixed(2))}</span></span>
              <span>{t('invoice_dialogs.remaining', 'Remaining')}: <span className="font-mono font-medium">{formatAmount(remaining.toFixed(2))}</span></span>
            </div>
            <Progress value={paidPercent} className="h-2" />
            <p className="text-xs text-muted-foreground text-right">{paidPercent.toFixed(0)}% {t('status.paid', 'paid')}</p>
          </CardContent>
        </Card>
      )}

      {/* Header text */}
      {data.header_text && (
        <Card>
          <CardContent className="py-4">
            <p className="text-xs font-medium text-muted-foreground mb-1">{t('invoice_form.header_text', 'Introduction Text')}</p>
            <MarkdownPreview content={data.header_text} className="text-sm" />
          </CardContent>
        </Card>
      )}

      {/* Line items */}
      <LineItemsTable data={data} currency={currency} t={t} />

      {/* Footer text */}
      {data.footer_text && (
        <Card>
          <CardContent className="py-4">
            <p className="text-xs font-medium text-muted-foreground mb-1">{t('invoice_form.footer_text', 'Closing Text')}</p>
            <MarkdownPreview content={data.footer_text} className="text-sm" />
          </CardContent>
        </Card>
      )}

      {/* Notes & payment terms */}
      {(data.notes || data.payment_terms) && (
        <Card>
          <CardContent className="py-4 space-y-3">
            {data.payment_terms && (
              <div>
                <p className="text-xs font-medium text-muted-foreground mb-1">{t('invoice_form.payment_terms', 'Payment Terms')}</p>
                <MarkdownPreview content={data.payment_terms} className="text-sm" />
              </div>
            )}
            {data.notes && (
              <div>
                <p className="text-xs font-medium text-muted-foreground mb-1">{t('common.notes', 'Notes')}</p>
                <MarkdownPreview content={data.notes} className="text-sm text-muted-foreground" />
              </div>
            )}
          </CardContent>
        </Card>
      )}

      {/* Journal entries */}
      {(data.journal_entry_id || data.payment_journal_entry_id) && (
        <Card>
          <CardHeader><CardTitle className="text-base">{t('invoices.linked_journal_entries', 'Linked Journal Entries')}</CardTitle></CardHeader>
          <CardContent className="space-y-1 text-sm">
            {data.journal_entry_id && <EntryLink id={data.journal_entry_id} label={t('invoices.invoice_entry', 'Invoice Entry')} />}
            {data.payment_journal_entry_id && <EntryLink id={data.payment_journal_entry_id} label={t('invoices.payment_entry', 'Payment Entry')} />}
          </CardContent>
        </Card>
      )}

      {/* Payment history */}
      {(payments ?? []).length > 0 && (
        <Card>
          <CardHeader><CardTitle className="text-base">{t('invoices.payment_history', 'Payment History')}</CardTitle></CardHeader>
          <CardContent className="p-0">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>{t('common.date', 'Date')}</TableHead>
                  <TableHead className="text-right">{t('invoices.amount', 'Amount')} ({currency})</TableHead>
                  <TableHead className="hidden sm:table-cell">{t('invoices.method', 'Method')}</TableHead>
                  <TableHead className="hidden sm:table-cell">{t('invoices.reference', 'Reference')}</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {(payments ?? []).map((p) => (
                  <TableRow key={p.id}>
                    <TableCell className="font-mono text-sm">{formatDate(p.payment_date, dateFormat)}</TableCell>
                    <TableCell className="text-right font-mono text-sm font-medium">{formatAmount(p.amount)}</TableCell>
                    <TableCell className="hidden sm:table-cell text-sm text-muted-foreground">{p.payment_method ?? '—'}</TableCell>
                    <TableCell className="hidden sm:table-cell text-sm text-muted-foreground">{p.reference ?? '—'}</TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </CardContent>
        </Card>
      )}

      {/* Dunning history */}
      {(dunningHistory ?? []).length > 0 && (
        <Card>
          <CardHeader><CardTitle className="text-base">{t('invoice_dialogs.reminder.title', 'Payment Reminders')}</CardTitle></CardHeader>
          <CardContent className="p-0">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>{t('invoice_dialogs.reminder.level', 'Level')}</TableHead>
                  <TableHead>{t('status.sent', 'Sent')}</TableHead>
                  <TableHead>{t('invoices.fee', 'Fee')}</TableHead>
                  <TableHead className="hidden sm:table-cell">{t('common.email', 'Email')}</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {(dunningHistory ?? []).map((d) => (
                  <TableRow key={d.id}>
                    <TableCell><Badge variant="outline">{t('invoice_dialogs.reminder.level', 'Level')} {d.level_number}</Badge></TableCell>
                    <TableCell className="text-sm">{formatDate(d.sent_at.split(' ')[0], dateFormat)}</TableCell>
                    <TableCell className="font-mono text-sm">
                      {parseFloat(d.fee_amount) > 0 ? `${baseCurrency} ${parseFloat(d.fee_amount).toFixed(2)}` : '—'}
                    </TableCell>
                    <TableCell className="hidden sm:table-cell text-sm">{d.email_sent ? t('common.yes', 'Yes') : t('common.no', 'No')}</TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </CardContent>
        </Card>
      )}

      {/* Dialogs */}
      <PdfPreviewDialog
        open={pdfOpen}
        onOpenChange={setPdfOpen}
        invoiceId={id!}
        invoiceNumber={data.invoice_number ?? undefined}
      />
      <TestMailDialog
        open={testOpen} onOpenChange={setTestOpen} invoiceId={id!}
        levels={data.status === 'draft' ? [] : dunningLevels ?? []}
      />
      <ReminderDialog
        open={reminderOpen} onOpenChange={setReminderOpen}
        levelId={reminderLevelId} onLevelChange={setReminderLevelId}
        levels={dunningLevels ?? []} onSend={handleSendReminder}
        isPending={sendReminder.isPending}
      />
      <MarkPaidDialog
        open={payOpen} onOpenChange={setPayOpen}
        date={payDate} onDateChange={setPayDate}
        bankAccountId={payBankAccountId} onBankAccountChange={setPayBankAccountId}
        bankAccounts={bankAccounts} invoiceCurrencyId={data.currency_id}
        actualBaseAmount={payActualBaseAmount} onActualBaseAmountChange={setPayActualBaseAmount}
        onConfirm={handlePay}
        isPending={payInvoice.isPending}
      />
      <RecordPaymentDialog
        open={recordOpen} onOpenChange={setRecordOpen}
        form={recordForm} onFormChange={setRecordForm}
        bankAccounts={bankAccounts} invoiceCurrencyId={data.currency_id}
        invoiceTotal={data?.total ?? '0'}
        remaining={remaining.toFixed(2)} onRecord={handleRecordPayment}
        isPending={recordPayment.isPending}
      />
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

function LineItemsTable({
  data,
  currency,
  t,
}: {
  currency: string;
  data: { lines: Array<{ id: string; position: number; description: string; quantity: string; unit_price: string; vat_amount: string; line_total: string }>; subtotal: string; vat_amount: string; total: string };
  t: (key: string, fallback?: string) => string;
}) {
  return (
    <Card>
      <CardHeader><CardTitle className="text-base">{t('invoice_form.line_items', 'Line Items')}</CardTitle></CardHeader>
      <CardContent className="p-0">
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead className="w-12">#</TableHead>
              <TableHead>{t('common.description', 'Description')}</TableHead>
              <TableHead className="text-right">{t('invoice_form.qty_short', 'Qty')}</TableHead>
              <TableHead className="text-right">{t('invoice_form.unit_price', 'Unit Price')}</TableHead>
              <TableHead className="text-right">{t('x.vat')}</TableHead>
              <TableHead className="text-right">{t('common.total', 'Total')}</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {data.lines.map((line) => (
              <TableRow key={line.id}>
                <TableCell className="text-muted-foreground">{line.position}</TableCell>
                <TableCell>
                  <MarkdownPreview content={line.description} className="text-sm" />
                </TableCell>
                <TableCell className="text-right font-mono text-sm">{formatAmount(line.quantity)}</TableCell>
                <TableCell className="text-right font-mono text-sm">{formatAmount(line.unit_price)}</TableCell>
                <TableCell className="text-right font-mono text-sm">{formatAmount(line.vat_amount)}</TableCell>
                <TableCell className="text-right font-mono text-sm font-medium">{formatAmount(line.line_total)}</TableCell>
              </TableRow>
            ))}
            <TableRow className="bg-muted/50">
              <TableCell colSpan={5} className="text-right font-medium">{t('invoice_form.subtotal', 'Subtotal')}</TableCell>
              <TableCell className="text-right font-mono text-sm font-medium">{formatAmount(data.subtotal)}</TableCell>
            </TableRow>
            <TableRow className="bg-muted/50">
              <TableCell colSpan={5} className="text-right font-medium">{t('x.vat')}</TableCell>
              <TableCell className="text-right font-mono text-sm font-medium">{formatAmount(data.vat_amount)}</TableCell>
            </TableRow>
            <TableRow className="bg-muted/50 font-bold">
              <TableCell colSpan={5} className="text-right">{t('common.total', 'Total')}</TableCell>
              <TableCell className="text-right font-mono text-sm">{currency} {formatAmount(data.total)}</TableCell>
            </TableRow>
          </TableBody>
        </Table>
      </CardContent>
    </Card>
  );
}
