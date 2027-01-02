import { toast } from 'sonner';
import { extractErrorMessage } from '@/api/client';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { useSettings, useUpdateSettings } from '@/hooks/useSettingsApi';
import { useI18n } from '@/i18n';
import type { UpdateCompanySettings } from '@/types/settings';

/** Which official rate foreign amounts are booked at; only where there is one. */
export function RateMethod() {
  const { t } = useI18n();
  const { data: settings } = useSettings();
  const update = useUpdateSettings();
  if (!settings || !['CH', 'LI'].includes(settings.jurisdiction)) return null;

  const change = (method: string) => {
    update.mutate({ ...settings, exchange_rate_method: method } as unknown as UpdateCompanySettings, {
      onSuccess: () => toast.success(t('rates.method_saved')),
      onError: (error) => toast.error(extractErrorMessage(error)),
    });
  };

  return (
    <div className="max-w-sm space-y-1">
      <Label htmlFor="rate-method">{t('rates.method')}</Label>
      <Select value={settings.exchange_rate_method} onValueChange={change}>
        <SelectTrigger id="rate-method"><SelectValue /></SelectTrigger>
        <SelectContent>
          <SelectItem value="daily">{t('rates.method_daily')}</SelectItem>
          <SelectItem value="monthly">{t('rates.method_monthly')}</SelectItem>
        </SelectContent>
      </Select>
      <p className="text-xs text-muted-foreground">{t('rates.method_hint')}</p>
    </div>
  );
}
