import client from './client';
import type { PayrollNotice } from '@/types/payroll-run';

export interface CorrectionAmounts {
  gross_salary: number;
  net_salary: number;
  payout_amount: number;
}

export interface CorrectionRow {
  employee_id: string;
  employee_name: string;
  monthly_salary: number;
  old: CorrectionAmounts;
  new: CorrectionAmounts;
  difference: CorrectionAmounts;
  notices: PayrollNotice[];
}

export interface PayrollCorrection {
  id: string;
  employee_id: string;
  year: number;
  month: number;
  reason: string | null;
  difference: CorrectionAmounts;
  settled_run_id: string | null;
}

export interface PreviewQuery {
  year: number;
  month: number;
  employee_id?: string;
  monthly_salary?: number;
}

export const payrollCorrectionsApi = {
  list: () => client.get<PayrollCorrection[]>('/payroll-corrections'),
  preview: (params: PreviewQuery) =>
    client.get<CorrectionRow[]>('/payroll-corrections/preview', { params }),
  create: (data: PreviewQuery & { employee_id: string; payout_difference: number; reason?: string }) =>
    client.post<PayrollCorrection>('/payroll-corrections', data),
  delete: (id: string) => client.delete(`/payroll-corrections/${id}`),
};

export interface PayrollDebt {
  employee_id: string;
  amount: number;
}

export const payrollDebtsApi = {
  list: () => client.get<PayrollDebt[]>('/payroll-debts'),
  setOff: (runId: string, employeeId: string, amount: number | null) =>
    client.put(`/payroll-runs/${runId}/set-off/${employeeId}`, { amount }),
};
