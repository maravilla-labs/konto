import { useState } from 'react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { useCreateUser, useRoles, useUpdateUser, useUsers } from '@/hooks/useApi';
import { useI18n } from '@/i18n';
import { hostedKonto } from '@/lib/cloud';
import { removesLastAdmin } from '@/lib/last-admin';
import type { User } from '@/types/user';
import { RoleSelect } from './RoleSelect';

interface Props {
  /** Missing for a new person. */
  user?: User;
  onClose: () => void;
  onCreated?: (user: User) => void;
}

export function UserDialog({ user, onClose, onCreated }: Props) {
  const { t } = useI18n();
  const { data: users } = useUsers();
  const { data: roles } = useRoles();
  const createUser = useCreateUser();
  const updateUser = useUpdateUser();
  const hosted = hostedKonto() !== undefined;
  const [form, setForm] = useState({
    full_name: user?.full_name ?? '',
    email: user?.email ?? '',
    role_id: user?.role_id ?? 'role-employee',
  });
  const [password, setPassword] = useState('');

  function failed(error: unknown) {
    const status = (error as { response?: { status?: number } }).response?.status;
    toast.error(t(status === 409 ? 'users.email_taken' : 'users.failed'));
  }

  function save() {
    if (!user) {
      createUser.mutate(hosted ? form : { ...form, password }, {
        onSuccess: (res) => {
          onClose();
          onCreated?.(res.data);
        },
        onError: failed,
      });
      return;
    }
    const data = { ...form, is_active: user.is_active };
    if (removesLastAdmin(users ?? [], roles ?? [], user, data)) {
      toast.error(t('users.last_admin'));
      return;
    }
    updateUser.mutate({ id: user.id, data }, {
      onSuccess: () => {
        toast.success(t('users.saved'));
        onClose();
      },
      onError: failed,
    });
  }

  const title = user ? 'users.edit' : hosted ? 'users.invite' : 'users.add';
  const complete = form.full_name.trim() && form.email.includes('@') && (user || hosted || password);
  return (
    <Dialog open onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogContent>
        <DialogHeader><DialogTitle>{t(title)}</DialogTitle></DialogHeader>
        <form className="space-y-4" onSubmit={(e) => { e.preventDefault(); save(); }}>
          <div className="space-y-1">
            <Label htmlFor="user-name">{t('users.full_name')}</Label>
            <Input id="user-name" value={form.full_name} onChange={(e) => setForm({ ...form, full_name: e.target.value })} />
          </div>
          <div className="space-y-1">
            <Label htmlFor="user-email">{t('common.email')}</Label>
            <Input id="user-email" type="email" value={form.email} onChange={(e) => setForm({ ...form, email: e.target.value })} />
            {hosted && <p className="text-xs text-muted-foreground">{t('users.maravilla_email')}</p>}
          </div>
          {!user && !hosted && (
            <div className="space-y-1">
              <Label htmlFor="user-password">{t('common.password')}</Label>
              <Input id="user-password" type="password" autoComplete="new-password" value={password} onChange={(e) => setPassword(e.target.value)} />
            </div>
          )}
          <RoleSelect value={form.role_id} onChange={(role_id) => setForm({ ...form, role_id })} />
          <Button type="submit" className="w-full" disabled={!complete || createUser.isPending || updateUser.isPending}>
            {t(user ? 'common.save' : title)}
          </Button>
        </form>
      </DialogContent>
    </Dialog>
  );
}
