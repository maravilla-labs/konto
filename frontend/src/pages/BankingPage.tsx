import { useBankAccounts } from '@/hooks/useSettingsApi';
import { useRef, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { ArrowRightLeft, Undo2, Upload, Wand2 } from 'lucide-react';
import { toast } from 'sonner';
import { BankAccountSelect } from '@/components/banking/BankAccountSelect';
import { BankAmount } from '@/components/banking/BankAmount';
import { BankStatusBar } from '@/components/banking/BankStatusBar';
import { MatchedWith } from '@/components/banking/MatchedWith';
import { useUndo } from '@/components/banking/useUndo';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card, CardContent } from '@/components/ui/card';
import { Pagination } from '@/components/ui/pagination';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table';
import { useAccess } from '@/hooks/useAccess';
import { useAutoMatch, useBankTransactions, useImportStatement } from '@/hooks/useBankingApi';
import { useI18n } from '@/i18n';
import { bankError } from '@/lib/bank-error';
import { confirmAction } from '@/lib/confirm';
import type { BankTransactionStatus } from '@/types/bank-transaction';

const PER_PAGE = 25;

const STATUSES: Record<BankTransactionStatus, string> = {
  unmatched: 'bg-yellow-100 text-yellow-800',
  matched: 'bg-green-100 text-green-800',
  ignored: 'bg-gray-100 text-gray-800',
};

export function BankingPage() {
  const { t } = useI18n();
  const navigate = useNavigate();
  const { canKeepBooks } = useAccess();
  const [bankAccountId, setBankAccountId] = useState('');
  // With a single bank account there is nothing to choose before matching.
  const { data: bankAccounts } = useBankAccounts();
  const matchAccountId = bankAccountId || (bankAccounts?.length === 1 ? bankAccounts[0].id : '');
  const [status, setStatus] = useState('');
  const [page, setPage] = useState(1);
  const fileRef = useRef<HTMLInputElement>(null);
  const { data, isLoading } = useBankTransactions({
    page,
    per_page: PER_PAGE,
    bank_account_id: bankAccountId || undefined,
    status: status || undefined,
  });
  const importing = useImportStatement();
  const matching = useAutoMatch();
  const undo = useUndo();
  const transactions = data?.data ?? [];

  const importFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file) return;
    try {
      const result = await importing.mutateAsync({ file, bankAccountId: bankAccountId || undefined });
      const about = [
        result.skipped_count > 0 && `${t('banking.already_imported')}: ${result.skipped_count}`,
        result.statements.some((s) => s.opening_balance === null || s.closing_balance === null) && t('bank.no_balances'),
      ].filter(Boolean).join('. ');
      toast.success(`${t('banking.imported')}: ${result.imported_count}`, about ? { description: about } : undefined);
    } catch (error) {
      toast.error(bankError(error, t('bank.import_failed')));
    }
  };

  const autoMatch = async () => {
    if (!(await confirmAction(t('bank.auto'), t('bank.auto_question'), t('bank.auto')))) return;
    try {
      const result = await matching.mutateAsync(matchAccountId);
      toast.success(`${t('bank.auto_done')}: ${result.matched_count}. ${t('bank.auto_open')}: ${result.unmatched_count}`);
    } catch (error) {
      toast.error(bankError(error));
    }
  };

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h1 className="text-2xl font-bold">{t('bank.title')}</h1>
        <div className="flex flex-wrap gap-2">
          {canKeepBooks && (
            <>
              <input type="file" ref={fileRef} accept=".xml,.zip" className="hidden" onChange={importFile} />
              <Button variant="outline" onClick={() => fileRef.current?.click()} disabled={importing.isPending} title={t('bank.import_hint')}>
                <Upload className="mr-2 h-4 w-4" /> {t('bank.import')}
              </Button>
              <Button variant="outline" onClick={autoMatch} disabled={!matchAccountId || matching.isPending}>
                <Wand2 className="mr-2 h-4 w-4" /> {t('bank.auto')}
              </Button>
            </>
          )}
          <Button onClick={() => navigate(`/banking/reconcile${bankAccountId ? `?account=${bankAccountId}` : ''}`)}>
            <ArrowRightLeft className="mr-2 h-4 w-4" /> {t('bank.reconcile')}
          </Button>
        </div>
      </div>

      <div className="flex flex-wrap gap-4">
        <BankAccountSelect withAll value={bankAccountId} onChange={(id) => { setBankAccountId(id); setPage(1); }} />
        <Select value={status || 'all'} onValueChange={(v) => { setStatus(v === 'all' ? '' : v); setPage(1); }}>
          <SelectTrigger className="w-44" aria-label={t('bank.status')}><SelectValue /></SelectTrigger>
          <SelectContent>
            <SelectItem value="all">{t('bank.all_statuses')}</SelectItem>
            {Object.keys(STATUSES).map((s) => <SelectItem key={s} value={s}>{t(`bank.status_${s}`)}</SelectItem>)}
          </SelectContent>
        </Select>
      </div>
      <BankStatusBar bankAccountId={bankAccountId} />

      <Card>
        <CardContent className="p-0">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>{t('bank.date')}</TableHead>
                <TableHead>{t('bank.text')}</TableHead>
                <TableHead>{t('bank.other_side')}</TableHead>
                <TableHead>{t('bank.reference')}</TableHead>
                <TableHead className="text-right">{t('bank.amount')}</TableHead>
                <TableHead>{t('bank.status')}</TableHead>
                <TableHead>{t('bank.matched_with')}</TableHead>
                <TableHead />
              </TableRow>
            </TableHeader>
            <TableBody>
              {transactions.map((tx) => (
                <TableRow key={tx.id}>
                  <TableCell className="whitespace-nowrap">{tx.transaction_date}</TableCell>
                  <TableCell className="max-w-[250px] truncate" title={tx.description}>{tx.description}</TableCell>
                  <TableCell>{tx.counterparty_name ?? '-'}</TableCell>
                  <TableCell className="font-mono text-xs">{tx.reference ?? tx.bank_reference ?? '-'}</TableCell>
                  <TableCell className="text-right"><BankAmount amount={tx.amount} currency={tx.currency} /></TableCell>
                  <TableCell><Badge className={STATUSES[tx.status]}>{t(`bank.status_${tx.status}`)}</Badge></TableCell>
                  <TableCell><MatchedWith tx={tx} /></TableCell>
                  <TableCell className="text-right">
                    {canKeepBooks && tx.status !== 'unmatched' && (
                      <Button size="sm" variant="ghost" onClick={() => undo(tx)}>
                        <Undo2 className="mr-1 h-3 w-3" /> {t('bank.undo')}
                      </Button>
                    )}
                  </TableCell>
                </TableRow>
              ))}
              {transactions.length === 0 && (
                <TableRow>
                  <TableCell colSpan={8} className="py-8 text-center text-muted-foreground">
                    {t(isLoading ? 'bank.loading' : 'bank.none')}
                  </TableCell>
                </TableRow>
              )}
            </TableBody>
          </Table>
        </CardContent>
      </Card>
      <Pagination page={page} totalPages={Math.ceil((data?.total ?? 0) / PER_PAGE)} onPageChange={setPage} />
    </div>
  );
}
