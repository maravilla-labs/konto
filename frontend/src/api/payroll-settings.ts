import client from './client';
import type { PayrollSettings, UpdatePayrollSettings } from '@/types/payroll-settings';

export const payrollSettingsApi = {
  list() {
    return client.get<PayrollSettings[]>('/payroll-settings');
  },
  createYear(year: number) {
    return client.post<PayrollSettings>(`/payroll-settings/${year}`);
  },
  update(year: number, data: UpdatePayrollSettings) {
    return client.put<PayrollSettings>(`/payroll-settings/${year}`, data);
  },
};
