import { useEffect, useRef, useState } from 'react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { Copy, Loader2, Mail } from 'lucide-react';
import { usersApi } from '@/api/users';
import { Button } from '@/components/ui/button';
import {
  Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle,
} from '@/components/ui/dialog';
import { useI18n } from '@/i18n';

interface Props {
  person: { id: string; full_name: string; email: string };
  /** The person was just added, so the invitation goes out at once. */
  sendNow?: boolean;
  onClose: () => void;
}

/** Hosted Konto: tells people that they have access and how they sign in. */
export function InvitationDialog({ person, sendNow = false, onClose }: Props) {
  const { t } = useI18n();
  const [copied, setCopied] = useState(false);
  const started = useRef(false);
  const { data } = useQuery({
    queryKey: ['invitation', person.id],
    queryFn: () => usersApi.getInvitation(person.id).then((r) => r.data),
  });
  const { mutate: send, isPending, isSuccess, isError } = useMutation({
    mutationFn: () => usersApi.sendInvitation(person.id),
  });

  useEffect(() => {
    if (!sendNow || started.current) return;
    started.current = true;
    send();
  }, [sendNow, send]);

  let message = '';
  if (isPending) message = t('users.mail_sending');
  else if (isSuccess) message = `${t('users.mail_sent')} ${person.email}`;
  else if (isError) message = t('users.mail_failed');

  return (
    <Dialog open onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{t('users.invited')}</DialogTitle>
          <DialogDescription>{`${person.full_name || person.email} ${t('users.invited_text')}`}</DialogDescription>
        </DialogHeader>
        <p role="status" className={`min-h-5 text-sm font-medium ${isError ? 'text-destructive' : ''}`}>{message}</p>
        <pre className="max-h-72 overflow-y-auto whitespace-pre-wrap break-words rounded-md bg-muted p-3 font-sans text-sm select-text">
          {data?.text}
        </pre>
        <DialogFooter>
          <Button
            variant="outline"
            disabled={!data}
            onClick={() => void navigator.clipboard.writeText(data?.text ?? '').then(() => setCopied(true))}
          >
            <Copy className="mr-1 h-4 w-4" />
            {t(copied ? 'users.copied' : 'users.copy_invitation')}
          </Button>
          {isSuccess ? (
            <Button onClick={onClose}>{t('users.done')}</Button>
          ) : (
            <Button onClick={() => send()} disabled={isPending}>
              {isPending ? <Loader2 className="mr-1 h-4 w-4 animate-spin" /> : <Mail className="mr-1 h-4 w-4" />}
              {t('users.mail_invitation')}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
