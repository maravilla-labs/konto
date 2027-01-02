import { failureText } from '@/api/client';
import { useState } from 'react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { RoleSelect } from '@/components/users/RoleSelect';
import { useGrantEmployeeAccess } from '@/hooks/useApi';
import { useI18n } from '@/i18n';
import type { Employee, ProvisionedUser } from '@/types/employee';

interface Props {
  employee: Employee;
  onClose: () => void;
  onGranted: (employee: Employee, user: ProvisionedUser) => void;
}

/** Lets an employee who is already on file sign in. */
export function AccessDialog({ employee, onClose, onGranted }: Props) {
  const { t } = useI18n();
  const grant = useGrantEmployeeAccess();
  const [roleId, setRoleId] = useState('role-employee');

  function save() {
    grant.mutate({ id: employee.id, roleId }, {
      onSuccess: (res) => {
        onClose();
        onGranted(employee, res.data);
      },
      onError: (err) => toast.error(failureText(err, t('users.failed'))),
    });
  }

  return (
    <Dialog open onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{`${t('employees.give_access')}: ${employee.first_name} ${employee.last_name}`}</DialogTitle>
        </DialogHeader>
        {employee.email ? <RoleSelect value={roleId} onChange={setRoleId} /> : <p className="text-sm">{t('employees.needs_email')}</p>}
        <Button onClick={save} disabled={!employee.email || grant.isPending}>{t('employees.give_access')}</Button>
      </DialogContent>
    </Dialog>
  );
}
