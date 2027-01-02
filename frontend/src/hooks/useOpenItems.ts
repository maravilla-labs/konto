import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import client from '@/api/client';

export interface InvoiceBalance {
  paid: string;
  credited: string;
  open: string;
  customer_credit: string;
  fee_open: string;
}

export interface PendingReminder {
  invoice_id: string;
  invoice_number: string | null;
  contact_name: string;
  due_date: string;
  currency: string;
  open: string;
  fee_open: string;
  next_level: number | null;
  held: 'unmatched_payment' | 'nothing_open' | null;
}

export interface AffectedInvoice {
  invoice_id: string;
  invoice_number: string | null;
  currency: string;
  total: string;
  credited: string;
  open: string;
}

// Below the 'invoices' key, so payments and credit notes refresh them.
export function useInvoiceBalance(id: string | undefined) {
  return useQuery({
    queryKey: ['invoices', id, 'balance'],
    queryFn: () => client.get<InvoiceBalance>(`/invoices/${id}/balance`).then((r) => r.data),
    enabled: !!id,
  });
}

export function usePendingReminders(enabled: boolean) {
  return useQuery({
    queryKey: ['invoices', 'pending-reminders'],
    queryFn: () => client
      .get<{ confirmed: boolean; invoices: PendingReminder[] }>('/dunning/pending')
      .then((r) => r.data),
    enabled,
  });
}

export function useAffectedInvoices(enabled: boolean) {
  return useQuery({
    queryKey: ['invoices', 'affected-by-credit-notes'],
    queryFn: () => client.get<AffectedInvoice[]>('/credit-notes/affected-invoices').then((r) => r.data),
    enabled,
  });
}

/** Waive fees, confirm reminders, settle by credit note. */
export function useOpenItemAction() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (path: string) => client.post(path),
    onSettled: () => qc.invalidateQueries({ queryKey: ['invoices'] }),
  });
}
