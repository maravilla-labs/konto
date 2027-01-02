import { isoDate } from '@/lib/date';
import { useState } from 'react';
import { useCurrencyExchanges, useRecordTransfer } from '@/hooks/useApi';
import { useBankAccounts } from '@/hooks/useSettingsApi';
import { Card, CardContent } from '@/components/ui/card';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Skeleton } from '@/components/ui/skeleton';
import {
  Dialog, DialogContent, DialogHeader, DialogTitle, DialogTrigger,
} from '@/components/ui/dialog';
import {
  Select, SelectContent, SelectItem, SelectTrigger, SelectValue,
} from '@/components/ui/select';
import {
  Table, TableBody, TableCell, TableHead, TableHeader, TableRow,
} from '@/components/ui/table';
import { Plus } from 'lucide-react';
import { toast } from 'sonner';
import { extractErrorMessage } from '@/api/client';
import { useI18n } from '@/i18n';

export function CurrencyExchangesPage() {
  const { t } = useI18n();
  const { data, isLoading } = useCurrencyExchanges();
  const { data: bankAccountsData } = useBankAccounts();
  const recordTransfer = useRecordTransfer();
  const [open, setOpen] = useState(false);
  const [form, setForm] = useState({
    from_bank_account_id: '',
    to_bank_account_id: '',
    from_amount: '',
    to_amount: '',
    date: isoDate(),
    notes: '',
  });

  const exchanges = data?.data ?? [];
  const bankAccounts = bankAccountsData ?? [];
  const bankAccountName = (id: string) => bankAccounts.find((a) => a.id === id)?.name ?? id;

  const fromAmountNum = parseFloat(form.from_amount);
  const toAmountNum = parseFloat(form.to_amount);
  const achievedRate = fromAmountNum > 0 && toAmountNum > 0 ? toAmountNum / fromAmountNum : null;

  function handleCreate() {
    recordTransfer.mutate(
      {
        from_bank_account_id: form.from_bank_account_id,
        to_bank_account_id: form.to_bank_account_id,
        from_amount: form.from_amount,
        to_amount: form.to_amount,
        date: form.date,
        notes: form.notes || undefined,
      },
      {
        onSuccess: () => {
          toast.success(t('x.currency_exchange_recorded'));
          setOpen(false);
          setForm({
            from_bank_account_id: '', to_bank_account_id: '',
            from_amount: '', to_amount: '', date: isoDate(), notes: '',
          });
        },
        onError: (err) => toast.error(extractErrorMessage(err)),
      },
    );
  }

  const canSubmit = form.from_bank_account_id
    && form.to_bank_account_id
    && form.from_bank_account_id !== form.to_bank_account_id
    && fromAmountNum > 0
    && toAmountNum > 0;

  return (
    <div className="space-y-4">
      <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <div>
          <h2 className="text-lg font-semibold">{t('x.currency_exchanges')}</h2>
          <p className="text-sm text-muted-foreground">
            {t('x.record_transfers_between_bank_accounts_o')}
          </p>
        </div>
        <Dialog open={open} onOpenChange={setOpen}>
          <DialogTrigger asChild>
            <Button size="sm">
              <Plus className="mr-1 h-4 w-4" /> {t('x.record_transfer')}
            </Button>
          </DialogTrigger>
          <DialogContent>
            <DialogHeader>
              <DialogTitle>{t('x.record_currency_exchange')}</DialogTitle>
            </DialogHeader>
            <div className="space-y-4">
              <div className="grid grid-cols-2 gap-4">
                <div>
                  <Label>{t('x.from_account')}</Label>
                  <Select
                    value={form.from_bank_account_id}
                    onValueChange={(v) => setForm({ ...form, from_bank_account_id: v })}
                  >
                    <SelectTrigger><SelectValue placeholder={t('x.select')} /></SelectTrigger>
                    <SelectContent>
                      {bankAccounts.map((a) => (
                        <SelectItem key={a.id} value={a.id}>{a.name}</SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </div>
                <div>
                  <Label>{t('x.to_account')}</Label>
                  <Select
                    value={form.to_bank_account_id}
                    onValueChange={(v) => setForm({ ...form, to_bank_account_id: v })}
                  >
                    <SelectTrigger><SelectValue placeholder={t('x.select')} /></SelectTrigger>
                    <SelectContent>
                      {bankAccounts.map((a) => (
                        <SelectItem key={a.id} value={a.id}>{a.name}</SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </div>
              </div>
              <div className="grid grid-cols-2 gap-4">
                <div>
                  <Label>{t('x.amount_sent')}</Label>
                  <Input
                    type="number" step="0.01"
                    value={form.from_amount}
                    onChange={(e) => setForm({ ...form, from_amount: e.target.value })}
                    placeholder="0.00"
                  />
                </div>
                <div>
                  <Label>{t('x.amount_received')}</Label>
                  <Input
                    type="number" step="0.01"
                    value={form.to_amount}
                    onChange={(e) => setForm({ ...form, to_amount: e.target.value })}
                    placeholder="0.00"
                  />
                </div>
              </div>
              {achievedRate && (
                <p className="text-sm text-muted-foreground">
                  {t('x.achieved_rate')} <span className="font-mono">{achievedRate.toFixed(6)}</span>
                </p>
              )}
              <div>
                <Label>{t('x.date')}</Label>
                <Input
                  type="date"
                  value={form.date}
                  onChange={(e) => setForm({ ...form, date: e.target.value })}
                />
              </div>
              <div>
                <Label>{t('x.notes_optional')}</Label>
                <Input
                  value={form.notes}
                  onChange={(e) => setForm({ ...form, notes: e.target.value })}
                  placeholder={t('x.e_g_wire_transfer_reference')}
                />
              </div>
              <Button onClick={handleCreate} className="w-full" disabled={!canSubmit || recordTransfer.isPending}>
                {t('x.record_transfer')}
              </Button>
            </div>
          </DialogContent>
        </Dialog>
      </div>

      <Card>
        <CardContent className="p-0">
          {isLoading ? (
            <div className="space-y-2 p-4">
              {Array.from({ length: 3 }).map((_, i) => (
                <Skeleton key={i} className="h-10 w-full" />
              ))}
            </div>
          ) : exchanges.length > 0 ? (
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>{t('x.date')}</TableHead>
                  <TableHead>{t('x.from')}</TableHead>
                  <TableHead className="text-right">{t('x.amount_sent')}</TableHead>
                  <TableHead>{t('x.to')}</TableHead>
                  <TableHead className="text-right">{t('x.amount_received')}</TableHead>
                  <TableHead className="hidden sm:table-cell">{t('x.notes_2')}</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {exchanges.map((ex) => (
                  <TableRow key={ex.id}>
                    <TableCell className="font-mono text-sm">{ex.date}</TableCell>
                    <TableCell>{bankAccountName(ex.from_bank_account_id)}</TableCell>
                    <TableCell className="text-right font-mono text-sm">{ex.from_amount}</TableCell>
                    <TableCell>{bankAccountName(ex.to_bank_account_id)}</TableCell>
                    <TableCell className="text-right font-mono text-sm">{ex.to_amount}</TableCell>
                    <TableCell className="hidden sm:table-cell text-muted-foreground">{ex.notes ?? '—'}</TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          ) : (
            <p className="py-8 text-center text-sm text-muted-foreground">
              {t('x.no_currency_exchanges_recorded_yet')}
            </p>
          )}
        </CardContent>
      </Card>
    </div>
  );
}
