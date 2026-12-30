import { useQuery } from '@tanstack/react-query';
import { payrollDebtsApi } from '@/api/payroll-corrections';

/** What employees still owe, by employee. Under the key of the runs, so that approving reads it again. */
export function usePayrollDebts(): Map<string, number> {
  const { data } = useQuery({
    queryKey: ['payroll-runs', 'debts'],
    queryFn: () => payrollDebtsApi.list().then((r) => r.data),
  });
  return new Map(data?.map((debt) => [debt.employee_id, debt.amount]));
}
