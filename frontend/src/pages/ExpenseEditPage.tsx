import { useState, useEffect } from 'react';
import { useParams, useNavigate } from 'react-router-dom';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { PaymentDetailsFields } from '@/components/expenses/PaymentDetailsFields';
import { RichTextEditor } from '@/components/ui/rich-text-editor';
import { Skeleton } from '@/components/ui/skeleton';
import {
  Select, SelectContent, SelectItem, SelectTrigger, SelectValue,
} from '@/components/ui/select';
import {
  useExpense, useUpdateExpense, useContacts, useProjects, useExpenseCategories,
  useCurrencies,
} from '@/hooks/useApi';
import { ExpenseVatSelect } from '@/components/expenses/ExpenseVatSelect';
import { useAccess } from '@/hooks/useAccess';
import { toast } from 'sonner';
import { extractErrorMessage } from '@/api/client';
import { BillReceivedField, FiledNotice } from '@/components/vat/FiledReturns';
import { useI18n } from '@/i18n';

export function ExpenseEditPage() {
  const { t } = useI18n();
  const { id } = useParams<{ id: string }>();
  const navigate = useNavigate();
  const { data, isLoading } = useExpense(id);
  const updateExpense = useUpdateExpense();
  const { isEmployee } = useAccess();
  const { data: contactsData } = useContacts({ per_page: 500 });
  const { data: projectsData } = useProjects({ per_page: 500 });
  const { data: categories } = useExpenseCategories();
  const { data: currencies } = useCurrencies();

  const contacts = contactsData?.data ?? [];
  const projects = projectsData?.data ?? [];

  const [form, setForm] = useState({
    contact_id: '',
    category_id: '',
    description: '',
    amount: '',
    currency_id: '',
    vat_rate_id: '',
    expense_date: '',
    due_date: '',
    bill_received_on: '',
    project_id: '',
    payee_iban: '',
    payment_reference: '',
  });

  useEffect(() => {
    if (data) {
      setForm({
        contact_id: data.contact_id ?? '',
        category_id: data.category_id ?? '',
        description: data.description,
        amount: data.amount,
        currency_id: data.currency_id,
        vat_rate_id: data.vat_rate_id ?? '',
        expense_date: data.expense_date,
        due_date: data.due_date ?? '',
        bill_received_on: data.bill_received_on ?? '',
        project_id: data.project_id ?? '',
        payee_iban: data.payee_iban ?? '',
        payment_reference: data.payment_reference ?? '',
      });
    }
  }, [data]);

  if (isLoading) {
    return (
      <div className="space-y-4">
        <Skeleton className="h-8 w-48" />
        <Skeleton className="h-64 w-full" />
      </div>
    );
  }

  if (!data) {
    return <p className="text-center text-muted-foreground">{t('x.expense_not_found')}</p>;
  }

  function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    updateExpense.mutate(
      {
        id: id!,
        data: {
          contact_id: form.contact_id || undefined,
          category_id: form.category_id || undefined,
          description: form.description,
          amount: parseFloat(form.amount) || 0,
          currency_id: form.currency_id,
          vat_rate_id: form.vat_rate_id || undefined,
          expense_date: form.expense_date,
          due_date: form.due_date || undefined,
          bill_received_on: form.bill_received_on || undefined,
          project_id: form.project_id || undefined,
          payee_iban: form.payee_iban,
          payment_reference: form.payment_reference,
        },
      },
      {
        onSuccess: () => {
          toast.success(t('x.expense_updated'));
          navigate(`/expenses/${id}`);
        },
        onError: (err) => toast.error(extractErrorMessage(err)),
      },
    );
  }

  return (
    <div className="space-y-4">
      <div>
        <h2 className="text-lg font-semibold">{t('x.edit_expense')} {data.expense_number}</h2>
        <p className="text-sm text-muted-foreground">{t('x.update_expense_details')}</p>
      </div>
      <Card>
        <CardHeader>
          <CardTitle className="text-base">{t('x.expense_details')}</CardTitle>
        </CardHeader>
        <CardContent>
          <form onSubmit={handleSubmit} className="space-y-4">
            <div className="grid gap-4 sm:grid-cols-2">
              <div>
                <Label>{t('x.category')}</Label>
                <Select
                  value={form.category_id}
                  onValueChange={(v) => setForm({ ...form, category_id: v })}
                >
                  <SelectTrigger><SelectValue placeholder={t('x.select_category')} /></SelectTrigger>
                  <SelectContent>
                    {(categories ?? []).filter((c) => c.is_active).map((c) => (
                      <SelectItem key={c.id} value={c.id}>{c.name}</SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>
              {!isEmployee && (
                <div>
                  <Label>{t('x.supplier_optional')}</Label>
                  <Select
                    value={form.contact_id}
                    onValueChange={(v) => setForm({ ...form, contact_id: v })}
                  >
                    <SelectTrigger><SelectValue placeholder={t('x.select_supplier')} /></SelectTrigger>
                    <SelectContent>
                      {contacts.map((c) => (
                        <SelectItem key={c.id} value={c.id}>{c.name1}</SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </div>
              )}
            </div>

            <div>
              <Label>{t('x.description')}</Label>
              <RichTextEditor
                value={form.description}
                onChange={(md) => setForm({ ...form, description: md })}
              />
            </div>

            <div className="grid gap-4 sm:grid-cols-3">
              <div>
                <Label>{t('x.amount')}</Label>
                <Input
                  type="number"
                  step="0.01"
                  min="0"
                  value={form.amount}
                  onChange={(e) => setForm({ ...form, amount: e.target.value })}
                  required
                />
              </div>
              <div>
                <Label>{t('x.currency')}</Label>
                <Select
                  value={form.currency_id}
                  onValueChange={(v) => v && setForm({ ...form, currency_id: v })}
                >
                  <SelectTrigger><SelectValue /></SelectTrigger>
                  <SelectContent>
                    {(currencies ?? []).map((c) => (
                      <SelectItem key={c.id} value={c.id}>{c.code} — {c.name}</SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>
              <div>
                <Label>{t('x.expense_date')}</Label>
                <Input
                  type="date"
                  value={form.expense_date}
                  onChange={(e) => setForm({ ...form, expense_date: e.target.value })}
                  required
                />
              </div>
            </div>

            <FiledNotice date={form.expense_date} received={form.bill_received_on} bill />

            <div className="grid gap-4 sm:grid-cols-3">
              <ExpenseVatSelect
                value={form.vat_rate_id}
                onChange={(v) => setForm({ ...form, vat_rate_id: v })}
              />
              <div>
                <Label>{t('x.due_date_optional')}</Label>
                <Input
                  type="date"
                  value={form.due_date}
                  onChange={(e) => setForm({ ...form, due_date: e.target.value })}
                />
              </div>
              <BillReceivedField value={form.bill_received_on} onChange={(v) => setForm({ ...form, bill_received_on: v })} />
              <div>
                <Label>{t('x.project_optional')}</Label>
                <Select
                  value={form.project_id}
                  onValueChange={(v) => setForm({ ...form, project_id: v })}
                >
                  <SelectTrigger><SelectValue placeholder={t('x.select_project')} /></SelectTrigger>
                  <SelectContent>
                    {projects.map((p) => (
                      <SelectItem key={p.id} value={p.id}>{p.name}</SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>
            </div>

            <PaymentDetailsFields value={form} onChange={(v) => setForm({ ...form, ...v })} />

            <div className="flex gap-2">
              <Button type="submit" disabled={updateExpense.isPending}>
                {t('x.update_expense')}
              </Button>
              <Button type="button" variant="outline" onClick={() => navigate(`/expenses/${id}`)}>
                {t('x.cancel')}
              </Button>
            </div>
          </form>
        </CardContent>
      </Card>
    </div>
  );
}
