import { useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { Button } from '@/components/ui/button';
import { ChevronLeft, ChevronRight } from 'lucide-react';
import { AnimatePresence, motion } from 'framer-motion';
import { useI18n } from '@/i18n';
import type { SupportedLanguage } from '@/lib/language';
import { LanguageStep } from '@/components/setup/LanguageStep';
import { AdminAccountStep } from '@/components/setup/AdminAccountStep';
import { CompanyInfoStep } from '@/components/setup/CompanyInfoStep';
import { AccountingConfigStep } from '@/components/setup/AccountingConfigStep';
import { RemindersStep } from '@/components/setup/RemindersStep';
import { ReviewStep } from '@/components/setup/ReviewStep';
import { SetupFrame } from '@/components/setup/SetupFrame';
import { setupApi } from '@/api/setup';
import { dunningApi } from '@/api/dunning';
import { extractErrorMessage } from '@/api/client';
import { startConnecting } from '@/lib/connect';
import { RestoreButton } from '@/components/backup/RestoreButton';
import { isTauri } from '@/lib/platform';
import type { CompanySettings } from '@/types/settings';

const isDesktop = isTauri();

const STEPS = ['language', 'account', 'company', 'accounting', 'reminders', 'review'] as const;
export type SetupStep = (typeof STEPS)[number];

const slideVariants = {
  enter: (dir: number) => ({
    x: dir > 0 ? 60 : -60,
    opacity: 0,
  }),
  center: {
    x: 0,
    opacity: 1,
  },
  exit: (dir: number) => ({
    x: dir > 0 ? -60 : 60,
    opacity: 0,
  }),
};

/** Without `settings` the books are new and get their first administrator. */
function stepsFor(settings?: CompanySettings): SetupStep[] {
  if (!settings) return [...STEPS];
  // Books that were created without the setup have no address yet.
  if (settings.street || settings.city) return ['reminders'];
  return STEPS.filter((s) => s !== 'account');
}

/** `settings`: an administrator is signed in and answers what is still open. */
export function SetupPage({ settings }: { settings?: CompanySettings }) {
  const { t, language: uiLang, setLanguage: setUiLang } = useI18n();
  const queryClient = useQueryClient();
  const [steps] = useState(() => stepsFor(settings));
  const onlyReminders = steps.length === 1;

  const [step, setStep] = useState(0);
  const [direction, setDirection] = useState(0);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const current = steps[step];

  const [language, setLanguage] = useState<SupportedLanguage>(uiLang);
  const [admin, setAdmin] = useState({ full_name: '', email: '', password: '', confirm_password: '' });
  const [company, setCompany] = useState({
    legal_name: settings?.legal_name ?? '',
    trade_name: settings?.trade_name ?? '',
    street: '',
    postal_code: settings?.postal_code ?? '',
    city: '',
    country: settings?.country || 'CH',
    legal_entity_type: settings?.legal_entity_type ?? 'GmbH',
  });
  const [accounting, setAccounting] = useState({
    default_currency: settings?.default_currency_id ?? 'cur-chf',
    chart: settings?.chart ?? 'ch-kmu',
    vat_method: settings?.vat_method ?? 'effective',
    flat_rate_percentage: settings?.flat_rate_percentage ?? '',
    date_format: settings?.date_format ?? 'dd.MM.yyyy',
    fiscal_year_start_month: String(settings?.fiscal_year_start_month ?? 1),
  });
  const [reminders, setReminders] = useState<boolean | null>(null);

  function handleLanguageChange(lang: SupportedLanguage) {
    setLanguage(lang);
    setUiLang(lang);
  }

  /** Another country brings its own legal forms, currency, chart and VAT method. */
  function handleCompanyChange(next: typeof company) {
    if (next.country !== company.country) {
      next = { ...next, legal_entity_type: 'GmbH' };
      const german = next.country === 'DE';
      if (german || company.country === 'DE') {
        setAccounting((a) => ({
          ...a,
          default_currency: german ? 'cur-eur' : 'cur-chf',
          chart: german ? 'de-04' : 'ch-kmu',
          vat_method: 'effective',
        }));
      }
    }
    setCompany(next);
  }

  function validate(): boolean {
    const errs: Record<string, string> = {};
    if (current === 'account') {
      if (!admin.full_name.trim()) errs.full_name = t('setup.name_required');
      if (!admin.email.trim() || !admin.email.includes('@')) errs.email = t('auth.valid_email_required');
      if (admin.password.length < 8) errs.password = t('setup.password_min_length');
      if (admin.password !== admin.confirm_password) errs.confirm_password = t('setup.password_mismatch');
    }
    if (current === 'company' && !company.legal_name.trim()) errs.legal_name = t('setup.legal_name_required');
    if (current === 'accounting' && accounting.vat_method === 'flat_rate') {
      const rate = parseFloat(accounting.flat_rate_percentage);
      if (!(rate > 0 && rate <= 10)) errs.flat_rate_percentage = t('setup.flat_rate_required');
    }
    if (current === 'reminders' && reminders === null) errs.reminders = t('setup.reminders_required');
    setErrors(errs);
    return Object.keys(errs).length === 0;
  }

  function goTo(next: number) {
    setDirection(next > step ? 1 : -1);
    setStep(next);
    setErrors({});
  }

  function goNext() {
    if (!validate()) return;
    if (onlyReminders) void complete();
    else goTo(step + 1);
  }

  function goBack() {
    goTo(Math.max(step - 1, 0));
  }

  async function complete() {
    setError(null);
    setSaving(true);
    try {
      if (onlyReminders) await dunningApi.setAutomatic(reminders === true);
      else await save();
      // The screens around this page notice that nothing is open any more.
      if (settings) await queryClient.invalidateQueries();
      else window.location.href = '/dashboard';
    } catch (err) {
      setError(extractErrorMessage(err));
    } finally {
      setSaving(false);
    }
  }

  async function save() {
    const answers = {
      legal_name: company.legal_name,
      trade_name: company.trade_name || undefined,
      street: company.street || undefined,
      postal_code: company.postal_code || undefined,
      city: company.city || undefined,
      country: company.country || undefined,
      legal_entity_type: company.legal_entity_type || undefined,
      default_currency: accounting.default_currency || undefined,
      chart: accounting.chart,
      vat_method: accounting.vat_method || undefined,
      flat_rate_percentage:
        accounting.vat_method === 'flat_rate' ? parseFloat(accounting.flat_rate_percentage) || undefined : undefined,
      date_format: accounting.date_format || undefined,
      fiscal_year_start_month: parseInt(accounting.fiscal_year_start_month) || undefined,
      automatic_reminders: reminders === true,
    };
    if (settings) {
      await setupApi.configureCompany(answers);
      return;
    }
    const { data } = await setupApi.complete({
      ...answers,
      admin_email: admin.email,
      admin_password: admin.password,
      admin_full_name: admin.full_name,
      admin_language: language,
    });
    const { access_token, refresh_token } = data;
    localStorage.setItem('konto_tokens', JSON.stringify({ access_token, refresh_token }));
  }

  return (
    <SetupFrame steps={steps} step={step}>
      {/* Card */}
      <motion.div
        className="flex flex-col rounded-2xl border border-white/20 bg-white/90 backdrop-blur-xl shadow-lg shadow-black/[0.06]"
        style={{ maxHeight: 'calc(100vh - 180px)' }}
        initial={{ opacity: 0, y: 16 }}
        animate={{ opacity: 1, y: 0 }}
        transition={{ delay: 0.2, duration: 0.4 }}
      >
        <div className="flex-1 overflow-y-auto p-5 sm:p-6">
          <AnimatePresence mode="wait" custom={direction}>
            <motion.div
              key={step}
              custom={direction}
              variants={slideVariants}
              initial="enter"
              animate="center"
              exit="exit"
              transition={{ duration: 0.25, ease: 'easeInOut' }}
            >
              {current === 'language' && <LanguageStep value={language} onChange={handleLanguageChange} />}
              {current === 'language' && !settings && isDesktop && (
                <div className="mt-5 flex flex-col items-center gap-2 text-center text-sm text-[#1B2B4B]/60">
                  {t('backup.setup_hint')}
                  <RestoreButton size="sm" />
                  <Button variant="ghost" size="sm" className="text-[#1B2B4B]" onClick={() => void startConnecting()}>
                    {t('cloud.connect')}
                  </Button>
                </div>
              )}
              {current === 'account' && <AdminAccountStep value={admin} onChange={setAdmin} errors={errors} />}
              {current === 'company' && <CompanyInfoStep value={company} onChange={handleCompanyChange} errors={errors} />}
              {current === 'accounting' && <AccountingConfigStep german={company.country === 'DE'} value={accounting} onChange={setAccounting} errors={errors} />}
              {current === 'reminders' && (
                <RemindersStep value={reminders} onChange={(automatic) => { setReminders(automatic); setErrors({}); }} error={errors.reminders} existing={onlyReminders} />
              )}
              {current === 'review' && (
                <ReviewStep
                  data={{ language, admin: settings ? undefined : admin, company, accounting, reminders: reminders === true }}
                  onGoToStep={(name) => goTo(steps.indexOf(name))}
                  onComplete={() => void complete()}
                  isSubmitting={saving}
                  error={error}
                />
              )}
            </motion.div>
          </AnimatePresence>
          {onlyReminders && error && <p role="alert" className="mt-3 text-sm text-[#C1272D]">{error}</p>}
        </div>

        {/* Navigation — pinned at bottom */}
        {current !== 'review' && (
          <div className="shrink-0 border-t border-[#E8E6E1]/40 px-5 py-3 sm:px-6 flex items-center justify-between">
            <Button
              type="button"
              variant="ghost"
              onClick={goBack}
              disabled={step === 0}
              className={`text-[#1B2B4B]/40 hover:text-[#1B2B4B] transition-colors font-medium ${onlyReminders ? 'invisible' : ''}`}
            >
              <ChevronLeft className="mr-1 h-4 w-4" />
              {t('setup.back', 'Back')}
            </Button>
            <Button
              type="button"
              onClick={goNext}
              disabled={saving}
              className="bg-[#1B2B4B] hover:bg-[#0F1D33] text-white px-5 h-9 rounded-lg text-sm font-medium transition-colors"
            >
              {onlyReminders ? t('common.save') : t('setup.next', 'Next')}
              <ChevronRight className="ml-1 h-4 w-4" />
            </Button>
          </div>
        )}
      </motion.div>
    </SetupFrame>
  );
}
