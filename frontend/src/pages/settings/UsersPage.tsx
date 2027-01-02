import { failureText } from '@/api/client';
import { useState } from 'react';
import { KeyRound, Mail, Pencil, Plus, UserCheck, UserX } from 'lucide-react';
import { toast } from 'sonner';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card, CardContent } from '@/components/ui/card';
import { Skeleton } from '@/components/ui/skeleton';
import {
  Table, TableBody, TableCell, TableHead, TableHeader, TableRow,
} from '@/components/ui/table';
import { InvitationDialog } from '@/components/users/InvitationDialog';
import { PasswordDialog } from '@/components/users/PasswordDialog';
import { UserDialog } from '@/components/users/UserDialog';
import { useRoles, useUpdateUser, useUsers } from '@/hooks/useApi';
import { useI18n } from '@/i18n';
import { hostedKonto } from '@/lib/cloud';
import { removesLastAdmin } from '@/lib/last-admin';
import type { User } from '@/types/user';

type Open = { kind: 'new' } | { kind: 'edit' | 'password' | 'invitation' | 'invited'; user: User } | null;

export function UsersPage() {
  const { t } = useI18n();
  const { data: users, isLoading } = useUsers();
  const { data: roles } = useRoles();
  const updateUser = useUpdateUser();
  const [open, setOpen] = useState<Open>(null);
  // People sign in with Maravilla there, so passwords do not exist.
  const hosted = hostedKonto() !== undefined;
  const close = () => setOpen(null);

  function toggleAccess(user: User) {
    const { email, full_name, role_id } = user;
    const data = { email, full_name, role_id, is_active: !user.is_active };
    if (removesLastAdmin(users ?? [], roles ?? [], user, data)) {
      toast.error(t('users.last_admin'));
      return;
    }
    updateUser.mutate({ id: user.id, data }, {
      onSuccess: () => toast.success(t('users.saved')),
      onError: (err) => toast.error(failureText(err, t('users.failed'))),
    });
  }

  function action(label: string, icon: React.ReactNode, onClick: () => void) {
    return (
      <Button variant="ghost" size="icon" className="h-8 w-8" onClick={onClick} title={t(label)} aria-label={t(label)}>
        {icon}
      </Button>
    );
  }

  const list = users ?? [];
  return (
    <div className="space-y-4">
      <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <div>
          <h2 className="text-lg font-semibold">{t('users.title')}</h2>
          <p className="text-sm text-muted-foreground">{t('users.subtitle')}</p>
        </div>
        <Button size="sm" onClick={() => setOpen({ kind: 'new' })}>
          <Plus className="mr-1 h-4 w-4" /> {t(hosted ? 'users.invite' : 'users.add')}
        </Button>
      </div>

      <Card>
        <CardContent className="p-0">
          {isLoading ? (
            <div className="space-y-2 p-4">
              {Array.from({ length: 3 }).map((_, i) => <Skeleton key={i} className="h-10 w-full" />)}
            </div>
          ) : list.length > 0 ? (
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>{t('users.full_name')}</TableHead>
                  <TableHead className="hidden sm:table-cell">{t('common.email')}</TableHead>
                  <TableHead>{t('users.role')}</TableHead>
                  <TableHead>{t('common.status')}</TableHead>
                  <TableHead className="w-32">{t('common.actions')}</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {list.map((user) => (
                  <TableRow key={user.id}>
                    <TableCell className="font-medium">{user.full_name}</TableCell>
                    <TableCell className="hidden sm:table-cell">{user.email}</TableCell>
                    <TableCell><Badge variant="outline">{t(`roles.${user.role_name}`, user.role_name)}</Badge></TableCell>
                    <TableCell>
                      <Badge variant={user.is_active ? 'default' : 'secondary'}>
                        {t(user.is_active ? 'users.active' : 'users.inactive')}
                      </Badge>
                    </TableCell>
                    <TableCell>
                      <div className="flex gap-1">
                        {action('users.edit', <Pencil className="h-3.5 w-3.5" />, () => setOpen({ kind: 'edit', user }))}
                        {hosted
                          ? user.is_active && action('users.show_invitation', <Mail className="h-3.5 w-3.5" />, () => setOpen({ kind: 'invitation', user }))
                          : action('users.set_password', <KeyRound className="h-3.5 w-3.5" />, () => setOpen({ kind: 'password', user }))}
                        {user.is_active
                          ? action('users.block', <UserX className="h-3.5 w-3.5" />, () => toggleAccess(user))
                          : action('users.unblock', <UserCheck className="h-3.5 w-3.5" />, () => toggleAccess(user))}
                      </div>
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          ) : (
            <p className="py-8 text-center text-sm text-muted-foreground">{t('users.empty')}</p>
          )}
        </CardContent>
      </Card>

      {open?.kind === 'new' && (
        <UserDialog
          onClose={close}
          onCreated={(user) => (hosted ? setOpen({ kind: 'invited', user }) : toast.success(t('users.saved')))}
        />
      )}
      {open?.kind === 'edit' && <UserDialog user={open.user} onClose={close} />}
      {open?.kind === 'password' && <PasswordDialog user={open.user} onClose={close} />}
      {(open?.kind === 'invitation' || open?.kind === 'invited') && (
        <InvitationDialog person={open.user} sendNow={open.kind === 'invited'} onClose={close} />
      )}
    </div>
  );
}
