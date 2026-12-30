import client from './client';
import type {
  AutoMatchResult, BankStatus, BankSuggestion, BankTransaction, BankTransactionListParams, ImportResult, ManualMatchData, OpenSuggestions,
} from '@/types/bank-transaction';
import type { PaginatedResponse } from '@/types/common';

export const bankingApi = {
  listTransactions(params?: BankTransactionListParams) {
    return client.get<PaginatedResponse<BankTransaction>>('/bank-transactions', { params });
  },

  status() {
    return client.get<BankStatus[]>('/bank-transactions/status');
  },

  /** Without an account the IBAN in the file decides. */
  importStatement(file: File, bankAccountId?: string) {
    const formData = new FormData();
    formData.append('file', file);
    const path = bankAccountId ? `/bank-transactions/import/${bankAccountId}` : '/bank-transactions/import';
    return client.post<ImportResult>(path, formData, {
      headers: { 'Content-Type': 'multipart/form-data' },
    });
  },

  suggestions(bankAccountId: string, page: number) {
    return client.get<OpenSuggestions>('/bank-transactions/suggestions', {
      params: { bank_account_id: bankAccountId, page },
    });
  },

  /** Every open invoice, expense and salary, to choose from. */
  openItems() {
    return client.get<BankSuggestion[]>('/bank-transactions/open-items');
  },

  autoMatch(bankAccountId: string) {
    return client.post<AutoMatchResult>(`/bank-transactions/auto-match/${bankAccountId}`);
  },

  manualMatch(id: string, data: ManualMatchData) {
    return client.post<BankTransaction>(`/bank-transactions/${id}/match`, data);
  },

  ignore(id: string) {
    return client.post<BankTransaction>(`/bank-transactions/${id}/ignore`);
  },

  undo(id: string) {
    return client.post(`/bank-transactions/${id}/undo`);
  },
};
