import { useMutation, useQuery, useQueryClient, keepPreviousData } from '@tanstack/react-query';
import client from '@/api/client';
import type { Expense } from '@/types/expense';
import type {
  BookingChoice, BookPayment, RecordPlan, UnrecordedFilter, UnrecordedPage,
} from '@/types/expense-books';

export const unrecordedPage = (params: UnrecordedFilter) =>
  client.get<UnrecordedPage>('/expenses/unrecorded', { params }).then((r) => r.data);

export function useUnrecorded(filter: UnrecordedFilter) {
  return useQuery({
    queryKey: ['expenses', 'unrecorded', filter],
    queryFn: () => unrecordedPage(filter),
    placeholderData: keepPreviousData,
  });
}

export function usePreviewRecords() {
  return useMutation({
    mutationFn: (items: BookingChoice[]) =>
      client.post<RecordPlan>('/expenses/unrecorded/preview', { items }).then((r) => r.data),
  });
}

export function useCreateRecords() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (data: { items: BookingChoice[]; expected_total: string }) =>
      client.post<{ created: number }>('/expenses/unrecorded', data).then((r) => r.data),
    onSettled: () => qc.invalidateQueries({ queryKey: ['expenses'] }),
  });
}

export function useBookPayments(id: string, enabled: boolean) {
  return useQuery({
    queryKey: ['expenses', id, 'book-payments'],
    queryFn: () => client.get<BookPayment[]>(`/expenses/${id}/book-payments`).then((r) => r.data),
    enabled,
  });
}

export function useLinkBookPayment(id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (entry_id: string) => client.post<Expense>(`/expenses/${id}/book-payment`, { entry_id }),
    onSettled: () => qc.invalidateQueries({ queryKey: ['expenses'] }),
  });
}
