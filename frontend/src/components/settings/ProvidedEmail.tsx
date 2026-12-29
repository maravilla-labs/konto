import { Send } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { useProvidedEmail, useSendTestEmail } from '@/hooks/useEmailApi';
import { useI18n } from '@/i18n';
import { mailError } from '@/lib/mail-error';

/** Hosted Konto: emails go out without setting anything up. */
export function ProvidedEmail({ ownServer }: { ownServer: boolean }) {
  const { t } = useI18n();
  const { data: sender } = useProvidedEmail();
  const sendTest = useSendTestEmail();
  if (!sender || ownServer) return null;

  function test() {
    sendTest.mutate(undefined, {
      onSuccess: () => toast.success(`${t('mail.test_sent')} ${sender?.reply_to_email}`),
      onError: (e) => toast.error(mailError(e, t('mail.test_failed'))),
    });
  }

  return (
    <Card>
      <CardHeader><CardTitle className="text-base">{t('mail.ready')}</CardTitle></CardHeader>
      <CardContent className="space-y-3 text-sm">
        <p>{t('mail.text')}</p>
        <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1">
          <dt className="text-muted-foreground">{t('mail.from')}</dt>
          <dd className="break-words">{`${sender.from_name} <${sender.from_email}>`}</dd>
          <dt className="text-muted-foreground">{t('mail.reply_to')}</dt>
          <dd className="break-words">{sender.reply_to_email ?? '—'}</dd>
        </dl>
        <p className="text-muted-foreground">{t('mail.reminders')}</p>
        <Button variant="outline" size="sm" onClick={test} disabled={sendTest.isPending || !sender.reply_to_email}>
          <Send className="mr-1 h-3.5 w-3.5" />
          {t('mail.test')}
        </Button>
      </CardContent>
    </Card>
  );
}
