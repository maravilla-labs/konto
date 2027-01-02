import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import {
  Select, SelectContent, SelectItem, SelectTrigger, SelectValue,
} from '@/components/ui/select';
import { useAccounts, useCurrencies } from '@/hooks/useApi';
import { useBankAccounts } from '@/hooks/useSettingsApi';
import { useI18n } from '@/i18n';
import type { PayExpenseData } from '@/types/expense';
import { showAccountNumber } from '@/lib/books';

export function PayExpenseDialog({ title, open, onOpenChange, currencyId, isPending, onConfirm }: {
  /** Said instead of "mark as paid", e.g. for a difference. */
  title?: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  currencyId: string;
  isPending: boolean;
  onConfirm: (data: PayExpenseData) => void;
}) {
  const { t } = useI18n();
  const [accountId, setAccountId] = useState('');
  const [date, setDate] = useState(() => new Date().toLocaleDateString('sv-SE'));
  const [actual, setActual] = useState('');
  const { data: accountsData } = useAccounts({ per_page: 500 });
  const { data: bankAccounts } = useBankAccounts();
  const { data: currencies } = useCurrencies();

  const accounts = (accountsData?.data ?? []).filter(
    (a) => a.account_type === 'asset' && a.account_class === 'cash',
  );
  const base = (currencies ?? []).find((c) => c.is_primary);
  const paidFrom = (bankAccounts ?? []).find((b) => b.account_id === accountId)?.currency_id ?? base?.id;
  // The rate the bank used is only known from what left the account.
  const converts = !!accountId && paidFrom !== currencyId && currencyId !== base?.id;

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <DialogHeader><DialogTitle>{title ?? t('expenses.pay_title')}</DialogTitle></DialogHeader>
        <div className="space-y-4">
          <div>
            <Label>{t('vat.payment_date')}</Label>
            <Input type="date" value={date} onChange={(e) => setDate(e.target.value)} />
          </div>
          <div>
            <Label>{t('expenses.pay_account')}</Label>
            <Select value={accountId} onValueChange={setAccountId}>
              <SelectTrigger><SelectValue placeholder={t('expenses.pay_account')} /></SelectTrigger>
              <SelectContent>
                {accounts.map((a) => (
                  <SelectItem key={a.id} value={a.id}>{showAccountNumber(a.number)} — {a.name}</SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
          {converts && (
            <div>
              <Label>{t('expenses.pay_actual')} ({base?.code})</Label>
              <Input
                type="number" step="0.01" min="0" value={actual}
                onChange={(e) => setActual(e.target.value)}
              />
              <p className="mt-1 text-xs text-muted-foreground">{t('expenses.pay_actual_hint')}</p>
            </div>
          )}
          <Button
            className="w-full"
            disabled={isPending || !accountId || !date || (converts && !(parseFloat(actual) > 0))}
            onClick={() => onConfirm({
              payment_account_id: accountId,
              payment_date: date,
              actual_base_amount: converts ? actual : undefined,
            })}
          >
            {t('expenses.pay_confirm')}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
