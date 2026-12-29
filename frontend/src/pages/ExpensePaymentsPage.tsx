import { useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { ArrowLeft, FileOutput } from 'lucide-react';
import { toast } from 'sonner';
import { extractErrorMessage } from '@/api/client';
import { OpenPaymentsTable } from '@/components/expenses/OpenPaymentsTable';
import { PaymentDetailsDialog } from '@/components/expenses/PaymentDetailsDialog';
import {
  AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription,
  AlertDialogFooter, AlertDialogHeader, AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { Button } from '@/components/ui/button';
import { Card, CardContent } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import {
  Select, SelectContent, SelectItem, SelectTrigger, SelectValue,
} from '@/components/ui/select';
import { Skeleton } from '@/components/ui/skeleton';
import { useExportPayments, useOpenPayments } from '@/hooks/useExpensePayments';
import { useBankAccounts } from '@/hooks/useSettingsApi';
import { useI18n } from '@/i18n';
import { formatAmount } from '@/lib/format';
import type { OpenPayment } from '@/types/expense-payment';

/** Local date as YYYY-MM-DD. */
function today(): string {
  return new Date().toLocaleDateString('sv-SE');
}

function totals(payments: OpenPayment[]): string {
  const cents = new Map<string, number>();
  for (const p of payments) {
    cents.set(p.currency, (cents.get(p.currency) ?? 0) + Math.round(Number(p.amount) * 100));
  }
  return [...cents].map(([code, sum]) => `${code} ${formatAmount(sum / 100)}`).join(' + ');
}

function saveXml(xml: string, date: string) {
  const url = URL.createObjectURL(new Blob([xml], { type: 'application/xml' }));
  const a = document.createElement('a');
  a.href = url;
  a.download = `pain001_${date}.xml`;
  document.body.appendChild(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
}

export function ExpensePaymentsPage() {
  const { t } = useI18n();
  const navigate = useNavigate();
  const { data: payments, isLoading } = useOpenPayments();
  const { data: bankAccounts } = useBankAccounts();
  const exportPayments = useExportPayments();

  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [chosenAccount, setChosenAccount] = useState('');
  const [date, setDate] = useState(today());
  const [editing, setEditing] = useState<OpenPayment | null>(null);
  const [warning, setWarning] = useState(false);

  const accounts = bankAccounts ?? [];
  const accountId = chosenAccount || (accounts.find((a) => a.is_default) ?? accounts[0])?.id || '';
  const chosen = (payments ?? []).filter((p) => !p.problem && selected.has(p.expense_id));
  const repeated = chosen.filter((p) => p.last_exported_at);

  function runExport(repeatConfirmed: boolean) {
    exportPayments.mutate(
      {
        expense_ids: chosen.map((p) => p.expense_id),
        bank_account_id: accountId,
        execution_date: date,
        repeat_confirmed: repeatConfirmed,
      },
      {
        onSuccess: (xml) => {
          saveXml(xml, date);
          setSelected(new Set());
          toast.success(t('expense_payments.exported', 'Payment file created. Upload it in your e-banking.'));
        },
        onError: (err) => toast.error(extractErrorMessage(err)),
      },
    );
  }

  return (
    <div className="space-y-4">
      <div className="flex items-center gap-2">
        <Button
          variant="ghost" size="icon" aria-label={t('common.back', 'Back')}
          onClick={() => navigate('/expenses')}
        >
          <ArrowLeft className="h-4 w-4" />
        </Button>
        <div>
          <h2 className="text-lg font-semibold">{t('expense_payments.title', 'Pay expenses')}</h2>
          <p className="text-sm text-muted-foreground">
            {t('expense_payments.hint', 'Creates a payment file (pain.001) for your e-banking. Expenses stay unpaid until the bank statement confirms the payment.')}
          </p>
        </div>
      </div>

      <Card>
        <CardContent className="flex flex-wrap items-end gap-4 py-4">
          <div className="min-w-64 flex-1">
            <Label>{t('expense_payments.from_account', 'Pay from')}</Label>
            <Select value={accountId} onValueChange={setChosenAccount}>
              <SelectTrigger className="w-full">
                <SelectValue placeholder={t('expense_payments.no_account', 'No bank account')} />
              </SelectTrigger>
              <SelectContent>
                {accounts.map((a) => (
                  <SelectItem key={a.id} value={a.id}>{a.name} — {a.iban}</SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
          <div>
            <Label htmlFor="execution-date">{t('expense_payments.date', 'Payment date')}</Label>
            <Input
              id="execution-date" type="date" min={today()} value={date}
              onChange={(e) => setDate(e.target.value)}
            />
          </div>
          <Button
            disabled={chosen.length === 0 || !accountId || !date || exportPayments.isPending}
            onClick={() => (repeated.length > 0 ? setWarning(true) : runExport(false))}
          >
            <FileOutput className="mr-1 h-4 w-4" />
            {t('expense_payments.export', 'Create payment file')}
            {chosen.length > 0 && ` (${chosen.length}: ${totals(chosen)})`}
          </Button>
        </CardContent>
      </Card>

      <Card>
        <CardContent className="p-0">
          {isLoading ? (
            <Skeleton className="m-4 h-40" />
          ) : payments && payments.length > 0 ? (
            <OpenPaymentsTable
              payments={payments} selected={selected} onSelect={setSelected} onEdit={setEditing}
            />
          ) : (
            <p className="py-8 text-center text-sm text-muted-foreground">
              {t('expense_payments.empty', 'No approved, unpaid expenses.')}
            </p>
          )}
        </CardContent>
      </Card>

      {editing && <PaymentDetailsDialog payment={editing} onClose={() => setEditing(null)} />}

      <AlertDialog open={warning} onOpenChange={setWarning}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t('expense_payments.repeat_title', 'Already exported')}</AlertDialogTitle>
            <AlertDialogDescription>
              {t('expense_payments.repeat_text', 'These expenses are already in an earlier payment file. If you upload both files, the bank pays them twice:')}{' '}
              {repeated.map((p) => p.expense_number ?? p.payee_name).join(', ')}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t('common.cancel', 'Cancel')}</AlertDialogCancel>
            <AlertDialogAction onClick={() => runExport(true)}>
              {t('expense_payments.repeat_confirm', 'Export again')}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}
