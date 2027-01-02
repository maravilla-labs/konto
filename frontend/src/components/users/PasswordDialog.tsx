import { failureText } from '@/api/client';
import { useState } from 'react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { useChangePassword } from '@/hooks/useApi';
import { useI18n } from '@/i18n';
import type { User } from '@/types/user';

export function PasswordDialog({ user, onClose }: { user: User; onClose: () => void }) {
  const { t } = useI18n();
  const changePassword = useChangePassword();
  const [password, setPassword] = useState('');

  function save() {
    changePassword.mutate({ id: user.id, data: { new_password: password } }, {
      onSuccess: () => {
        toast.success(t('users.password_set'));
        onClose();
      },
      onError: (err) => toast.error(failureText(err, t('users.failed'))),
    });
  }

  return (
    <Dialog open onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogContent>
        <DialogHeader><DialogTitle>{`${t('users.set_password')}: ${user.full_name}`}</DialogTitle></DialogHeader>
        <form className="space-y-4" onSubmit={(e) => { e.preventDefault(); save(); }}>
          <div className="space-y-1">
            <Label htmlFor="new-password">{t('common.password')}</Label>
            <Input id="new-password" type="password" autoComplete="new-password" value={password} onChange={(e) => setPassword(e.target.value)} />
          </div>
          <Button type="submit" className="w-full" disabled={!password || changePassword.isPending}>{t('common.save')}</Button>
        </form>
      </DialogContent>
    </Dialog>
  );
}
