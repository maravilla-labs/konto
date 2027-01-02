import { isoDate } from '@/lib/date';
import { useState, useEffect } from 'react';
import { useNavigate, useSearchParams } from 'react-router-dom';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { useCreateCreditNote, useIssueCreditNote, useInvoice } from '@/hooks/useApi';
import { useCurrencyCode } from '@/hooks/useCurrencyCode';
import {
  CreditNoteForm,
  emptyLine,
  toCreateLines,
  type CreditNoteFormData,
  type LineFormData,
} from '@/components/credit-note/CreditNoteForm';
import { toast } from 'sonner';
import { useI18n } from '@/i18n';
import { translate } from '@/i18n/translate';
import { extractErrorMessage } from '@/api/client';

function today(): string {
  return isoDate();
}

export function CreditNoteCreatePage() {
  const { t } = useI18n();
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();
  const invoiceId = searchParams.get('invoice_id');

  const createCreditNote = useCreateCreditNote();
  const issueCreditNote = useIssueCreditNote();
  const { isForeign } = useCurrencyCode();
  const { data: invoiceData } = useInvoice(invoiceId ?? undefined);

  const [form, setForm] = useState<CreditNoteFormData>({
    contact_id: '',
    invoice_id: '',
    issue_date: today(),
    notes: '',
    lines: [emptyLine()],
  });

  // Pre-fill from invoice if invoice_id is in URL
  useEffect(() => {
    if (invoiceData) {
      setForm({
        contact_id: invoiceData.contact_id,
        invoice_id: invoiceData.id,
        issue_date: today(),
        notes: translate('x.credit_for_invoice').replace('{number}', invoiceData.invoice_number ?? ''),
        lines: invoiceData.lines.map((l): LineFormData => ({
          description: l.description,
          quantity: l.quantity,
          unit_price: l.unit_price,
          vat_rate_id: l.vat_rate_id ?? '',
          account_id: l.account_id,
        })),
      });
    }
  }, [invoiceData]);

  function handleSaveDraft() {
    createCreditNote.mutate(
      {
        contact_id: form.contact_id,
        invoice_id: form.invoice_id || undefined,
        issue_date: form.issue_date,
        notes: form.notes || undefined,
        lines: toCreateLines(form.lines),
      },
      {
        onSuccess: (res) => {
          toast.success(t('x.credit_note_saved_as_draft'));
          navigate(`/credit-notes/${res.data.id}`);
        },
        onError: (err) => toast.error(extractErrorMessage(err)),
      },
    );
  }

  function handleSaveAndIssue() {
    createCreditNote.mutate(
      {
        contact_id: form.contact_id,
        invoice_id: form.invoice_id || undefined,
        issue_date: form.issue_date,
        notes: form.notes || undefined,
        lines: toCreateLines(form.lines),
      },
      {
        onSuccess: (res) => {
          if (isForeign(res.data.currency_id)) {
            navigate(`/credit-notes/${res.data.id}`, { state: { issue: true } });
            return;
          }
          issueCreditNote.mutate({ id: res.data.id }, {
            onSuccess: () => {
              toast.success(t('x.credit_note_created_and_issued'));
              navigate(`/credit-notes/${res.data.id}`);
            },
            onError: (err) => {
              toast.error(`${t('x.credit_note_created_but_failed_to_issue')} — ${extractErrorMessage(err)}`);
              navigate(`/credit-notes/${res.data.id}`);
            },
          });
        },
        onError: (err) => toast.error(extractErrorMessage(err)),
      },
    );
  }

  return (
    <div className="space-y-4">
      <div>
        <h2 className="text-lg font-semibold">{t('x.new_credit_note')}</h2>
        <p className="text-sm text-muted-foreground">{t('x.create_a_new_credit_note')}</p>
      </div>
      <Card>
        <CardHeader>
          <CardTitle className="text-base">{t('x.credit_note_details')}</CardTitle>
        </CardHeader>
        <CardContent>
          <CreditNoteForm
            form={form}
            setForm={setForm}
            onSubmit={handleSaveDraft}
            isPending={createCreditNote.isPending}
            submitLabel={translate('x.save_as_draft')}
            secondaryAction={{
              label: t('x.save_issue'),
              onClick: handleSaveAndIssue,
              isPending: createCreditNote.isPending || issueCreditNote.isPending,
            }}
          />
        </CardContent>
      </Card>
    </div>
  );
}
