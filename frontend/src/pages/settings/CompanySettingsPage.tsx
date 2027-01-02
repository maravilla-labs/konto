import { GermanCompanyFields } from './GermanCompanyFields';
import { isGermanChart } from '@/lib/books';
import { useState, useEffect, useRef } from 'react';
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select';
import { Skeleton } from '@/components/ui/skeleton';
import { Switch } from '@/components/ui/switch';
import { useSettings, useUpdateSettings, useUploadLogo } from '@/hooks/useSettingsApi';
import { useCurrencies } from '@/hooks/useApi';
import { toast } from 'sonner';
import { Upload, AlertTriangle } from 'lucide-react';
import type { UpdateCompanySettings } from '@/types/settings';
import { SUPPORTED_LANGUAGES } from '@/lib/language';
import { isLocalDesktop } from '@/lib/cloud';
import { resolveUploadUrl } from '@/lib/platform';
import { resetDatabase } from '@/lib/native';
import { backupErrorMessage } from '@/lib/backup';
import { confirmDelete } from '@/lib/confirm';
import { NumberingCard } from '@/components/settings/NumberingCard';
import { useI18n } from '@/i18n';
import { extractErrorMessage, failureText } from '@/api/client';
import { isGermanCompany } from '@/lib/books';
import { translate } from '@/i18n/translate';

const vatMethods = [
  { value: 'effective', get label() { return translate('x.effective_method'); } },
  { value: 'flat_rate', get label() { return translate('x.flat_rate_method_saldosteuersatz'); } },
  { value: 'net_tax', get label() { return translate('x.net_tax_rate_method'); } },
];

export function CompanySettingsPage() {
  const { data, isLoading } = useSettings();
  const updateSettings = useUpdateSettings();
  const uploadLogo = useUploadLogo();
  const { data: currencies } = useCurrencies();
  const fileRef = useRef<HTMLInputElement>(null);
  const [resetting, setResetting] = useState(false);
  const { t } = useI18n();
  const isDesktop = isLocalDesktop();

  const [form, setForm] = useState<UpdateCompanySettings>({
    legal_name: '',
    trade_name: '',
    street: '',
    postal_code: '',
    city: '',
    country: 'CH',
    email: '',
    phone: '',
    website: '',
    vat_number: '',
    vat_method: 'effective',
    flat_rate_percentage: null,
    register_number: '',
    default_currency_id: '',
    date_format: 'dd.MM.yyyy',
    number_format: 'ch',
    ui_language: 'en',
    fiscal_year_start_month: 1,
    tax_id_label: 'UID/MWST',
    audit_optout: true,
  });

  useEffect(() => {
    if (data) {
      setForm({
        legal_name: data.legal_name,
        trade_name: data.trade_name ?? '',
        street: data.street,
        postal_code: data.postal_code,
        city: data.city,
        country: data.country,
        email: data.email ?? '',
        phone: data.phone ?? '',
        website: data.website ?? '',
        vat_number: data.vat_number ?? '',
        vat_method: data.vat_method,
        flat_rate_percentage: data.flat_rate_percentage ? parseFloat(data.flat_rate_percentage) : null,
        register_number: data.register_number ?? '',
        eur_payment_code: data.eur_payment_code,
        tax_number: data.tax_number ?? '',
        registered_seat: data.registered_seat ?? '',
        register_court: data.register_court ?? '',
        managing_directors: data.managing_directors ?? '',
        supervisory_chair: data.supervisory_chair ?? '',
        default_currency_id: data.default_currency_id ?? '',
        date_format: data.date_format ?? 'dd.MM.yyyy',
        number_format: data.number_format ?? 'ch',
        ui_language: data.ui_language ?? 'en',
        fiscal_year_start_month: data.fiscal_year_start_month ?? 1,
        tax_id_label: data.tax_id_label ?? 'UID/MWST',
        audit_optout: data.audit_optout ?? true,
        vat_on_payment: data.vat_on_payment ?? false,
        project_number_auto: data.project_number_auto ?? false,
        project_number_prefix: data.project_number_prefix ?? 'P-',
        project_number_start: data.project_number_start ?? 1,
        project_number_min_length: data.project_number_min_length ?? 3,
        project_number_restart_yearly: data.project_number_restart_yearly ?? false,
        customer_number_auto: data.customer_number_auto ?? false,
        customer_number_prefix: data.customer_number_prefix ?? 'K-',
        customer_number_start: data.customer_number_start ?? 1,
        customer_number_min_length: data.customer_number_min_length ?? 6,
        customer_number_restart_yearly: data.customer_number_restart_yearly ?? false,
        employee_number_auto: data.employee_number_auto ?? false,
        employee_number_prefix: data.employee_number_prefix ?? 'M-',
        employee_number_start: data.employee_number_start ?? 1,
        employee_number_min_length: data.employee_number_min_length ?? 3,
        employee_number_restart_yearly: data.employee_number_restart_yearly ?? false,
      });
    }
  }, [data]);

  function handleSave() {
    if (form.vat_method === 'flat_rate' && !((form.flat_rate_percentage ?? 0) > 0 && (form.flat_rate_percentage ?? 0) <= 10)) {
      toast.error(t('setup.flat_rate_required'));
      return;
    }
    updateSettings.mutate(form, {
      onSuccess: () => toast.success(t('x.settings_saved')),
      onError: (err) => toast.error(extractErrorMessage(err)),
    });
  }

  function handleLogoUpload(e: React.ChangeEvent<HTMLInputElement>) {
    const file = e.target.files?.[0];
    if (!file) return;
    uploadLogo.mutate(file, {
      onSuccess: () => toast.success(t('x.logo_uploaded')),
      onError: (err) => toast.error(failureText(err, t('x.failed_to_upload_logo'))),
    });
  }

  function set(field: keyof UpdateCompanySettings, value: string) {
    setForm({ ...form, [field]: value });
  }

  if (isLoading) {
    return (
      <div className="space-y-4">
        <Skeleton className="h-8 w-48" />
        <Skeleton className="h-64 w-full" />
      </div>
    );
  }

  return (
    <div className="space-y-4">
      <div>
        <h2 className="text-lg font-semibold">{t('x.company_settings')}</h2>
        <p className="text-sm text-muted-foreground">{t('x.manage_your_company_information')}</p>
      </div>

      <Card>
        <CardHeader>
          <CardTitle className="text-base">{t('x.logo')}</CardTitle>
        </CardHeader>
        <CardContent>
          <div className="flex items-center gap-4">
            {data?.logo_url ? (
              <img src={resolveUploadUrl(data.logo_url) ?? ''} alt={t('x.logo')} className="h-16 w-16 rounded object-contain border" />
            ) : (
              <div className="flex h-16 w-16 items-center justify-center rounded border bg-muted text-xs text-muted-foreground">
                {t('x.no_logo')}
              </div>
            )}
            <div>
              <input ref={fileRef} type="file" accept="image/*" className="hidden" onChange={handleLogoUpload} />
              <Button variant="outline" size="sm" onClick={() => fileRef.current?.click()} disabled={uploadLogo.isPending}>
                <Upload className="mr-1 h-3.5 w-3.5" /> {t('x.upload_logo')}
              </Button>
            </div>
          </div>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle className="text-base">{t('x.company_details')}</CardTitle>
        </CardHeader>
        <CardContent className="space-y-4">
          <div className="grid gap-4 sm:grid-cols-2">
            <div>
              <Label>{t('x.legal_name')}</Label>
              <Input value={form.legal_name} onChange={(e) => set('legal_name', e.target.value)} />
            </div>
            <div>
              <Label>{t('x.trade_name')}</Label>
              <Input value={form.trade_name ?? ''} onChange={(e) => set('trade_name', e.target.value)} placeholder={t('x.optional')} />
            </div>
          </div>
          <div>
            <Label>{t('x.street')}</Label>
            <Input value={form.street} onChange={(e) => set('street', e.target.value)} />
          </div>
          <div className="grid gap-4 sm:grid-cols-4">
            <div>
              <Label>{t('x.postal_code')}</Label>
              <Input value={form.postal_code} onChange={(e) => set('postal_code', e.target.value)} />
            </div>
            <div>
              <Label>{t('x.city')}</Label>
              <Input value={form.city} onChange={(e) => set('city', e.target.value)} />
            </div>
            <div>
              <Label>{t('x.country')}</Label>
              <Input value={form.country} onChange={(e) => set('country', e.target.value)} />
            </div>
          </div>
          <div className="grid gap-4 sm:grid-cols-2">
            <div>
              <Label>{t('x.email')}</Label>
              <Input type="email" value={form.email ?? ''} onChange={(e) => set('email', e.target.value)} />
            </div>
            <div>
              <Label>{t('x.phone')}</Label>
              <Input value={form.phone ?? ''} onChange={(e) => set('phone', e.target.value)} />
            </div>
          </div>
          <div>
            <Label>{t('x.website')}</Label>
            <Input value={form.website ?? ''} onChange={(e) => set('website', e.target.value)} />
          </div>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle className="text-base">{t('x.tax_registration')}</CardTitle>
        </CardHeader>
        <CardContent className="space-y-4">
          <div className="grid gap-4 sm:grid-cols-2">
            <div>
              <Label>{t('x.vat_number')}</Label>
              <Input value={form.vat_number ?? ''} onChange={(e) => set('vat_number', e.target.value)} placeholder={isGermanCompany() ? 'DE123456789' : t('x.e_g_che_123_456_789_mwst')} />
            </div>
            <div>
              <Label>{t('x.vat_method')}</Label>
              <Select value={form.vat_method} onValueChange={(v) => set('vat_method', v)}>
                <SelectTrigger><SelectValue /></SelectTrigger>
                <SelectContent>
                  {vatMethods.filter((m) => !isGermanCompany() || m.value !== 'flat_rate').map((m) => (
                    <SelectItem key={m.value} value={m.value}>{m.label}</SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>
          </div>
          {form.vat_method === 'flat_rate' && (
            <div className="max-w-xs">
              <Label>{t('x.flat_rate_percentage')}</Label>
              <Input
                type="number"
                step="0.1"
                value={form.flat_rate_percentage ?? ''}
                onChange={(e) => setForm({ ...form, flat_rate_percentage: e.target.value ? parseFloat(e.target.value) : null })}
                placeholder="e.g. 6.2"
              />
              <p className="text-xs text-muted-foreground mt-1">
                {t('x.estv_approved_flat_rate_for_your_noga_co')}
              </p>
            </div>
          )}
          <div>
            <Label>{t('x.register_number_hr')}</Label>
            <Input value={form.register_number ?? ''} onChange={(e) => set('register_number', e.target.value)} placeholder={t('x.optional')} />
          </div>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle className="text-base">{t('x.regional_settings')}</CardTitle>
        </CardHeader>
        <CardContent className="space-y-4">
          <div className="grid gap-4 sm:grid-cols-2">
            <div>
              <Label>{t('germany.currency')}</Label>
              <Select
                value={form.default_currency_id ?? ''}
                onValueChange={(v) => setForm({ ...form, default_currency_id: v })}
              >
                <SelectTrigger><SelectValue /></SelectTrigger>
                <SelectContent>
                  {(currencies ?? []).map((c) => (
                    <SelectItem key={c.id} value={c.id}>{c.code} — {c.name}</SelectItem>
                  ))}
                </SelectContent>
              </Select>
              <p className="mt-1 text-xs text-muted-foreground">{t('germany.currency_fixed')}</p>
            </div>
            <div>
              <Label>{t('germany.eur_code')}</Label>
              <Select
                value={form.eur_payment_code ?? 'swiss_qr'}
                onValueChange={(v) => setForm({ ...form, eur_payment_code: v })}
              >
                <SelectTrigger><SelectValue /></SelectTrigger>
                <SelectContent>
                  <SelectItem value="swiss_qr">{t('germany.eur_code_swiss_qr')}</SelectItem>
                  <SelectItem value="girocode">{t('germany.eur_code_girocode')}</SelectItem>
                </SelectContent>
              </Select>
              <p className="mt-1 text-xs text-muted-foreground">{t('germany.eur_code_hint')}</p>
            </div>
            <div>
              <Label>{t('x.tax_id_label')}</Label>
              <Input
                value={form.tax_id_label ?? 'UID/MWST'}
                onChange={(e) => setForm({ ...form, tax_id_label: e.target.value })}
                placeholder={t('x.uid_mwst')}
              />
            </div>
            {data && isGermanChart(data.chart) && <GermanCompanyFields form={form} set={set}
              setOnPayment={(vat_on_payment) => setForm({ ...form, vat_on_payment })} />}
          </div>
          <div className="grid gap-4 sm:grid-cols-3">
            <div>
              <Label>{t('x.date_format')}</Label>
              <Select
                value={form.date_format ?? 'dd.MM.yyyy'}
                onValueChange={(v) => setForm({ ...form, date_format: v })}
              >
                <SelectTrigger><SelectValue /></SelectTrigger>
                <SelectContent>
                  <SelectItem value="dd.MM.yyyy">{t('x.dd_mm_yyyy_31_12_2025')}</SelectItem>
                  <SelectItem value="yyyy-MM-dd">{t('x.yyyy_mm_dd_2025_12_31')}</SelectItem>
                  <SelectItem value="MM/dd/yyyy">{t('x.mm_dd_yyyy_12_31_2025')}</SelectItem>
                </SelectContent>
              </Select>
            </div>
            <div>
              <Label>{t('x.number_format')}</Label>
              <Select
                value={form.number_format ?? 'ch'}
                onValueChange={(v) => setForm({ ...form, number_format: v })}
              >
                <SelectTrigger><SelectValue /></SelectTrigger>
                <SelectContent>
                  <SelectItem value="ch">{t('x.swiss_1_234_56')}</SelectItem>
                  <SelectItem value="de">{t('x.german_1_234_56')}</SelectItem>
                  <SelectItem value="en">{t('x.english_1_234_56')}</SelectItem>
                </SelectContent>
              </Select>
            </div>
            <div>
              <Label>{t('x.default_ui_language')}</Label>
              <Select
                value={form.ui_language ?? 'en'}
                onValueChange={(v) => setForm({ ...form, ui_language: v })}
              >
                <SelectTrigger><SelectValue /></SelectTrigger>
                <SelectContent>
                  {SUPPORTED_LANGUAGES.map((lang) => (
                    <SelectItem key={lang.code} value={lang.code}>
                      {lang.label}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>
            <div>
              <Label>{t('x.fiscal_year_start')}</Label>
              <Select
                value={String(form.fiscal_year_start_month ?? 1)}
                onValueChange={(v) => setForm({ ...form, fiscal_year_start_month: Number(v) })}
              >
                <SelectTrigger><SelectValue /></SelectTrigger>
                <SelectContent>
                  {['January','February','March','April','May','June','July','August','September','October','November','December'].map((m, i) => (
                    <SelectItem key={i + 1} value={String(i + 1)}>{m}</SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>
          </div>
        </CardContent>
      </Card>

      <NumberingCard
        title={t('settings.project_numbering', 'Project Numbering')}
        autoField="project_number_auto"
        prefixField="project_number_prefix"
        startField="project_number_start"
        minLengthField="project_number_min_length"
        yearlyField="project_number_restart_yearly"
        form={form}
        setForm={setForm}
      />

      <NumberingCard
        title={t('settings.customer_numbering', 'Customer Numbering')}
        autoField="customer_number_auto"
        prefixField="customer_number_prefix"
        startField="customer_number_start"
        minLengthField="customer_number_min_length"
        yearlyField="customer_number_restart_yearly"
        form={form}
        setForm={setForm}
      />

      <NumberingCard
        title={t('settings.employee_numbering', 'Employee Numbering')}
        autoField="employee_number_auto"
        prefixField="employee_number_prefix"
        startField="employee_number_start"
        minLengthField="employee_number_min_length"
        yearlyField="employee_number_restart_yearly"
        form={form}
        setForm={setForm}
      />

      {!isGermanCompany() && (
        <Card>
          <CardHeader>
            <CardTitle className="text-base">{t('x.audit_revision')}</CardTitle>
          </CardHeader>
          <CardContent>
            <div className="flex items-center justify-between">
              <div className="space-y-0.5">
                <Label>{t('x.verzicht_auf_revision_opting_out')}</Label>
                <p className="text-xs text-muted-foreground">
                  {t('x.when_enabled_the_company_opts_out_of_aud')}
                </p>
              </div>
              <Switch
                checked={form.audit_optout ?? true}
                onCheckedChange={(checked) => setForm({ ...form, audit_optout: checked })}
              />
            </div>
          </CardContent>
        </Card>
      )}

      <div className="flex justify-end">
        <Button onClick={handleSave} disabled={updateSettings.isPending}>
          {updateSettings.isPending ? t('x.saving') : t('x.save_settings')}
        </Button>
      </div>

      {isDesktop && (
        <Card className="border-destructive/50">
          <CardHeader>
            <CardTitle className="text-base flex items-center gap-2 text-destructive">
              <AlertTriangle className="h-4 w-4" />
              {t('settings.danger_zone', 'Danger Zone')}
            </CardTitle>
            <CardDescription>
              {t('settings.reset_description', 'Delete the database and start fresh. All data will be permanently lost.')}
            </CardDescription>
          </CardHeader>
          <CardContent>
            <Button
              variant="destructive"
              disabled={resetting}
              onClick={async () => {
                const confirmed = await confirmDelete(
                  t('settings.reset_confirm', 'Are you sure? This will delete ALL data and cannot be undone.')
                );
                if (!confirmed) return;
                setResetting(true);
                try {
                  await resetDatabase();
                  // App restarts automatically via Tauri
                } catch (e) {
                  toast.error(`${t('settings.reset_failed', 'Failed to reset database')}. ${backupErrorMessage(e, t)}`);
                  setResetting(false);
                }
              }}
            >
              {resetting
                ? t('settings.resetting', 'Resetting...')
                : t('settings.reset_database', 'Reset Database')}
            </Button>
          </CardContent>
        </Card>
      )}
    </div>
  );
}
