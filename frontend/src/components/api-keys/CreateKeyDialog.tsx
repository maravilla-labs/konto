import { failureText } from '@/api/client';
import { useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import { apiKeysApi } from '@/api/api-keys';
import { Button } from '@/components/ui/button';
import {
  Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import {
  Select, SelectContent, SelectItem, SelectTrigger, SelectValue,
} from '@/components/ui/select';
import { useI18n } from '@/i18n';
import { CopyField } from './CopyField';

const VALID_DAYS = ['30', '90', '365', 'never'];

/** The server counts days in UTC. */
function lastDay(valid: string): string | null {
  if (valid === 'never') return null;
  return new Date(Date.now() + Number(valid) * 86_400_000).toISOString().slice(0, 10);
}

export function CreateKeyDialog({ onClose }: { onClose: () => void }) {
  const { t } = useI18n();
  const queryClient = useQueryClient();
  const [name, setName] = useState('');
  const [access, setAccess] = useState('read');
  const [valid, setValid] = useState('365');
  // Kept here only, so it is gone once the dialog closes.
  const [key, setKey] = useState<string | null>(null);
  const create = useMutation({
    mutationFn: () => apiKeysApi.create({ name: name.trim(), read_only: access === 'read', expires_on: lastDay(valid) }),
    onSuccess: ({ data }) => {
      setKey(data.key);
      void queryClient.invalidateQueries({ queryKey: ['api-keys'] });
    },
    onError: (err) => toast.error(failureText(err, t('api.failed'))),
    gcTime: 0,
  });

  if (key !== null) {
    return (
      <Dialog open onOpenChange={(open) => { if (!open) onClose(); }}>
        {/* A click beside it must not lose the key. */}
        <DialogContent onInteractOutside={(e) => e.preventDefault()} onEscapeKeyDown={(e) => e.preventDefault()}>
          <DialogHeader>
            <DialogTitle>{t('api.created_title')}</DialogTitle>
            <DialogDescription>{t('api.created_text')}</DialogDescription>
          </DialogHeader>
          <CopyField text={key} label={t('api.created_title')} />
          <DialogFooter>
            <Button onClick={onClose}>{t('api.done')}</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    );
  }

  return (
    <Dialog open onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{t('api.create')}</DialogTitle>
          <DialogDescription>{t('api.create_text')}</DialogDescription>
        </DialogHeader>
        <form className="space-y-4" onSubmit={(e) => { e.preventDefault(); create.mutate(); }}>
          <div className="space-y-1">
            <Label htmlFor="key-name">{t('api.name')}</Label>
            <Input id="key-name" autoComplete="off" maxLength={100} placeholder={t('api.name_hint')} value={name} onChange={(e) => setName(e.target.value)} />
          </div>
          <div className="space-y-1">
            <Label htmlFor="key-access">{t('api.access')}</Label>
            <Select value={access} onValueChange={setAccess}>
              <SelectTrigger id="key-access" className="w-full"><SelectValue /></SelectTrigger>
              <SelectContent>
                <SelectItem value="read">{t('api.read_only')}</SelectItem>
                <SelectItem value="full">{t('api.full')}</SelectItem>
              </SelectContent>
            </Select>
            {access === 'full' && <p className="text-sm text-muted-foreground">{t('api.full_text')}</p>}
          </div>
          <div className="space-y-1">
            <Label htmlFor="key-valid">{t('api.expiry')}</Label>
            <Select value={valid} onValueChange={setValid}>
              <SelectTrigger id="key-valid" className="w-full"><SelectValue /></SelectTrigger>
              <SelectContent>
                {VALID_DAYS.map((days) => <SelectItem key={days} value={days}>{t(`api.expiry_${days}`)}</SelectItem>)}
              </SelectContent>
            </Select>
          </div>
          <Button type="submit" className="w-full" disabled={!name.trim() || create.isPending}>{t('api.create')}</Button>
        </form>
      </DialogContent>
    </Dialog>
  );
}
