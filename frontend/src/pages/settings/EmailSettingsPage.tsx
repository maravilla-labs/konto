import { useState } from 'react';
import { Send } from 'lucide-react';
import { toast } from 'sonner';
import { EmailProviderChoice, EmailProviderFields } from '@/components/settings/EmailProviderFields';
import { ProvidedEmail } from '@/components/settings/ProvidedEmail';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Skeleton } from '@/components/ui/skeleton';
import { Switch } from '@/components/ui/switch';
import { useEmailSettings, useSendTestEmail, useUpdateEmailSettings } from '@/hooks/useEmailApi';
import { useI18n } from '@/i18n';
import { mailError } from '@/lib/mail-error';
import type { EmailProvider, EmailSettings, UpdateEmailSettings } from '@/types/email';

const defaultForm: UpdateEmailSettings = {
  provider: 'smtp',
  smtp_host: '',
  smtp_port: 587,
  smtp_username: '',
  smtp_password: '',
  smtp_encryption: 'starttls',
  from_email: '',
  from_name: '',
  reply_to_email: '',
  bcc_email: '',
  is_active: false,
};

const SENDER_FIELDS = [
  { field: 'from_email', type: 'email', placeholder: 'invoice@example.com' },
  { field: 'from_name', type: 'text', placeholder: '' },
  { field: 'reply_to_email', type: 'email', placeholder: 'mail.optional' },
  { field: 'bcc_email', type: 'email', placeholder: 'mail.optional' },
] as const;

function toForm(data: EmailSettings): UpdateEmailSettings {
  return {
    provider: data.provider ?? 'smtp',
    smtp_host: data.smtp_host,
    smtp_port: data.smtp_port,
    smtp_username: data.smtp_username,
    smtp_password: data.smtp_password,
    smtp_encryption: data.smtp_encryption,
    from_email: data.from_email,
    from_name: data.from_name,
    reply_to_email: data.reply_to_email ?? '',
    bcc_email: data.bcc_email ?? '',
    is_active: data.is_active,
  };
}

export function EmailSettingsPage() {
  const { data, isLoading } = useEmailSettings();
  if (isLoading) {
    return (
      <div className="space-y-4">
        <Skeleton className="h-8 w-48" />
        <Skeleton className="h-64 w-full" />
      </div>
    );
  }
  return <EmailSettingsForm data={data ?? null} />;
}

function EmailSettingsForm({ data }: { data: EmailSettings | null }) {
  const { t } = useI18n();
  const updateSettings = useUpdateEmailSettings();
  const sendTest = useSendTestEmail();
  const [form, setForm] = useState<UpdateEmailSettings>(data ? toForm(data) : defaultForm);
  const busy = updateSettings.isPending || sendTest.isPending;

  function set(field: keyof UpdateEmailSettings, value: string | number | boolean) {
    setForm({ ...form, [field]: value });
  }

  /** What is stored belongs to one provider only. */
  function setProvider(provider: EmailProvider) {
    const stored = data && (data.provider ?? 'smtp') === provider;
    setForm({ ...form, provider, smtp_password: stored ? data.smtp_password : '' });
  }

  function save(then: () => void) {
    updateSettings.mutate(form, {
      onSuccess: (r) => {
        // The key itself does not stay on the screen.
        setForm(toForm(r.data));
        then();
      },
      onError: (e) => toast.error(mailError(e, t('mail.save_failed'))),
    });
  }

  function test() {
    save(() =>
      sendTest.mutate({ own: true }, {
        onSuccess: (r) => toast.success(`${t('mail.test_sent')} ${r.data.to}`),
        onError: (e) => toast.error(mailError(e, t('mail.test_failed')), { duration: 10000 }),
      }),
    );
  }

  return (
    <div className="space-y-4">
      <div>
        <h2 className="text-lg font-semibold">{t('mail.title')}</h2>
        <p className="text-sm text-muted-foreground">{t('mail.intro')}</p>
      </div>

      <ProvidedEmail ownServer={data?.is_active ?? false} />

      <Card>
        <CardHeader><CardTitle className="text-base">{t('mail.provider')}</CardTitle></CardHeader>
        <CardContent className="space-y-5">
          <EmailProviderChoice form={form} onProvider={setProvider} />
          <EmailProviderFields form={form} set={set} />
        </CardContent>
      </Card>

      <Card>
        <CardHeader><CardTitle className="text-base">{t('mail.sender')}</CardTitle></CardHeader>
        <CardContent className="grid gap-4 sm:grid-cols-2">
          {SENDER_FIELDS.map(({ field, type, placeholder }) => (
            <div key={field}>
              <Label htmlFor={field}>{t(`mail.${field}`)}</Label>
              <Input
                id={field}
                type={type}
                value={form[field] ?? ''}
                onChange={(e) => set(field, e.target.value)}
                placeholder={placeholder && t(placeholder)}
              />
            </div>
          ))}
        </CardContent>
      </Card>

      <Card>
        <CardContent>
          <div className="flex items-center gap-3">
            <Switch id="mail-active" checked={form.is_active} onCheckedChange={(v) => set('is_active', v)} />
            <Label htmlFor="mail-active">{t('mail.active')}</Label>
          </div>
          <p className="mt-2 text-xs text-muted-foreground">{t('mail.active_hint')}</p>
        </CardContent>
      </Card>

      <div className="flex flex-wrap justify-end gap-2">
        <Button variant="outline" onClick={test} disabled={busy || !form.from_email}>
          <Send className="mr-1 h-3.5 w-3.5" />
          {sendTest.isPending ? t('mail.sending') : t('mail.save_test')}
        </Button>
        <Button onClick={() => save(() => toast.success(t('mail.settings_saved')))} disabled={busy}>
          {t('common.save')}
        </Button>
      </div>
    </div>
  );
}
