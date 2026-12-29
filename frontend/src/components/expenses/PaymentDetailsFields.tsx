import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { useI18n } from '@/i18n';
import type { PaymentDetails } from '@/types/expense-payment';

interface Props {
  value: PaymentDetails;
  onChange: (value: PaymentDetails) => void;
}

/** IBAN and reference as printed on the bill. */
export function PaymentDetailsFields({ value, onChange }: Props) {
  const { t } = useI18n();
  return (
    <div className="grid gap-4 sm:grid-cols-2">
      <div>
        <Label htmlFor="payee-iban">{t('expense_payments.bill_iban', 'IBAN on the bill')}</Label>
        <Input
          id="payee-iban"
          className="font-mono"
          value={value.payee_iban}
          onChange={(e) => onChange({ ...value, payee_iban: e.target.value })}
        />
        <p className="mt-1 text-xs text-muted-foreground">
          {t('expense_payments.bill_iban_hint', "Leave empty to use the supplier's IBAN.")}
        </p>
      </div>
      <div>
        <Label htmlFor="payment-reference">
          {t('expense_payments.reference', 'Reference or message')}
        </Label>
        <Input
          id="payment-reference"
          className="font-mono"
          value={value.payment_reference}
          onChange={(e) => onChange({ ...value, payment_reference: e.target.value })}
        />
        <p className="mt-1 text-xs text-muted-foreground">
          {t('expense_payments.reference_hint', 'QR reference, creditor reference (RF…) or invoice number.')}
        </p>
      </div>
    </div>
  );
}
