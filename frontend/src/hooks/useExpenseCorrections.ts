import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import client from '@/api/client';
import type { Expense } from '@/types/expense';
import type { CorrectExpense, CorrectionHistoryData, CorrectionPreviewData } from '@/types/expense-correction';

export function usePreviewCorrection(id: string) {
  return useMutation({
    mutationFn: (data: CorrectExpense) =>
      client.post<CorrectionPreviewData>(`/expenses/${id}/correction/preview`, data).then((r) => r.data),
  });
}

export function useCorrectExpense(id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (data: CorrectExpense) => client.post<Expense>(`/expenses/${id}/correction`, data),
    onSettled: () => qc.invalidateQueries({ queryKey: ['expenses'] }),
  });
}

// Below the 'expenses' key, so a change to an expense refreshes both.
export function useCorrectionHistory(id: string, enabled: boolean) {
  return useQuery({
    queryKey: ['expenses', id, 'corrections'],
    queryFn: () => client.get<CorrectionHistoryData>(`/expenses/${id}/corrections`).then((r) => r.data),
    enabled,
  });
}

export function useExpensesToCheck(enabled: boolean) {
  return useQuery({
    queryKey: ['expenses', 'vat-check'],
    queryFn: () => client.get<Expense[]>('/expenses/vat-check').then((r) => r.data),
    enabled,
  });
}

export function useMarkChecked() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => client.post(`/expenses/${id}/vat-checked`),
    onSettled: () => qc.invalidateQueries({ queryKey: ['expenses'] }),
  });
}
