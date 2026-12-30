import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { useBankAccounts } from '@/hooks/useSettingsApi';
import { useI18n } from '@/i18n';

interface Props {
  value: string;
  onChange: (id: string) => void;
  /** Offers all accounts together, as an empty value. */
  withAll?: boolean;
}

export function BankAccountSelect({ value, onChange, withAll }: Props) {
  const { t } = useI18n();
  const { data } = useBankAccounts();
  return (
    <Select value={value || (withAll ? 'all' : '')} onValueChange={(next) => onChange(next === 'all' ? '' : next)}>
      <SelectTrigger className="w-72" aria-label={t('bank.choose_account')}>
        <SelectValue placeholder={t('bank.choose_account')} />
      </SelectTrigger>
      <SelectContent>
        {withAll && <SelectItem value="all">{t('bank.all_accounts')}</SelectItem>}
        {(data ?? []).map((account: { id: string; name: string; iban: string }) => (
          <SelectItem key={account.id} value={account.id}>{account.name} ({account.iban})</SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}
