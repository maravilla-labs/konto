import client from './client';
import type { PayrollRun, PayrollRunDetail, CreatePayrollRun, ThirteenthAccrual } from '@/types/payroll-run';

export const payrollRunsApi = {
  list: () => client.get<PayrollRun[]>('/payroll-runs'),
  get: (id: string) => client.get<PayrollRunDetail>(`/payroll-runs/${id}`),
  create: (data: CreatePayrollRun) => client.post<PayrollRun>('/payroll-runs', data),
  calculate: (id: string) => client.post<PayrollRunDetail>(`/payroll-runs/${id}/calculate`),
  setThirteenth: (id: string, employeeId: string, amount: number | null, previousYear = false) =>
    client.put<PayrollRunDetail>(`/payroll-runs/${id}/thirteenth/${employeeId}`, { amount, previous_year: previousYear }),
  thirteenthAccrual: () => client.get<ThirteenthAccrual>('/thirteenth-accrual'),
  catchUpThirteenth: (amount: number) =>
    client.post<ThirteenthAccrual>('/thirteenth-accrual/catch-up', { amount }),
  approve: (id: string) => client.post<PayrollRun>(`/payroll-runs/${id}/approve`),
  markPaid: (id: string) => client.post<PayrollRun>(`/payroll-runs/${id}/pay`),
  delete: (id: string) => client.delete(`/payroll-runs/${id}`),
  downloadPayslip: (id: string, employeeId: string) =>
    client.get(`/payroll-runs/${id}/payslip/${employeeId}`, { responseType: 'blob' }),
  downloadPayslips: (id: string) =>
    client.get(`/payroll-runs/${id}/payslips`, { responseType: 'blob' }),
};
