import { useState } from 'react';
import { toast } from 'sonner';
import { AccountPicker } from '@/components/ui/AccountPicker';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { useManualMatch, useOpenItems } from '@/hooks/useBankingApi';
import { useAccess } from '@/hooks/useAccess';
import { useI18n } from '@/i18n';
import { bankError } from '@/lib/bank-error';
import type { BankSuggestion, TransactionSuggestions } from '@/types/bank-transaction';
import { BankAmount } from './BankAmount';
import { SuggestionText } from './SuggestionText';

const MOST = 50;

type Kind = 'suggestions' | 'invoice' | 'expense' | 'salary' | 'account';

function belongs(item: BankSuggestion, kind: Kind) {
  return kind === 'salary' ? item.target_type === 'payout' || item.target_type === 'payroll_run' : item.target_type === kind;
}

/** Choose what a bank transaction belongs to. */
export function MatchDialog({ open, onClose }: { open: TransactionSuggestions; onClose: () => void }) {
  const { t } = useI18n();
  const { role } = useAccess();
  const { transaction, suggestions } = open;
  const incoming = parseFloat(transaction.amount) > 0;
  const [kind, setKind] = useState<Kind>(suggestions.length ? 'suggestions' : incoming ? 'invoice' : 'expense');
  const [search, setSearch] = useState('');
  const [chosen, setChosen] = useState<BankSuggestion | null>(null);
  const [accountId, setAccountId] = useState('');
  const [differenceId, setDifferenceId] = useState('');
  const [settles, setSettles] = useState('');
  const items = useOpenItems();
  const match = useManualMatch();

  // Salaries are paid by administrators only, here as in payroll.
  const kinds: Kind[] = [
    ...(suggestions.length ? ['suggestions' as const] : []),
    ...(incoming ? ['invoice' as const] : ['expense' as const, ...(role === 'admin' ? ['salary' as const] : [])]),
    'account',
  ];
  const words = search.toLowerCase().split(/\s+/).filter(Boolean);
  const listed = kind === 'suggestions'
    ? suggestions
    : (items.data ?? []).filter((item) => belongs(item, kind))
      .filter((item) => words.every((word) => `${item.label} ${item.open_amount}`.toLowerCase().includes(word)));

  const title = (value: Kind) =>
    value === 'suggestions' ? t('bank.suggestions') : t(value === 'salary' ? 'bank.type_payout' : `bank.type_${value}`);

  const change = (value: string) => {
    setKind(value as Kind);
    setChosen(null);
    setAccountId('');
    setDifferenceId('');
    setSettles('');
  };

  const canDiffer = chosen && ['invoice', 'expense'].includes(chosen.target_type);

  // Money in another currency than the invoice may pay only part of it.
  const converts = chosen?.target_type === 'invoice' && chosen.currency !== null && chosen.currency !== transaction.currency;

  const save = async () => {
    const target = kind === 'account' ? { target_type: 'account' as const, target_id: accountId } : chosen;
    if (!target) return;
    try {
      await match.mutateAsync({
        id: transaction.id,
        data: {
          target_type: target.target_type,
          target_id: target.target_id,
          ...(canDiffer && differenceId ? { difference_account_id: differenceId } : {}),
          ...(converts && settles.trim() ? { settles: settles.trim().replace(',', '.') } : {}),
        },
      });
      toast.success(t('bank.done'));
      onClose();
    } catch (error) {
      toast.error(bankError(error));
    }
  };

  return (
    <Dialog open onOpenChange={(next) => { if (!next) onClose(); }}>
      <DialogContent className="sm:max-w-xl">
        <DialogHeader>
          <DialogTitle>{t('bank.dialog_title')}</DialogTitle>
        </DialogHeader>
        <div className="flex items-start justify-between gap-4 rounded-lg border p-3 text-sm">
          <div className="min-w-0">
            <p className="font-medium">{transaction.counterparty_name ?? transaction.description}</p>
            <p className="break-words text-muted-foreground">
              {transaction.transaction_date} · {transaction.reference ?? transaction.description}
            </p>
          </div>
          <BankAmount amount={transaction.amount} currency={transaction.currency} />
        </div>

        <Tabs value={kind} onValueChange={change} className="min-w-0">
          <TabsList>
            {kinds.map((value) => <TabsTrigger key={value} value={value}>{title(value)}</TabsTrigger>)}
          </TabsList>
          <TabsContent value={kind} className="space-y-3">
            {kind === 'account' ? (
              <>
                <AccountPicker value={accountId} onChange={setAccountId} placeholder={t('bank.pick_account')} />
                <p className="text-xs text-muted-foreground">{t('bank.account_hint')}</p>
              </>
            ) : (
              <>
                {kind !== 'suggestions' && (
                  <Input value={search} onChange={(e) => setSearch(e.target.value)} placeholder={t('bank.search')} aria-label={t('bank.search')} />
                )}
                <div className="max-h-64 space-y-1 overflow-y-auto" role="radiogroup" aria-label={title(kind)}>
                  {listed.slice(0, MOST).map((item) => {
                    const active = chosen?.target_id === item.target_id;
                    return (
                      <button
                        key={`${item.target_type}-${item.target_id}`}
                        type="button"
                        role="radio"
                        aria-checked={active}
                        className={`flex w-full rounded-md border px-3 py-2 text-sm hover:bg-muted ${active ? 'border-primary bg-muted' : ''}`}
                        onClick={() => setChosen(item)}
                      >
                        <SuggestionText item={item} />
                      </button>
                    );
                  })}
                  {listed.length === 0 && (
                    <p className="py-4 text-center text-sm text-muted-foreground">
                      {t(items.isLoading ? 'bank.loading' : 'bank.nothing_found')}
                    </p>
                  )}
                </div>
              </>
            )}
            {converts && (
              <div className="space-y-1">
                <Label htmlFor="settles">{t('rates.settles').replace('{currency}', chosen?.currency ?? '')}</Label>
                <Input id="settles" inputMode="decimal" value={settles} onChange={(e) => setSettles(e.target.value)} />
                <p className="text-xs text-muted-foreground">{t('rates.settles_hint')}</p>
              </div>
            )}
            {canDiffer && (
              <div className="space-y-1">
                <Label>{t('bank.difference_account')}</Label>
                <AccountPicker value={differenceId} onChange={setDifferenceId} placeholder={t('bank.pick_account')} />
                <p className="text-xs text-muted-foreground">{t('bank.difference_hint')}</p>
              </div>
            )}
          </TabsContent>
        </Tabs>

        <DialogFooter>
          <Button variant="outline" onClick={onClose}>{t('common.cancel')}</Button>
          <Button onClick={save} disabled={match.isPending || !(kind === 'account' ? accountId : chosen)}>{t('bank.match')}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
