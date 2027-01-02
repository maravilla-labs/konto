import { isAxiosError } from 'axios';
import { useState, useRef } from 'react';
import { useParams, useNavigate, useSearchParams, Link } from 'react-router-dom';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { Button } from '@/components/ui/button';
import { Badge } from '@/components/ui/badge';
import { Skeleton } from '@/components/ui/skeleton';
import {
  useExpense, useApproveExpense, usePayExpense, useCancelExpense,
  useDeleteExpense, useUploadReceipt, useCurrencies,
} from '@/hooks/useApi';
import { PayExpenseDialog } from '@/components/expenses/PayExpenseDialog';
import type { PayExpenseData } from '@/types/expense';
import { formatAmount } from '@/lib/format';
import { DocumentRateDialog } from '@/components/rates/DocumentRateDialog';
import { BookedRate } from '@/components/rates/BookedRate';
import { useCurrencyCode } from '@/hooks/useCurrencyCode';
import { toast } from 'sonner';
import { extractErrorMessage } from '@/api/client';
import { ReceiptFile } from '@/components/expenses/ReceiptFile';
import { useAccess } from '@/hooks/useAccess';
import { useI18n } from '@/i18n';
import {
  Pencil, CheckCircle, CreditCard, XCircle, Trash2, Upload, Wrench,
} from 'lucide-react';
import { CorrectExpenseDialog } from '@/components/expenses/CorrectExpenseDialog';
import { CorrectionHistory } from '@/components/expenses/CorrectionHistory';
import { useCorrectionHistory } from '@/hooks/useExpenseCorrections';
import { FiledNotice } from '@/components/vat/FiledReturns';
import { BookRecordPanel } from '@/components/expenses/BookRecordPanel';

const statusVariant: Record<string, 'default' | 'secondary' | 'destructive' | 'outline'> = {
  pending: 'secondary',
  approved: 'default',
  paid: 'outline',
  cancelled: 'destructive',
};

export function ExpenseDetailPage() {
  const { id } = useParams<{ id: string }>();
  const navigate = useNavigate();
  const { data, isLoading } = useExpense(id);
  const { isEmployee, canKeepBooks, canWrite } = useAccess();
  const approveExpense = useApproveExpense();
  const { isForeign } = useCurrencyCode();
  const [rateOpen, setRateOpen] = useState(false);
  const payExpense = usePayExpense();
  const cancelExpense = useCancelExpense();
  const deleteExpense = useDeleteExpense();
  const uploadReceipt = useUploadReceipt();
  const fileInputRef = useRef<HTMLInputElement>(null);

  const { t } = useI18n();
  const { data: currencies } = useCurrencies();
  const [payOpen, setPayOpen] = useState(false);
  const [params, setParams] = useSearchParams();
  const [correcting, setCorrecting] = useState(params.has('correct'));
  const { data: history } = useCorrectionHistory(id!, canKeepBooks);
  const open = Number(history?.open_difference ?? 0);
  const correctable = canKeepBooks && !data?.from_books && (data?.status === 'approved' || data?.status === 'paid') && data.expense_type === 'single';
  const currency = currencies?.find((c) => c.id === data?.currency_id)?.code ?? '';

  if (isLoading) {
    return (
      <div className="space-y-4">
        <Skeleton className="h-8 w-48" />
        <Skeleton className="h-64 w-full" />
      </div>
    );
  }

  if (!data) {
    return <p className="text-center text-muted-foreground">Expense not found.</p>;
  }

  const canChangeReceipt = isEmployee ? data.status === 'pending' : canWrite;

  function handleApprove() {
    if (isForeign(data?.currency_id)) setRateOpen(true);
    else approve();
  }

  function approve(rate?: string) {
    approveExpense.mutate({ id: id!, payToIban: data?.pay_to_iban ?? null, rate }, {
      onSuccess: () => { toast.success(t('rates.approved')); setRateOpen(false); },
      onError: (err) => toast.error(
        isAxiosError(err) && err.response?.status === 409
          ? t('expenses.iban_changed') : extractErrorMessage(err),
      ),
    });
  }

  function handlePay(payment: PayExpenseData) {
    payExpense.mutate(
      { id: id!, data: payment },
      {
        onSuccess: () => { toast.success('Expense marked as paid'); setPayOpen(false); },
        onError: (err) => toast.error(extractErrorMessage(err)),
      },
    );
  }

  function handleCancel() {
    cancelExpense.mutate(id!, {
      onSuccess: () => toast.success('Expense cancelled'),
      onError: (err) => toast.error(extractErrorMessage(err)),
    });
  }

  function handleDelete() {
    deleteExpense.mutate(id!, {
      onSuccess: () => { toast.success('Expense deleted'); navigate('/expenses'); },
      onError: () => toast.error('Failed to delete expense'),
    });
  }

  function handleFileChange(e: React.ChangeEvent<HTMLInputElement>) {
    const file = e.target.files?.[0];
    if (file) {
      uploadReceipt.mutate(
        { id: id!, file },
        {
          onSuccess: () => toast.success('Receipt uploaded'),
          onError: () => toast.error('Failed to upload receipt'),
        },
      );
    }
  }

  return (
    <div className="space-y-4">
      <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <div>
          <h2 className="text-lg font-semibold">
            Expense {data.expense_number ?? '—'}
          </h2>
          <p className="text-sm text-muted-foreground">
            {data.contact_name ?? 'No supplier'}
            {data.project_name && ` — ${data.project_name}`}
          </p>
        </div>
        <div className="flex flex-wrap gap-2">
          {canWrite && data.status === 'pending' && (
            <>
              <Button asChild variant="outline" size="sm">
                <Link to={`/expenses/${id}/edit`}>
                  <Pencil className="mr-1 h-3.5 w-3.5" /> Edit
                </Link>
              </Button>
              {canKeepBooks && (
                <Button size="sm" onClick={handleApprove} disabled={approveExpense.isPending}>
                  <CheckCircle className="mr-1 h-3.5 w-3.5" /> Approve
                </Button>
              )}
              <Button
                variant="destructive" size="sm"
                onClick={handleDelete} disabled={deleteExpense.isPending}
              >
                <Trash2 className="mr-1 h-3.5 w-3.5" /> Delete
              </Button>
              {canKeepBooks && (
                <Button
                  variant="outline" size="sm"
                  onClick={handleCancel} disabled={cancelExpense.isPending}
                >
                  <XCircle className="mr-1 h-3.5 w-3.5" /> Cancel
                </Button>
              )}
            </>
          )}
          {canKeepBooks && data.status === 'approved' && (
            <>
              <Button size="sm" onClick={() => setPayOpen(true)}>
                <CreditCard className="mr-1 h-3.5 w-3.5" /> Mark Paid
              </Button>
              {!data.from_books && (
                <Button
                  variant="destructive" size="sm"
                  onClick={handleCancel} disabled={cancelExpense.isPending}
                >
                  <XCircle className="mr-1 h-3.5 w-3.5" /> Cancel
                </Button>
              )}
            </>
          )}
          {correctable && (
            <Button variant="outline" size="sm" onClick={() => setCorrecting(true)}>
              <Wrench className="mr-1 h-3.5 w-3.5" /> {t('correct.button')}
            </Button>
          )}
          {canKeepBooks && data.status === 'paid' && open !== 0 && (
            <Button size="sm" onClick={() => setPayOpen(true)}>
              <CreditCard className="mr-1 h-3.5 w-3.5" /> {t('correct.pay_difference')}
            </Button>
          )}
          <input
            ref={fileInputRef}
            type="file"
            accept="image/*,.pdf"
            className="hidden"
            onChange={handleFileChange}
          />
        </div>
      </div>

      {data.from_books && (
        <BookRecordPanel id={data.id} status={data.status} onRemoved={() => navigate('/expenses')} />
      )}

      <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
        <InfoCard label="Status">
          <Badge variant={statusVariant[data.status] ?? 'outline'}>{data.status}</Badge>
        </InfoCard>
        <InfoCard label="Category">{data.category_name ?? '—'}</InfoCard>
        <InfoCard label="Expense Date">{data.expense_date}</InfoCard>
        <InfoCard label="Total">
          <span className="font-mono font-bold">{currency} {formatAmount(data.total)}</span>
        </InfoCard>
      </div>

      <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
        <InfoCard label="Net Amount">
          <span className="font-mono">{currency} {formatAmount(data.amount)}</span>
        </InfoCard>
        <InfoCard label="VAT">
          <span className="font-mono">{currency} {formatAmount(data.vat_amount)}</span>
        </InfoCard>
        {data.pay_to_iban && (
          <InfoCard label={t('expenses.pay_to')}>
            <span className="break-all font-mono text-sm">{data.pay_to_iban}</span>
          </InfoCard>
        )}
        {data.due_date && <InfoCard label="Due Date">{data.due_date}</InfoCard>}
        {data.bill_received_on && <InfoCard label={t('expenses.bill_received_on')}>{data.bill_received_on}</InfoCard>}
        {data.project_name && <InfoCard label="Project">{data.project_name}</InfoCard>}
      </div>

      <Card>
        <CardHeader>
          <CardTitle className="text-base">Description</CardTitle>
        </CardHeader>
        <CardContent>
          <p className="whitespace-pre-wrap text-sm">{data.description}</p>
        </CardContent>
      </Card>

      <Card>
        <CardHeader className="flex flex-row items-center justify-between">
          <CardTitle className="text-base">Receipt</CardTitle>
          {canChangeReceipt && (
            <Button
              variant="outline" size="sm"
              onClick={() => fileInputRef.current?.click()}
              disabled={uploadReceipt.isPending}
            >
              <Upload className="mr-1 h-3.5 w-3.5" />
              {data.receipt_url ? 'Replace Receipt' : 'Upload Receipt'}
            </Button>
          )}
        </CardHeader>
        <CardContent>
          {data.receipt_url ? (
            <ReceiptFile expenseId={data.id} url={data.receipt_url} />
          ) : (
            <p className="text-sm text-muted-foreground">
              No receipt uploaded yet. Click "Upload Receipt" to attach one.
            </p>
          )}
        </CardContent>
      </Card>

      {(data.journal_entry_id || data.payment_journal_entry_id) && (
        <Card>
          <CardHeader>
            <CardTitle className="text-base">Linked Journal Entries</CardTitle>
          </CardHeader>
          <CardContent className="space-y-1 text-sm">
            {data.journal_entry_id && (
              <p>Approval Entry: <span className="font-mono">{data.journal_entry_id}</span></p>
            )}
            {data.payment_journal_entry_id && (
              <p>Payment Entry: <span className="font-mono">{data.payment_journal_entry_id}</span></p>
            )}
          </CardContent>
        </Card>
      )}

      <FiledNotice date={data.expense_date} received={data.bill_received_on} bill />
      {history && <CorrectionHistory history={history} currency={currency} />}
      <BookedRate currencyId={data.currency_id} rate={data.exchange_rate} total={data.total} />
      {rateOpen && data.status === 'pending' && (
        <DocumentRateDialog
          currencyId={data.currency_id} date={data.expense_date} amount={data.total} action={t('rates.approve')}
          pending={approveExpense.isPending} onConfirm={approve} onClose={() => setRateOpen(false)}
        />
      )}

      {correcting && correctable && (
        <CorrectExpenseDialog
          expense={data}
          suggestedTotal={params.get('correct')}
          onClose={() => { setCorrecting(false); setParams({}, { replace: true }); }}
        />
      )}

      <PayExpenseDialog
        open={payOpen}
        onOpenChange={setPayOpen}
        currencyId={data.currency_id}
        isPending={payExpense.isPending}
        onConfirm={handlePay}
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
