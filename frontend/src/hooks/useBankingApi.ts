import { useQuery, useMutation, useQueryClient } from '@tanstack/react-query';
import { bankingApi } from '@/api/banking';
import type { BankTransactionListParams, ManualMatchData } from '@/types/bank-transaction';

/** Matching pays invoices, expenses and salaries, and books entries. */
const TOUCHED = [
  'bank-transactions', 'invoices', 'invoice-payments', 'expenses', 'payroll-runs', 'payout-entries', 'journal', 'accounts',
  'dashboard',
];

function useChange<Given, Answer>(change: (given: Given) => Promise<{ data: Answer }>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (given: Given) => change(given).then((r) => r.data),
    // Also after a failure: somebody else may have matched it in the meantime.
    onSettled: () => Promise.all(TOUCHED.map((key) => qc.invalidateQueries({ queryKey: [key] }))),
  });
}

export function useBankTransactions(params?: BankTransactionListParams, enabled = true) {
  return useQuery({
    queryKey: ['bank-transactions', params],
    queryFn: () => bankingApi.listTransactions(params).then((r) => r.data),
    enabled,
  });
}

export function useBankStatus() {
  return useQuery({
    queryKey: ['bank-transactions', 'status'],
    queryFn: () => bankingApi.status().then((r) => r.data),
  });
}

/** What the open transactions of an account could be. */
export function useBankSuggestions(bankAccountId: string, page: number, enabled = true) {
  return useQuery({
    queryKey: ['bank-transactions', 'suggestions', bankAccountId, page],
    queryFn: () => bankingApi.suggestions(bankAccountId, page).then((r) => r.data),
    enabled: enabled && !!bankAccountId,
  });
}

export function useOpenItems() {
  return useQuery({
    queryKey: ['bank-transactions', 'open-items'],
    queryFn: () => bankingApi.openItems().then((r) => r.data),
  });
}

export const useImportStatement = () =>
  useChange(({ file, bankAccountId }: { file: File; bankAccountId?: string }) => bankingApi.importStatement(file, bankAccountId));

export const useAutoMatch = () => useChange((bankAccountId: string) => bankingApi.autoMatch(bankAccountId));

export const useManualMatch = () =>
  useChange(({ id, data }: { id: string; data: ManualMatchData }) => bankingApi.manualMatch(id, data));

export const useIgnoreTransaction = () => useChange((id: string) => bankingApi.ignore(id));

export const useUndoMatch = () => useChange((id: string) => bankingApi.undo(id));
