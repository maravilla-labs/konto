import client from './client';

export interface EmployeeLeave {
  id: string;
  employee_id: string;
  start_date: string;
  end_date: string;
  bvg_continues: boolean;
}

export const employeeLeavesApi = {
  list: (employeeId: string) => client.get<EmployeeLeave[]>(`/employees/${employeeId}/leaves`),
  create: (employeeId: string, data: { start_date: string; end_date: string; bvg_continues: boolean }) =>
    client.post<EmployeeLeave>(`/employees/${employeeId}/leaves`, data),
  delete: (employeeId: string, id: string) => client.delete(`/employees/${employeeId}/leaves/${id}`),
};
