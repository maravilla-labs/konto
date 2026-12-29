import {
  AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription,
  AlertDialogFooter, AlertDialogHeader, AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { useI18n } from '@/i18n';
import type { OpenPayment } from '@/types/expense-payment';

interface Props {
  payments: OpenPayment[];
  onCancel: () => void;
  onConfirm: () => void;
}

/** Shows approved and current IBAN of each payment before it goes elsewhere. */
export function IbanWarning({ payments, onCancel, onConfirm }: Props) {
  const { t } = useI18n();
  return (
    <AlertDialog open onOpenChange={(open) => !open && onCancel()}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{t('expense_payments.iban_title', 'Not the approved IBAN')}</AlertDialogTitle>
          <AlertDialogDescription>
            {t('expense_payments.iban_text', 'These payments go to an IBAN that was not there at approval. Changed bank details are a common fraud: check them with the payee, using contact details you already had.')}
          </AlertDialogDescription>
        </AlertDialogHeader>
        <ul className="max-h-72 space-y-3 overflow-y-auto text-sm">
          {payments.map((p) => (
            <li key={p.expense_id}>
              <p className="font-medium">{[p.expense_number, p.payee_name].filter(Boolean).join(' · ')}</p>
              <p>
                {t('expense_payments.iban_approved', 'Approved')}:{' '}
                {p.approved_iban
                  ? <span className="font-mono">{p.approved_iban}</span>
                  : t('expense_payments.iban_unapproved', 'No IBAN at approval')}
              </p>
              <p>
                {t('expense_payments.iban_now', 'Now')}: <span className="font-mono">{p.iban}</span>
              </p>
            </li>
          ))}
        </ul>
        <AlertDialogFooter>
          <AlertDialogCancel>{t('common.cancel', 'Cancel')}</AlertDialogCancel>
          <AlertDialogAction onClick={onConfirm}>
            {t('expense_payments.iban_confirm', 'IBAN checked, pay to it')}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}

export function RepeatWarning({ payments, onCancel, onConfirm }: Props) {
  const { t } = useI18n();
  return (
    <AlertDialog open onOpenChange={(open) => !open && onCancel()}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{t('expense_payments.repeat_title', 'Already exported')}</AlertDialogTitle>
          <AlertDialogDescription>
            {t('expense_payments.repeat_text', 'These expenses are already in an earlier payment file. If you upload both files, the bank pays them twice:')}{' '}
            {payments.map((p) => p.expense_number ?? p.payee_name).join(', ')}
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>{t('common.cancel', 'Cancel')}</AlertDialogCancel>
          <AlertDialogAction onClick={onConfirm}>
            {t('expense_payments.repeat_confirm', 'Export again')}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
