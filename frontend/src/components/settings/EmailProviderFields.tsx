import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { useI18n } from '@/i18n';
import type { EmailProvider, UpdateEmailSettings } from '@/types/email';

const PROVIDERS: EmailProvider[] = ['smtp', 'resend', 'brevo'];
const NAMES = { resend: 'Resend', brevo: 'Brevo' };
const PAGES = {
  resend: { key: 'https://resend.com/api-keys', domain: 'https://resend.com/domains' },
  brevo: { key: 'https://app.brevo.com/settings/keys/api', domain: 'https://app.brevo.com/senders/domain/list' },
};

interface Props {
  form: UpdateEmailSettings;
  set: (field: keyof UpdateEmailSettings, value: string | number) => void;
  onProvider: (provider: EmailProvider) => void;
}

export function EmailProviderChoice({ form, onProvider }: Omit<Props, 'set'>) {
  const { t } = useI18n();
  return (
    <fieldset className="grid gap-3 sm:grid-cols-3">
      <legend className="sr-only">{t('mail.provider')}</legend>
      {PROVIDERS.map((provider) => (
        <label
          key={provider}
          className="flex cursor-pointer items-start gap-3 rounded-lg border p-3 has-[:checked]:border-primary has-[:checked]:bg-primary/5"
        >
          <input
            type="radio"
            name="mail-provider"
            className="mt-1 accent-primary"
            checked={form.provider === provider}
            onChange={() => onProvider(provider)}
          />
          <span>
            <span className="block text-sm font-medium">{provider === 'smtp' ? t('mail.smtp') : NAMES[provider]}</span>
            <span className="mt-0.5 block text-xs text-muted-foreground">{t(`mail.${provider}_text`)}</span>
          </span>
        </label>
      ))}
    </fieldset>
  );
}

export function EmailProviderFields({ form, set }: Omit<Props, 'onProvider'>) {
  const { t } = useI18n();
  const { provider } = form;

  if (provider !== 'smtp') {
    return (
      <div className="space-y-3">
        <div className="max-w-xl">
          <Label htmlFor="mail-key">{t('mail.api_key')}</Label>
          <Input
            id="mail-key"
            type="password"
            autoComplete="off"
            value={form.smtp_password ?? ''}
            onChange={(e) => set('smtp_password', e.target.value)}
          />
        </div>
        <ul className="space-y-1.5 text-sm text-muted-foreground">
          <li>
            <Out href={PAGES[provider].key}>{t('mail.get_key')}</Out> {t(`mail.${provider}_key_hint`)}
          </li>
          <li>
            <Out href={PAGES[provider].domain}>{t('mail.verify')}</Out> {t('mail.verify_hint')}
          </li>
          {provider === 'brevo' && <li>{t('mail.brevo_ip_hint')}</li>}
        </ul>
      </div>
    );
  }

  return (
    <div className="grid gap-4 sm:grid-cols-2">
      <div>
        <Label htmlFor="mail-host">{t('mail.host')}</Label>
        <Input id="mail-host" value={form.smtp_host} onChange={(e) => set('smtp_host', e.target.value)} placeholder="smtp.example.com" />
      </div>
      <div>
        <Label htmlFor="mail-port">{t('mail.port')}</Label>
        <Input id="mail-port" type="number" value={form.smtp_port} onChange={(e) => set('smtp_port', parseInt(e.target.value) || 587)} />
      </div>
      <div>
        <Label htmlFor="mail-user">{t('mail.username')}</Label>
        <Input id="mail-user" autoComplete="off" value={form.smtp_username} onChange={(e) => set('smtp_username', e.target.value)} />
      </div>
      <div>
        <Label htmlFor="mail-password">{t('mail.password')}</Label>
        <Input id="mail-password" type="password" autoComplete="off" value={form.smtp_password ?? ''} onChange={(e) => set('smtp_password', e.target.value)} />
      </div>
      <div>
        <Label htmlFor="mail-encryption">{t('mail.encryption')}</Label>
        <Select value={form.smtp_encryption} onValueChange={(v) => set('smtp_encryption', v)}>
          <SelectTrigger id="mail-encryption" className="w-full"><SelectValue /></SelectTrigger>
          <SelectContent>
            <SelectItem value="starttls">STARTTLS (587)</SelectItem>
            <SelectItem value="ssl">SSL/TLS (465)</SelectItem>
            <SelectItem value="none">{t('mail.encryption_none')}</SelectItem>
          </SelectContent>
        </Select>
      </div>
    </div>
  );
}

function Out({ href, children }: { href: string; children: string }) {
  return (
    <a href={href} target="_blank" rel="noreferrer" className="font-medium text-foreground underline underline-offset-2">
      {children}
    </a>
  );
}
