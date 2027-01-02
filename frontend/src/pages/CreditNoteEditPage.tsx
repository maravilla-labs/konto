import { failureText } from '@/api/client';
import { useState, useEffect } from 'react';
import { useParams, useNavigate } from 'react-router-dom';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { Skeleton } from '@/components/ui/skeleton';
import { useCreditNote, useUpdateCreditNote } from '@/hooks/useApi';
import {
  CreditNoteForm,
  toCreateLines,
  type CreditNoteFormData,
  type LineFormData,
} from '@/components/credit-note/CreditNoteForm';
import { toast } from 'sonner';
import { useI18n } from '@/i18n';
import { translate } from '@/i18n/translate';

export function CreditNoteEditPage() {
  const { t } = useI18n();
  const { id } = useParams<{ id: string }>();
  const navigate = useNavigate();
  const { data, isLoading } = useCreditNote(id);
  const updateCreditNote = useUpdateCreditNote();

  const [form, setForm] = useState<CreditNoteFormData>({
    contact_id: '',
    invoice_id: '',
    issue_date: '',
    notes: '',
    lines: [{ description: '', quantity: '1', unit_price: '', vat_rate_id: '', account_id: '' }],
  });

  useEffect(() => {
    if (data) {
      setForm({
        contact_id: data.contact_id,
        invoice_id: data.invoice_id ?? '',
        issue_date: data.issue_date,
        notes: data.notes ?? '',
        lines: data.lines.map((l): LineFormData => ({
          description: l.description,
          quantity: l.quantity,
          unit_price: l.unit_price,
          vat_rate_id: l.vat_rate_id ?? '',
          account_id: l.account_id,
        })),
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
    return <p className="text-center text-muted-foreground">{t('x.credit_note_not_found')}</p>;
  }

  if (data.status !== 'draft') {
    return <p className="text-center text-muted-foreground">{t('x.only_draft_credit_notes_can_be_edited')}</p>;
  }

  function handleUpdate() {
    updateCreditNote.mutate(
      {
        id: id!,
        data: {
          contact_id: form.contact_id,
          invoice_id: form.invoice_id || undefined,
          issue_date: form.issue_date,
          notes: form.notes || undefined,
          lines: toCreateLines(form.lines),
        },
      },
      {
        onSuccess: () => {
          toast.success(t('x.credit_note_updated'));
          navigate(`/credit-notes/${id}`);
        },
        onError: (err) => toast.error(failureText(err, t('x.failed_to_update_credit_note'))),
      },
    );
  }

  return (
    <div className="space-y-4">
      <div>
        <h2 className="text-lg font-semibold">
          {t('x.edit_credit_note')} {data.credit_note_number ?? t('x.draft_2')}
        </h2>
        <p className="text-sm text-muted-foreground">{t('x.modify_credit_note_details')}</p>
      </div>
      <Card>
        <CardHeader>
          <CardTitle className="text-base">{t('x.credit_note_details')}</CardTitle>
        </CardHeader>
        <CardContent>
          <CreditNoteForm
            form={form}
            setForm={setForm}
            onSubmit={handleUpdate}
            isPending={updateCreditNote.isPending}
            submitLabel={translate('x.save_changes')}
          />
        </CardContent>
      </Card>
    </div>
  );
}
