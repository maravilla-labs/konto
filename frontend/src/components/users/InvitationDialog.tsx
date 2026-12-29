import { useState } from 'react';
import { Copy, Mail } from 'lucide-react';
import { Button } from '@/components/ui/button';
import {
  Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle,
} from '@/components/ui/dialog';
import { useI18n } from '@/i18n';
import { hostedKonto } from '@/lib/cloud';
import { isTauri } from '@/lib/platform';

interface Props {
  person: { full_name: string; email: string };
  onClose: () => void;
}

/** Hosted Konto: what the invited person needs to know, ready to pass on. */
export function InvitationDialog({ person, onClose }: Props) {
  const { t } = useI18n();
  const [copied, setCopied] = useState(false);
  const konto = hostedKonto();
  if (!konto) return null;

  const subject = `${t('users.mail_subject')} ${konto.name}`;
  const text = [
    `${t('users.mail_hello')} ${person.full_name}`.trim() + ',',
    `${t('users.mail_open')}\n${konto.url}`,
    `${t('users.mail_account')}\n${person.email}`,
    t('users.mail_app'),
  ].join('\n\n');
  const mail = `mailto:${encodeURIComponent(person.email)}?subject=${encodeURIComponent(subject)}&body=${encodeURIComponent(text)}`;

  return (
    <Dialog open onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{t('users.invited')}</DialogTitle>
          <DialogDescription>{`${person.full_name || person.email} ${t('users.invited_text')}`}</DialogDescription>
        </DialogHeader>
        <pre className="max-h-72 overflow-y-auto whitespace-pre-wrap break-words rounded-md bg-muted p-3 font-sans text-sm select-text">
          {text}
        </pre>
        <DialogFooter>
          <Button
            variant="outline"
            onClick={() => void navigator.clipboard.writeText(text).then(() => setCopied(true))}
          >
            <Copy className="mr-1 h-4 w-4" />
            {t(copied ? 'users.copied' : 'users.copy_invitation')}
          </Button>
          <Button asChild>
            {/* The desktop app hands only links with a target to the system. */}
            <a href={mail} target={isTauri() ? '_blank' : undefined} rel="noreferrer">
              <Mail className="mr-1 h-4 w-4" />
              {t('users.mail_invitation')}
            </a>
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
