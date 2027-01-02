import { useState } from 'react';
import { useSearchParams } from 'react-router-dom';
import { Check, X } from 'lucide-react';
import { toast } from 'sonner';
import { BankAccountSelect } from '@/components/banking/BankAccountSelect';
import { BankAmount } from '@/components/banking/BankAmount';
import { BankStatusBar } from '@/components/banking/BankStatusBar';
import { MatchDialog } from '@/components/banking/MatchDialog';
import { SuggestionText } from '@/components/banking/SuggestionText';
import { Button } from '@/components/ui/button';
import { Card, CardContent } from '@/components/ui/card';
import { Pagination } from '@/components/ui/pagination';
import { StickyToolbar } from '@/components/ui/sticky-toolbar';
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table';
import { useAccess } from '@/hooks/useAccess';
import { useBankSuggestions, useIgnoreTransaction, useManualMatch } from '@/hooks/useBankingApi';
import { useBankAccounts } from '@/hooks/useSettingsApi';
import { useI18n } from '@/i18n';
import { bankError } from '@/lib/bank-error';
import type { BankSuggestion, TransactionSuggestions } from '@/types/bank-transaction';

const PER_PAGE = 50;

/** The open transactions of a bank account with what they could be. */
export function ReconciliationPage() {
  const { t } = useI18n();
  const { canKeepBooks, role } = useAccess();
  const [params, setParams] = useSearchParams();
  const [page, setPage] = useState(1);
  const [selected, setSelected] = useState<TransactionSuggestions | null>(null);
  const { data: accounts } = useBankAccounts();
  // With one account there is nothing to choose.
  const bankAccountId = params.get('account') ?? (accounts?.length === 1 ? accounts[0].id : '');
  const { data, isLoading } = useBankSuggestions(bankAccountId, page);
  const match = useManualMatch();
  const ignore = useIgnoreTransaction();
  const pages = Math.max(1, Math.ceil((data?.total ?? 0) / PER_PAGE));
  // The last page may be done.
  if (data && page > pages) setPage(pages);

  const run = async (change: Promise<unknown>, done: string) => {
    try {
      await change;
      toast.success(t(done));
    } catch (error) {
      toast.error(bankError(error));
    }
  };
  const accept = (id: string, best: BankSuggestion) =>
    run(match.mutateAsync({ id, data: { target_type: best.target_type, target_id: best.target_id } }), 'bank.done');
  const mayPay = (best: BankSuggestion) => role === 'admin' || !['payout', 'payroll_run'].includes(best.target_type);

  const busy = match.isPending || ignore.isPending;
  const rows = data?.data ?? [];

  return (
    <div className="space-y-4">
      <StickyToolbar>
        <BankAccountSelect value={bankAccountId} onChange={(id) => { setParams({ account: id }); setPage(1); }} />
        {!!data?.total && (
          <span className="text-xs text-muted-foreground">{t('bank.status_unmatched')}: {data.total}</span>
        )}
      </StickyToolbar>
      <BankStatusBar bankAccountId={bankAccountId} />

      <Card>
        <CardContent className="p-0">
          <Table>
            <TableHeader className="hidden sm:table-header-group">
              <TableRow>
                <TableHead>{t('bank.date')}</TableHead>
                <TableHead>{t('bank.text')}</TableHead>
                <TableHead className="text-right">{t('bank.amount')}</TableHead>
                <TableHead>{t('bank.suggestion')}</TableHead>
                <TableHead />
              </TableRow>
            </TableHeader>
            <TableBody>
              {rows.map((row) => {
                const { transaction: tx, suggestions } = row;
                const [best] = suggestions;
                // With several possibilities somebody has to look.
                const clear = best && (best.certain || suggestions.length === 1) && mayPay(best);
                return (
                  <TableRow key={tx.id} className="flex flex-col py-2 sm:table-row sm:py-0">
                    <TableCell className="whitespace-nowrap">{tx.transaction_date}</TableCell>
                    <TableCell className="sm:max-w-64">
                      <p className="truncate">{tx.counterparty_name ?? tx.description}</p>
                      <p className="truncate text-xs text-muted-foreground" title={tx.description}>
                        {tx.reference ?? tx.description}
                      </p>
                    </TableCell>
                    <TableCell className="sm:text-right"><BankAmount amount={tx.amount} currency={tx.currency} /></TableCell>
                    <TableCell className="whitespace-normal sm:max-w-80">{best && <SuggestionText item={best} />}</TableCell>
                    <TableCell>
                      {canKeepBooks && (
                        <div className="flex flex-wrap gap-1 sm:justify-end">
                          {clear && (
                            <Button size="sm" disabled={busy} onClick={() => accept(tx.id, best)}>
                              <Check className="mr-1 h-3 w-3" /> {t('bank.match')}
                            </Button>
                          )}
                          <Button size="sm" variant="outline" disabled={busy} onClick={() => setSelected(row)}>{t('bank.choose')}</Button>
                          <Button
                            size="sm" variant="ghost" disabled={busy} title={t('bank.ignore')} aria-label={t('bank.ignore')}
                            onClick={() => run(ignore.mutateAsync(tx.id), 'bank.ignored')}
                          >
                            <X className="h-3 w-3" />
                          </Button>
                        </div>
                      )}
                    </TableCell>
                  </TableRow>
                );
              })}
              {rows.length === 0 && (
                <TableRow>
                  <TableCell colSpan={5} className="py-8 text-center text-muted-foreground">
                    {t(isLoading ? 'bank.loading' : bankAccountId ? 'bank.all_done' : 'bank.choose_account')}
                  </TableCell>
                </TableRow>
              )}
            </TableBody>
          </Table>
        </CardContent>
      </Card>
      <Pagination page={page} totalPages={pages} onPageChange={setPage} />
      {selected && <MatchDialog open={selected} onClose={() => setSelected(null)} />}
    </div>
  );
}
