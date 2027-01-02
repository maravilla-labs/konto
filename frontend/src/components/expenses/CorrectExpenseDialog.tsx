import { useState } from 'react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { useContacts, useCurrencies, useExpenseCategories, useProjects } from '@/hooks/useApi';
import { useCorrectExpense, usePreviewCorrection } from '@/hooks/useExpenseCorrections';
import { extractErrorMessage } from '@/api/client';
import { useI18n } from '@/i18n';
import { ExpenseVatSelect } from './ExpenseVatSelect';
import { CorrectionPreview } from './CorrectionPreview';
import { Choice, YesNo } from './CorrectionFields';
import type { ExpenseDetail } from '@/types/expense';
import type { CorrectExpense, CorrectionPreviewData } from '@/types/expense-correction';

/** Mounted only while open, so the fields start from the expense as it is. */
export function CorrectExpenseDialog({ expense, suggestedTotal, onClose }: {
  expense: ExpenseDetail;
  suggestedTotal: string | null;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const [amount, setAmount] = useState(suggestedTotal ?? String(expense.total));
  const [includesVat, setIncludesVat] = useState(true);
  const [vatRate, setVatRate] = useState(expense.vat_rate_id ?? '');
  const [category, setCategory] = useState(expense.category_id ?? '');
  const [contact, setContact] = useState(expense.contact_id ?? '');
  const [project, setProject] = useState(expense.project_id ?? '');
  const [currency, setCurrency] = useState(expense.currency_id);
  const [date, setDate] = useState(expense.expense_date);
  const [description, setDescription] = useState(expense.description);
  const [filed, setFiled] = useState<boolean>();
  const [bankPaid, setBankPaid] = useState<boolean>();
  const [actual, setActual] = useState('');
  const [preview, setPreview] = useState<CorrectionPreviewData>();
  const { data: categories } = useExpenseCategories();
  const { data: contacts } = useContacts({ per_page: 500 });
  const { data: projects } = useProjects({ per_page: 500 });
  const { data: currencies } = useCurrencies();
  const previewing = usePreviewCorrection(expense.id);
  const correcting = useCorrectExpense(expense.id);
  const base = currencies?.find((c) => c.is_primary);

  function request(answers: { filed?: boolean; bankPaid?: boolean }): CorrectExpense {
    // An untouched amount is left out: the total of the receipt stays.
    const changed = amount !== String(expense.total) || !includesVat;
    return {
      ...(changed ? { amount, amount_includes_vat: includesVat } : {}),
      vat_rate_id: vatRate || null,
      category_id: category || null,
      contact_id: contact || null,
      project_id: project || null,
      currency_id: currency,
      expense_date: date,
      description,
      vat_return_filed: answers.filed,
      bank_paid_new_total: answers.bankPaid,
      actual_base_amount: actual || undefined,
    };
  }

  function show(answers = { filed, bankPaid }) {
    previewing.mutate(request(answers), {
      onSuccess: setPreview,
      onError: (err) => toast.error(extractErrorMessage(err)),
    });
  }

  function confirm() {
    correcting.mutate(request({ filed, bankPaid }), {
      onSuccess: () => { toast.success(t('correct.done')); onClose(); },
      onError: (err) => toast.error(extractErrorMessage(err)),
    });
  }

  // Questions stay on screen after they were answered.
  const askVat = preview?.needs_vat_answer || filed !== undefined;
  const askBank = preview?.needs_bank_answer || bankPaid !== undefined;
  const ready = preview && !preview.needs_vat_answer && !preview.needs_bank_answer && !previewing.isPending;

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-h-[90vh] overflow-y-auto sm:max-w-xl">
        <DialogHeader><DialogTitle>{t('correct.title')} {expense.expense_number}</DialogTitle></DialogHeader>
        {!preview ? (
          <div className="space-y-3">
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 [&>div]:min-w-0 [&_[role=combobox]]:w-full">
              <div>
                <Label>{t('correct.amount')}</Label>
                <Input type="number" step="0.01" min="0" value={amount} onChange={(e) => setAmount(e.target.value)} />
              </div>
              <Choice
                label={t('correct.amount_is')} value={includesVat ? 'gross' : 'net'}
                onChange={(v) => setIncludesVat(v === 'gross')}
                options={[['gross', t('correct.with_vat')], ['net', t('correct.without_vat')]]}
              />
              <ExpenseVatSelect value={vatRate} onChange={setVatRate} />
              <Choice label={t('correct.category')} value={category} onChange={setCategory} none
                options={(categories ?? []).map((c) => [c.id, c.name])} />
              <Choice label={t('correct.supplier')} value={contact} onChange={setContact} none
                options={(contacts?.data ?? []).map((c) => [c.id, c.name1])} />
              <Choice label={t('correct.project')} value={project} onChange={setProject} none
                options={(projects?.data ?? []).map((p) => [p.id, p.name])} />
              <Choice label={t('correct.currency')} value={currency} onChange={setCurrency}
                options={(currencies ?? []).map((c) => [c.id, c.code])} />
              <div>
                <Label>{t('correct.date')}</Label>
                <Input type="date" value={date} onChange={(e) => setDate(e.target.value)} />
              </div>
            </div>
            <div>
              <Label>{t('correct.description')}</Label>
              <Input value={description} onChange={(e) => setDescription(e.target.value)} />
            </div>
            <div className="flex justify-end">
              <Button onClick={() => show()} disabled={previewing.isPending || !amount}>{t('correct.preview')}</Button>
            </div>
          </div>
        ) : (
          <div className="space-y-3">
            <CorrectionPreview preview={preview} />
            {askVat && (
              <YesNo question={t('correct.ask_vat_filed')} value={filed}
                onChange={(v) => { setFiled(v); show({ filed: v, bankPaid }); }} />
            )}
            {askBank && (
              <YesNo question={t('correct.ask_bank_paid')} value={bankPaid}
                onChange={(v) => { setBankPaid(v); show({ filed, bankPaid: v }); }} />
            )}
            {expense.status === 'paid' && currency !== base?.id && (
              <div>
                <Label>{t('expenses.pay_actual')} ({base?.code})</Label>
                <Input type="number" step="0.01" min="0" value={actual}
                  onChange={(e) => setActual(e.target.value)} onBlur={() => show()} />
              </div>
            )}
            <div className="flex justify-between">
              <Button variant="outline" onClick={() => setPreview(undefined)}>{t('correct.back')}</Button>
              <Button onClick={confirm} disabled={!ready || correcting.isPending}>{t('correct.confirm')}</Button>
            </div>
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}
