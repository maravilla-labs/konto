import { AccountPicker, type PickableAccount } from '@/components/ui/AccountPicker';
import { failureText } from '@/api/client';
import { useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { payrollDebtsApi } from '@/api/payroll-corrections';
import { useI18n } from '@/i18n';

const today = () => {
  const now = new Date();
  return new Date(now.getTime() - now.getTimezoneOffset() * 60_000).toISOString().slice(0, 10);
};

const isMoney = (a: PickableAccount) => a.number >= 1000 && a.number < 1060;

/** Money an employee paid back, booked from bank or cash to account 1091. */
export function RepaymentDialog({ id, name, owed, onClose }: { id: string; name: string; owed: number; onClose: () => void }) {
  const { t } = useI18n();
  const qc = useQueryClient();

  const [paidOn, setPaidOn] = useState(today);
  const [accountId, setAccountId] = useState('');
  const [amount, setAmount] = useState(String(owed));
  const save = useMutation({
    mutationFn: () => payrollDebtsApi.repay(id, { paid_on: paidOn, account_id: accountId, amount: Number(amount) }),
    onSuccess: () => {
      toast.success(t('debt.repaid'));
      qc.invalidateQueries();
      onClose();
    },
    onError: (err) => toast.error(failureText(err, t('debt.repay_failed'))),
  });

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-w-md">
        <DialogHeader><DialogTitle>{t('debt.paid_back')}: {name}</DialogTitle></DialogHeader>
        <div className="space-y-1.5">
          <Label htmlFor="repaid-on">{t('debt.paid_on')}</Label>
          <Input id="repaid-on" type="date" value={paidOn} onChange={(e) => setPaidOn(e.target.value)} />
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="repaid-account">{t('debt.account')}</Label>
          <AccountPicker id="repaid-account" value={accountId} onChange={setAccountId} filter={isMoney} />
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="repaid-amount">{t('debt.amount')}</Label>
          <Input id="repaid-amount" type="number" min={0} max={owed} step="0.05" value={amount} onChange={(e) => setAmount(e.target.value)} />
        </div>
        <Button disabled={save.isPending || !accountId || !paidOn || !(Number(amount) > 0)} onClick={() => save.mutate()}>
          {t('debt.book')}
        </Button>
      </DialogContent>
    </Dialog>
  );
}
