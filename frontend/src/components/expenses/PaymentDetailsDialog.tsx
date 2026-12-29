import { useState } from 'react';
import { toast } from 'sonner';
import { extractErrorMessage } from '@/api/client';
import { Button } from '@/components/ui/button';
import {
  Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle,
} from '@/components/ui/dialog';
import { useUpdatePaymentDetails } from '@/hooks/useExpensePayments';
import { useI18n } from '@/i18n';
import type { OpenPayment } from '@/types/expense-payment';
import { PaymentDetailsFields } from './PaymentDetailsFields';

interface Props {
  payment: OpenPayment;
  onClose: () => void;
}

export function PaymentDetailsDialog({ payment, onClose }: Props) {
  const { t } = useI18n();
  const update = useUpdatePaymentDetails();
  const [details, setDetails] = useState({
    payee_iban: payment.payee_iban ?? '',
    payment_reference: payment.payment_reference ?? '',
  });

  function handleSave() {
    update.mutate(
      { expenseId: payment.expense_id, data: details },
      {
        onSuccess: () => {
          toast.success(t('common.saved', 'Saved'));
          onClose();
        },
        onError: (err) => toast.error(extractErrorMessage(err)),
      },
    );
  }

  return (
    <Dialog open onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>
            {t('expense_payments.details', 'Payment details')} {payment.expense_number}
          </DialogTitle>
        </DialogHeader>
        <PaymentDetailsFields value={details} onChange={setDetails} />
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>{t('common.cancel', 'Cancel')}</Button>
          <Button onClick={handleSave} disabled={update.isPending}>{t('common.save', 'Save')}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
