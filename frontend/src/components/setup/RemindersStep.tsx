import { useI18n } from '@/i18n';

interface RemindersStepProps {
  value: boolean | null;
  onChange: (automatic: boolean) => void;
  error?: string;
  /** Asked for books that are already in use. */
  existing: boolean;
}

/** Nothing is chosen beforehand, because reminders go to customers. */
export function RemindersStep({ value, onChange, error, existing }: RemindersStepProps) {
  const { t } = useI18n();
  const options = [
    { automatic: false, title: t('setup.reminders_self'), text: t('setup.reminders_self_desc') },
    { automatic: true, title: t('setup.reminders_auto'), text: t('setup.reminders_auto_desc') },
  ];

  return (
    <fieldset className="space-y-5">
      <legend className="sr-only">{t('setup.reminders_title')}</legend>
      <div className="text-center">
        <h2 className="text-xl sm:text-2xl text-[#1B2B4B]" style={{ fontFamily: "'DM Serif Display', serif" }}>
          {t('setup.reminders_title')}
        </h2>
        <p className="mt-1.5 text-sm text-[#1B2B4B]/60">{t('setup.reminders_desc')}</p>
        {existing && <p className="mt-1.5 text-sm text-[#1B2B4B]/60">{t('setup.reminders_existing')}</p>}
      </div>
      <div className="space-y-3">
        {options.map(({ automatic, title, text }) => (
          <label
            key={title}
            className={`flex cursor-pointer items-start gap-3 rounded-xl border-2 p-4 transition-colors has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-[#1B2B4B]/40 ${
              value === automatic
                ? 'border-[#1B2B4B] bg-[#1B2B4B]/[0.03]'
                : 'border-[#E8E6E1] bg-white hover:border-[#1B2B4B]/20'
            }`}
          >
            <input
              type="radio"
              name="automatic_reminders"
              className="mt-1 accent-[#1B2B4B]"
              checked={value === automatic}
              onChange={() => onChange(automatic)}
            />
            <span>
              <span className="block text-sm font-medium text-[#1B2B4B]">{title}</span>
              <span className="mt-0.5 block text-sm text-[#1B2B4B]/60">{text}</span>
            </span>
          </label>
        ))}
      </div>
      {error && <p role="alert" className="text-xs text-[#C1272D]">{error}</p>}
    </fieldset>
  );
}
