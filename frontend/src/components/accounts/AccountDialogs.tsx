import { failureText } from '@/api/client';
import { useState } from 'react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { useCreateAccount, useUpdateAccount } from '@/hooks/useApi';
import { useI18n } from '@/i18n';
import type { AccountTreeWithBalance, AccountType } from '@/types/accounts';

export function CreateAccountDialog({ onClose }: { onClose: () => void }) {
  const { t } = useI18n();
  const createAccount = useCreateAccount();
  const [form, setForm] = useState({ number: '', name: '', description: '', type: 'auto' });

  function handleCreate() {
    const num = parseInt(form.number, 10);
    if (isNaN(num)) {
      toast.error(t('accounts.number_numeric'));
      return;
    }
    createAccount.mutate(
      {
        number: num,
        name: form.name,
        description: form.description || undefined,
        ...(form.type !== 'auto' && { account_type: form.type as AccountType }),
      },
      {
        onSuccess: () => {
          toast.success(t('accounts.created'));
          onClose();
        },
        onError: (err) => toast.error(failureText(err, t('accounts.create_failed'))),
      }
    );
  }

  return (
    <Dialog open onOpenChange={onClose}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{t('accounts.create_account', 'Create Account')}</DialogTitle>
          <DialogDescription>{t('accounts.create_description', 'Add a new account to the chart of accounts.')}</DialogDescription>
        </DialogHeader>
        <div className="space-y-4">
          <div>
            <Label>{t('accounts.account_number', 'Account Number')}</Label>
            <Input
              value={form.number}
              onChange={(e) => setForm({ ...form, number: e.target.value })}
              placeholder="1000"
            />
          </div>
          <div>
            <Label>{t('common.name', 'Name')}</Label>
            <Input
              value={form.name}
              onChange={(e) => setForm({ ...form, name: e.target.value })}
              
            />
          </div>
          <div>
            <Label>{t('common.description', 'Description')}</Label>
            <Input
              value={form.description}
              onChange={(e) => setForm({ ...form, description: e.target.value })}
              placeholder={t('common.optional_description', 'Optional description')}
            />
          </div>
          <div>
            <Label>{t('accounts.type')}</Label>
            <Select value={form.type} onValueChange={(type) => setForm({ ...form, type })}>
              <SelectTrigger className="w-full"><SelectValue /></SelectTrigger>
              <SelectContent>
                {['auto', 'asset', 'liability', 'equity', 'revenue', 'expense'].map((type) => (
                  <SelectItem key={type} value={type}>{t(`accounts.type_${type}`)}</SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
          <Button onClick={handleCreate} className="w-full" disabled={createAccount.isPending}>
            {t('accounts.create_account', 'Create Account')}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}

export function EditAccountDialog({ account, onClose }: { account: AccountTreeWithBalance; onClose: () => void }) {
  const { t } = useI18n();
  const updateAccount = useUpdateAccount();
  const [form, setForm] = useState({ name: account.name, description: '', is_active: account.is_active });

  function handleUpdate() {
    updateAccount.mutate(
      {
        id: account.id,
        data: {
          name: form.name,
          description: form.description || null,
          is_active: form.is_active,
        },
      },
      {
        onSuccess: () => {
          toast.success(t('accounts.updated'));
          onClose();
        },
        onError: (err) => toast.error(failureText(err, t('accounts.update_failed'))),
      }
    );
  }

  return (
    <Dialog open onOpenChange={onClose}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{t('accounts.edit_account', 'Edit Account')}</DialogTitle>
          <DialogDescription>{t('accounts.edit_description', 'Update account details.')}</DialogDescription>
        </DialogHeader>
        <div className="space-y-4">
          <div>
            <Label>{t('common.name', 'Name')}</Label>
            <Input
              value={form.name}
              onChange={(e) => setForm({ ...form, name: e.target.value })}
            />
          </div>
          <div>
            <Label>{t('common.description', 'Description')}</Label>
            <Input
              value={form.description}
              onChange={(e) => setForm({ ...form, description: e.target.value })}
              placeholder={t('common.optional_description', 'Optional description')}
            />
          </div>
          <div className="flex items-center gap-2">
            <input
              type="checkbox"
              id="is_active"
              checked={form.is_active}
              onChange={(e) => setForm({ ...form, is_active: e.target.checked })}
              className="h-4 w-4 rounded border-gray-300"
            />
            <Label htmlFor="is_active">{t('common.active', 'Active')}</Label>
          </div>
          <Button onClick={handleUpdate} className="w-full" disabled={updateAccount.isPending}>
            {t('common.save_changes', 'Save Changes')}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
