import { useState } from 'react';
import { toast } from 'sonner';
import { emailApi } from '@/api/email';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { useAuth } from '@/hooks/useAuth';
import { useI18n } from '@/i18n';
import { mailError } from '@/lib/mail-error';
import type { DunningLevel } from '@/types/dunning';

const INVOICE = 'invoice';

interface Props {
  open: boolean;
  onOpenChange: (v: boolean) => void;
  invoiceId: string;
  /** Reminder levels; none for a draft. */
  levels: DunningLevel[];
}

/** Sends the invoice or reminder email to the user themselves, changing nothing. */
export function TestMailDialog({ open, onOpenChange, invoiceId, levels }: Props) {
  const { t } = useI18n();
  const { user } = useAuth();
  const [address, setAddress] = useState<string | null>(null);
  const [what, setWhat] = useState(INVOICE);
  const [sending, setSending] = useState(false);
  const to = address ?? user?.email ?? '';

  async function send() {
    setSending(true);
    try {
      const { data } = await emailApi.sendInvoiceTest(invoiceId, {
        to: to.trim(),
        dunning_level_id: what === INVOICE ? undefined : what,
      });
      toast.success(t('testmail.sent', 'Test email sent to {email}').replace('{email}', data.sent_to));
      onOpenChange(false);
    } catch (e) {
      toast.error(mailError(e, t('testmail.failed', 'The test email could not be sent')));
    } finally {
      setSending(false);
    }
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <DialogHeader><DialogTitle>{t('testmail.title', 'Send yourself a test email')}</DialogTitle></DialogHeader>
        <form className="space-y-4" onSubmit={(e) => { e.preventDefault(); void send(); }}>
          <p className="text-sm text-muted-foreground">
            {t('testmail.hint', 'You get exactly what the customer would get, marked as test. Nothing on the invoice changes and nobody else receives it.')}
          </p>
          {levels.length > 0 && (
            <div>
              <Label>{t('testmail.what', 'What to test')}</Label>
              <Select value={what} onValueChange={setWhat}>
                <SelectTrigger><SelectValue /></SelectTrigger>
                <SelectContent>
                  <SelectItem value={INVOICE}>{t('testmail.invoice', 'Invoice email with PDF')}</SelectItem>
                  {levels.filter((l) => l.is_active).map((l) => (
                    <SelectItem key={l.id} value={l.id}>
                      {t('testmail.reminder', 'Reminder, level {level}').replace('{level}', String(l.level))}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>
          )}
          <div>
            <Label htmlFor="test-mail-to">{t('testmail.to', 'Send to')}</Label>
            <Input id="test-mail-to" type="email" value={to} onChange={(e) => setAddress(e.target.value)} />
          </div>
          <Button type="submit" className="w-full" disabled={sending || !to.trim()}>
            {t('testmail.send', 'Send test')}
          </Button>
        </form>
      </DialogContent>
    </Dialog>
  );
}
