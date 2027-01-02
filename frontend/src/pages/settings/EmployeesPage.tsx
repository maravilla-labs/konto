import { failureText } from '@/api/client';
import { useState } from 'react';
import { Card, CardContent } from '@/components/ui/card';
import { Button } from '@/components/ui/button';
import { Label } from '@/components/ui/label';
import { Switch } from '@/components/ui/switch';
import { Badge } from '@/components/ui/badge';
import { Skeleton } from '@/components/ui/skeleton';
import {
  Dialog, DialogContent, DialogHeader, DialogTitle,
} from '@/components/ui/dialog';
import {
  Table, TableBody, TableCell, TableHead, TableHeader, TableRow,
} from '@/components/ui/table';
import { useEmployees, useCreateEmployee, useUpdateEmployee, useDeleteEmployee } from '@/hooks/useApi';
import { toast } from 'sonner';
import { Plus, Pencil, Trash2, UserCheck, UserPlus, CalendarOff } from 'lucide-react';
import { useI18n } from '@/i18n';
import { useAccess } from '@/hooks/useAccess';
import { StickyToolbar, type ToolbarAction } from '@/components/ui/sticky-toolbar';
import type { Employee, CreateEmployeeResponse, ProvisionedUser } from '@/types/employee';
import { TempPasswordDialog } from '@/components/employees/TempPasswordDialog';
import { EmployeeFormFields } from '@/components/employees/EmployeeFormFields';
import { emptyForm } from '@/components/employees/employeeForm';
import { AccessDialog } from '@/components/employees/AccessDialog';
import { LeaveDialog } from '@/components/employees/LeaveDialog';
import { usePayrollDebts } from '@/components/payroll/usePayrollDebts';
import { fill } from '@/components/payroll/months';
import { formatAmount } from '@/lib/format';
import { InvitationDialog } from '@/components/users/InvitationDialog';
import { RoleSelect } from '@/components/users/RoleSelect';
import { hostedKonto } from '@/lib/cloud';
import { confirmDelete } from '@/lib/confirm';

export function EmployeesPage() {
  const { t } = useI18n();
  const isAdmin = useAccess().role === 'admin';
  const { data: employees, isLoading } = useEmployees();
  const createEmployee = useCreateEmployee();
  const updateEmployee = useUpdateEmployee();
  const deleteEmployee = useDeleteEmployee();

  const debts = usePayrollDebts();
  const [createOpen, setCreateOpen] = useState(false);
  const [createForm, setCreateForm] = useState({ ...emptyForm });
  const [createUser, setCreateUser] = useState(false);
  const [userRoleId, setUserRoleId] = useState('role-employee');
  const [tempPassword, setTempPassword] = useState<string | null>(null);
  const [accessFor, setAccessFor] = useState<Employee | null>(null);
  const [invited, setInvited] = useState<{ id: string; full_name: string; email: string } | null>(null);

  const [leaveFor, setLeaveFor] = useState<Employee | null>(null);
  const [editEmp, setEditEmp] = useState<Employee | null>(null);
  const [editForm, setEditForm] = useState({ ...emptyForm });

  /** How the employee signs in from now on. */
  function showLogin(employee: Employee, user: ProvisionedUser) {
    if (!user.temp_password) toast.success(t('employees.linked'));
    if (hostedKonto()) {
      const full_name = `${employee.first_name} ${employee.last_name}`;
      setInvited({ id: user.user_id, full_name, email: employee.email ?? '' });
    }
    else setTempPassword(user.temp_password);
  }

  function openEdit(e: Employee) {
    setEditEmp(e);
    setEditForm({
      first_name: e.first_name, last_name: e.last_name,
      email: e.email ?? '', phone: e.phone ?? '',
      ahv_number: e.ahv_number, date_of_birth: e.date_of_birth,
      sex: e.sex ?? '', language: e.language ?? '', nationality: e.nationality,
      street: e.street, postal_code: e.postal_code, city: e.city, country: e.country,
      iban: e.iban, bic: e.bic ?? '', bank_name: e.bank_name ?? '',
      employment_start: e.employment_start, employment_end: e.employment_end ?? '',
      position: e.position ?? '', department: e.department ?? '',
      employment_percentage: e.employment_percentage,
      gross_monthly_salary: e.gross_monthly_salary,
      annual_salary_13th: e.annual_salary_13th,
      has_children: e.has_children, number_of_children: e.number_of_children,
      child_allowance_amount: e.child_allowance_amount,
      education_allowance_amount: e.education_allowance_amount,
      ahv_allowance_waived: e.ahv_allowance_waived,
      bvg_after_reference_rate: e.bvg_after_reference_rate ?? 0,
      bvg_insured: e.bvg_insured, uvg_insured: e.uvg_insured, ktg_insured: e.ktg_insured,
      is_quellensteuer: e.is_quellensteuer,
      quellensteuer_tariff: e.quellensteuer_tariff ?? '',
      quellensteuer_rate: e.quellensteuer_rate ?? 0,
      marital_status: e.marital_status, canton: e.canton,
      status: e.status, notes: e.notes ?? '',
    });
  }

  function handleCreate() {
    createEmployee.mutate(
      {
        first_name: createForm.first_name,
        last_name: createForm.last_name,
        email: createForm.email || undefined,
        phone: createForm.phone || undefined,
        ahv_number: createForm.ahv_number,
        date_of_birth: createForm.date_of_birth,
        sex: createForm.sex || undefined,
        language: createForm.language || undefined,
        nationality: createForm.nationality,
        street: createForm.street,
        postal_code: createForm.postal_code,
        city: createForm.city,
        country: createForm.country || 'CH',
        iban: createForm.iban,
        bic: createForm.bic || undefined,
        bank_name: createForm.bank_name || undefined,
        employment_start: createForm.employment_start,
        employment_end: createForm.employment_end || undefined,
        position: createForm.position || undefined,
        department: createForm.department || undefined,
        employment_percentage: createForm.employment_percentage,
        gross_monthly_salary: createForm.gross_monthly_salary,
        annual_salary_13th: createForm.annual_salary_13th,
        has_children: createForm.has_children,
        number_of_children: createForm.number_of_children,
        child_allowance_amount: createForm.child_allowance_amount,
        education_allowance_amount: createForm.education_allowance_amount,
        ahv_allowance_waived: createForm.ahv_allowance_waived,
        bvg_after_reference_rate: createForm.bvg_after_reference_rate || undefined,
        bvg_insured: createForm.bvg_insured,
        uvg_insured: createForm.uvg_insured,
        ktg_insured: createForm.ktg_insured,
        is_quellensteuer: createForm.is_quellensteuer,
        quellensteuer_tariff: createForm.quellensteuer_tariff || undefined,
        quellensteuer_rate: createForm.is_quellensteuer ? createForm.quellensteuer_rate : undefined,
        marital_status: createForm.marital_status,
        canton: createForm.canton,
        notes: createForm.notes || undefined,
        create_user: createUser || undefined,
        user_role_id: createUser && userRoleId ? userRoleId : undefined,
      },
      {
        onSuccess: (res) => {
          toast.success(t('employees.created'));
          setCreateOpen(false);
          setCreateForm({ ...emptyForm });
          setCreateUser(false);
          setUserRoleId('role-employee');
          const data = res.data as unknown as CreateEmployeeResponse;
          if (data.provisioned_user) showLogin(data.employee, data.provisioned_user);
        },
        onError: (err) => toast.error(failureText(err, t('employees.create_failed'))),
      },
    );
  }

  function handleUpdate() {
    if (!editEmp) return;
    updateEmployee.mutate(
      {
        id: editEmp.id,
        data: {
          first_name: editForm.first_name,
          last_name: editForm.last_name,
          email: editForm.email || null,
          phone: editForm.phone || null,
          ahv_number: editForm.ahv_number,
          date_of_birth: editForm.date_of_birth,
          sex: editForm.sex,
          language: editForm.language,
          nationality: editForm.nationality,
          street: editForm.street,
          postal_code: editForm.postal_code,
          city: editForm.city,
          country: editForm.country,
          iban: editForm.iban,
          bic: editForm.bic || null,
          bank_name: editForm.bank_name || null,
          employment_start: editForm.employment_start,
          employment_end: editForm.employment_end || null,
          position: editForm.position || null,
          department: editForm.department || null,
          employment_percentage: editForm.employment_percentage,
          gross_monthly_salary: editForm.gross_monthly_salary,
          annual_salary_13th: editForm.annual_salary_13th,
          has_children: editForm.has_children,
          number_of_children: editForm.number_of_children,
          child_allowance_amount: editForm.child_allowance_amount,
          education_allowance_amount: editForm.education_allowance_amount,
          ahv_allowance_waived: editForm.ahv_allowance_waived,
          bvg_after_reference_rate: editForm.bvg_after_reference_rate || null,
          bvg_insured: editForm.bvg_insured,
          uvg_insured: editForm.uvg_insured,
          ktg_insured: editForm.ktg_insured,
          is_quellensteuer: editForm.is_quellensteuer,
          quellensteuer_tariff: editForm.quellensteuer_tariff || null,
          quellensteuer_rate: editForm.is_quellensteuer ? editForm.quellensteuer_rate : null,
          marital_status: editForm.marital_status,
          canton: editForm.canton,
          status: editForm.status,
          user_id: editEmp.user_id,
          notes: editForm.notes || null,
        },
      },
      {
        onSuccess: () => { toast.success(t('employees.updated')); setEditEmp(null); },
        onError: (err) => toast.error(failureText(err, t('employees.update_failed'))),
      },
    );
  }

  async function handleDelete(id: string) {
    if (!(await confirmDelete(t('employees.confirm_delete')))) return;
    deleteEmployee.mutate(id, {
      onSuccess: () => toast.success(t('employees.deleted')),
      onError: (err) => toast.error(failureText(err, t('employees.delete_failed'))),
    });
  }

  const list = employees ?? [];

  return (
    <div className="space-y-4">
      <StickyToolbar
        actions={[
          { icon: <Plus className="h-4 w-4" />, label: t('employees.add'), onClick: () => setCreateOpen(true), primary: true, writes: true },
        ] satisfies ToolbarAction[]}
      >
        <Badge variant="secondary">{list.length} {t('employees.title')}</Badge>
      </StickyToolbar>

      <Card>
        <CardContent className="p-0">
          {isLoading ? (
            <div className="space-y-2 p-4">
              {Array.from({ length: 4 }).map((_, i) => <Skeleton key={i} className="h-10 w-full" />)}
            </div>
          ) : list.length > 0 ? (
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>{t('employees.number', 'No.')}</TableHead>
                  <TableHead>{t('employees.name')}</TableHead>
                  <TableHead>{t('employees.position')}</TableHead>
                  <TableHead className="hidden md:table-cell">{t('employees.ahv_number')}</TableHead>
                  <TableHead className="text-right">{t('employees.employment_percentage', 'Employment %')}</TableHead>
                  <TableHead className="text-right hidden sm:table-cell">{t('employees.salary')}</TableHead>
                  <TableHead>{t('common.status')}</TableHead>
                  <TableHead className="w-40">{t('common.actions')}</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {list.map((e) => (
                  <TableRow key={e.id}>
                    <TableCell className="font-mono text-sm text-muted-foreground">{e.number || '—'}</TableCell>
                    <TableCell className="font-medium">
                      {e.first_name} {e.last_name}
                      {debts.has(e.id) && (
                        <Badge variant="outline" className="ml-2">{fill(t('debt.badge'), { amount: `CHF ${formatAmount(debts.get(e.id) ?? 0)}` })}</Badge>
                      )}
                    </TableCell>
                    <TableCell className="text-muted-foreground">{e.position ?? '—'}</TableCell>
                    <TableCell className="hidden md:table-cell font-mono text-sm">{e.ahv_number}</TableCell>
                    <TableCell className="text-right font-mono">{e.employment_percentage}%</TableCell>
                    <TableCell className="text-right font-mono hidden sm:table-cell">
                      {e.gross_monthly_salary.toLocaleString('de-CH', { minimumFractionDigits: 2 })}
                    </TableCell>
                    <TableCell>
                      <Badge variant={e.status === 'active' ? 'default' : 'secondary'}>
                        {e.status === 'active' ? t('employees.status_active') : t('employees.status_terminated', 'Terminated')}
                      </Badge>
                    </TableCell>
                    <TableCell>
                      <div className="flex gap-1">
                        <Button variant="ghost" size="icon" className="h-8 w-8" onClick={() => openEdit(e)} title={t('common.edit')}>
                          <Pencil className="h-3.5 w-3.5" />
                        </Button>
                        <Button variant="ghost" size="icon" className="h-8 w-8" onClick={() => setLeaveFor(e)} title={t('leave.open')}>
                          <CalendarOff className="h-3.5 w-3.5" />
                        </Button>
                        {isAdmin && (
                          <Button
                            variant="ghost" size="icon" className="h-8 w-8" disabled={!!e.user_id}
                            onClick={() => setAccessFor(e)}
                            title={t(e.user_id ? 'employees.has_access' : 'employees.give_access')}
                          >
                            {e.user_id ? <UserCheck className="h-3.5 w-3.5" /> : <UserPlus className="h-3.5 w-3.5" />}
                          </Button>
                        )}
                        <Button variant="ghost" size="icon" className="h-8 w-8" onClick={() => handleDelete(e.id)} title={t('common.delete')}>
                          <Trash2 className="h-3.5 w-3.5" />
                        </Button>
                      </div>
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          ) : (
            <p className="py-8 text-center text-sm text-muted-foreground">{t('employees.no_results')}</p>
          )}
        </CardContent>
      </Card>

      {leaveFor && <LeaveDialog employee={leaveFor} onClose={() => setLeaveFor(null)} />}

      {/* Create Dialog */}
      <Dialog open={createOpen} onOpenChange={setCreateOpen}>
        <DialogContent className="max-w-2xl max-h-[85vh] overflow-y-auto">
          <DialogHeader><DialogTitle>{t('employees.new')}</DialogTitle></DialogHeader>
          <EmployeeFormFields form={createForm} setForm={setCreateForm} t={t} />

          {/* Grant system access */}
          {isAdmin && createForm.email && (
            <div className="space-y-3 rounded-lg border p-4">
              <div className="flex items-center gap-2">
                <Switch checked={createUser} onCheckedChange={setCreateUser} />
                <Label>{t('employees.grant_system_access', 'Grant system access')}</Label>
              </div>
              <p className="text-xs text-muted-foreground">{t('employees.create_user_info')}</p>
              {createUser && (
                <RoleSelect value={userRoleId} onChange={setUserRoleId} />
              )}
            </div>
          )}

          <Button onClick={handleCreate} className="w-full" disabled={createEmployee.isPending || !createForm.first_name || !createForm.last_name || !createForm.ahv_number || !createForm.date_of_birth}>
            {t('common.create')}
          </Button>
        </DialogContent>
      </Dialog>

      {/* Edit Dialog */}
      <Dialog open={!!editEmp} onOpenChange={(open) => !open && setEditEmp(null)}>
        <DialogContent className="max-w-2xl max-h-[85vh] overflow-y-auto">
          <DialogHeader><DialogTitle>{t('employees.edit')}: {editEmp?.first_name} {editEmp?.last_name}</DialogTitle></DialogHeader>
          <EmployeeFormFields form={editForm} setForm={setEditForm} t={t} showStatus />
          <Button onClick={handleUpdate} className="w-full" disabled={updateEmployee.isPending}>
            {t('common.update')}
          </Button>
        </DialogContent>
      </Dialog>

      {/* Temp Password Dialog */}
      <TempPasswordDialog
        open={!!tempPassword}
        onConfirm={() => setTempPassword(null)}
        password={tempPassword ?? ''}
      />
      {accessFor && <AccessDialog employee={accessFor} onClose={() => setAccessFor(null)} onGranted={showLogin} />}
      {invited && (
        <InvitationDialog
          person={invited}
          sendNow
          onClose={() => setInvited(null)}
        />
      )}
    </div>
  );
}
