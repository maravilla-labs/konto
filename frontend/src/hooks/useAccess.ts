import { useAuthStore } from '@/stores/authStore';
import { BOOKKEEPERS } from '@/lib/navigation';
import type { Role } from '@/types/auth';

/** What the current user may do. The API enforces it; this keeps the screens in step. */
export function useAccess() {
  const role = useAuthStore((s) => (s.user?.role ?? 'employee') as Role);
  return {
    role,
    isEmployee: role === 'employee',
    /** May write accounting data: invoices, approvals, payments. */
    canKeepBooks: BOOKKEEPERS.includes(role),
    /** May create and change records at all. */
    canWrite: role !== 'auditor',
  };
}
