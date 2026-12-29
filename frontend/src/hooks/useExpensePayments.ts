import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { expensePaymentsApi } from '@/api/expense-payments';
import type { ExportPayments, PaymentDetails } from '@/types/expense-payment';

// Below the 'expenses' key, so approving or paying an expense refreshes the list.
const QUERY_KEY = ['expenses', 'open-payments'];

export function useOpenPayments() {
  return useQuery({
    queryKey: QUERY_KEY,
    queryFn: () => expensePaymentsApi.list().then((r) => r.data),
  });
}

export function useUpdatePaymentDetails() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ expenseId, data }: { expenseId: string; data: PaymentDetails }) =>
      expensePaymentsApi.updateDetails(expenseId, data),
    onSuccess: () => qc.invalidateQueries({ queryKey: ['expenses'] }),
  });
}

export function useExportPayments() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (data: ExportPayments) => expensePaymentsApi.export(data).then((r) => r.data),
    onSettled: () => qc.invalidateQueries({ queryKey: QUERY_KEY }),
  });
}
