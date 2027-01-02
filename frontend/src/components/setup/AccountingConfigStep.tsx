import { useI18n } from '@/i18n';
import { monthNames } from '@/lib/language';
import { Label } from '@/components/ui/label';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select';
import { Input } from '@/components/ui/input';
import { motion, AnimatePresence } from 'framer-motion';
import { translate } from '@/i18n/translate';

interface AccountingData {
  default_currency: string;
  chart: string;
  vat_method: string;
  flat_rate_percentage: string;
  date_format: string;
  fiscal_year_start_month: string;
}

interface AccountingConfigStepProps {
  /** A German company chooses its account numbers; the VAT method is given. */
  german: boolean;
  value: AccountingData;
  onChange: (data: AccountingData) => void;
  errors: Record<string, string>;
}

const DATE_FORMATS = [
  { value: 'dd.MM.yyyy', label: 'dd.MM.yyyy (31.12.2026)' },
  { value: 'dd/MM/yyyy', label: 'dd/MM/yyyy (31/12/2026)' },
  { value: 'yyyy-MM-dd', label: 'yyyy-MM-dd (2026-12-31)' },
  { value: 'MM/dd/yyyy', get label() { return translate('x.mm_dd_yyyy_12_31_2026'); } },
];

const fieldVariants = {
  hidden: { opacity: 0, y: 10 },
  visible: (i: number) => ({
    opacity: 1,
    y: 0,
    transition: { delay: i * 0.05, duration: 0.3, ease: 'easeOut' as const },
  }),
};

const selectTriggerClassName =
  'h-10 rounded-xl border-[#E8E6E1] bg-[#FAFAF8] px-4 text-sm text-[#1B2B4B] focus:border-[#1B2B4B] focus:ring-[#1B2B4B]/10';

export function AccountingConfigStep({ german, value, onChange, errors }: AccountingConfigStepProps) {
  const { t, language } = useI18n();

  const update = (field: keyof AccountingData, val: string) => {
    onChange({ ...value, [field]: val });
  };

  return (
    <div className="space-y-5">
      <div className="text-center">
        <h2
          className="text-xl sm:text-2xl text-[#1B2B4B]"
          style={{ fontFamily: "'DM Serif Display', serif" }}
        >
          {t('setup.accounting_config', 'Accounting Configuration')}
        </h2>
        <p className="mt-1.5 text-sm text-[#1B2B4B]/40 font-light">
          {t('setup.accounting_config_desc', 'Configure your accounting defaults. You can change most of these later in settings.')}
        </p>
      </div>

      <div className="space-y-4">
        <motion.div custom={0} variants={fieldVariants} initial="hidden" animate="visible" className="grid grid-cols-1 sm:grid-cols-2 gap-4">
          <div className="space-y-1.5">
            <Label className="text-xs font-semibold uppercase tracking-wider text-[#1B2B4B]/50">
              {t('setup.default_currency', 'Default Currency')}
            </Label>
            <Select value={value.default_currency} onValueChange={(v) => update('default_currency', v)}>
              <SelectTrigger className={selectTriggerClassName}>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="cur-chf">{t('x.chf_swiss_franc')}</SelectItem>
                <SelectItem value="cur-eur">{t('x.eur_euro')}</SelectItem>
                <SelectItem value="cur-usd">{t('x.usd_us_dollar')}</SelectItem>
              </SelectContent>
            </Select>
          </div>

          {!german && (
            <div className="space-y-1.5">
              <Label className="text-xs font-semibold uppercase tracking-wider text-[#1B2B4B]/50">
                {t('setup.vat_method', 'VAT Method')}
              </Label>
              <Select value={value.vat_method} onValueChange={(v) => update('vat_method', v)}>
                <SelectTrigger className={selectTriggerClassName}>
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="effective">{t('setup.vat_effective', 'Effective Method')}</SelectItem>
                  <SelectItem value="flat_rate">{t('setup.vat_flat_rate', 'Flat Rate Method')}</SelectItem>
                  <SelectItem value="exempt">{t('setup.vat_exempt', 'VAT Exempt')}</SelectItem>
                </SelectContent>
              </Select>
            </div>
          )}
        </motion.div>

        <p className="text-xs text-[#1B2B4B]/50">{t('germany.currency_fixed')}</p>

        {german && (
          <div className="space-y-1.5">
            <Label className="text-xs font-semibold uppercase tracking-wider text-[#1B2B4B]/50">
              {t('germany.chart')}
            </Label>
            <Select value={value.chart} onValueChange={(v) => update('chart', v)}>
              <SelectTrigger className={selectTriggerClassName}>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="de-04">{t('germany.chart_de-04')}</SelectItem>
                <SelectItem value="de-03">{t('germany.chart_de-03')}</SelectItem>
              </SelectContent>
            </Select>
            <p className="text-xs text-[#1B2B4B]/50">{t('germany.chart_hint')}</p>
          </div>
        )}

        <AnimatePresence>
          {value.vat_method === 'flat_rate' && (
            <motion.div
              className="space-y-1.5"
              initial={{ opacity: 0, height: 0 }}
              animate={{ opacity: 1, height: 'auto' }}
              exit={{ opacity: 0, height: 0 }}
              transition={{ duration: 0.2, ease: 'easeInOut' }}
            >
              <Label className="text-xs font-semibold uppercase tracking-wider text-[#1B2B4B]/50">
                {t('setup.flat_rate_percentage', 'Flat Rate Percentage (%)')}
              </Label>
              <Input
                type="number"
                step="0.1"
                min="0"
                max="10"
                value={value.flat_rate_percentage}
                onChange={(e) => update('flat_rate_percentage', e.target.value)}
                placeholder="6.2"
                className="h-10 rounded-xl border-[#E8E6E1] bg-[#FAFAF8] px-4 text-sm text-[#1B2B4B] placeholder:text-[#1B2B4B]/20 focus:border-[#1B2B4B] focus:ring-[#1B2B4B]/10"
              />
              {errors.flat_rate_percentage && <p className="text-xs text-[#C1272D]">{errors.flat_rate_percentage}</p>}
            </motion.div>
          )}
        </AnimatePresence>

        <motion.div custom={1} variants={fieldVariants} initial="hidden" animate="visible" className="grid grid-cols-1 sm:grid-cols-2 gap-4">
          <div className="space-y-1.5">
            <Label className="text-xs font-semibold uppercase tracking-wider text-[#1B2B4B]/50">
              {t('setup.date_format', 'Date Format')}
            </Label>
            <Select value={value.date_format} onValueChange={(v) => update('date_format', v)}>
              <SelectTrigger className={selectTriggerClassName}>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {DATE_FORMATS.map((df) => (
                  <SelectItem key={df.value} value={df.value}>{df.label}</SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>

          <div className="space-y-1.5">
            <Label className="text-xs font-semibold uppercase tracking-wider text-[#1B2B4B]/50">
              {t('setup.fiscal_year_start', 'Fiscal Year Start')}
            </Label>
            <Select value={value.fiscal_year_start_month} onValueChange={(v) => update('fiscal_year_start_month', v)}>
              <SelectTrigger className={selectTriggerClassName}>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {monthNames(language).map((name, i) => (
                  <SelectItem key={name} value={String(i + 1)}>{name}</SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
        </motion.div>
      </div>
    </div>
  );
}
