import { failureText } from '@/api/client';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import { dunningApi } from '@/api/dunning';
import { Card, CardContent } from '@/components/ui/card';
import { Label } from '@/components/ui/label';
import { Switch } from '@/components/ui/switch';
import { useSettings } from '@/hooks/useSettingsApi';
import { useI18n } from '@/i18n';

/** Whether Konto sends payment reminders without anybody asking for it. */
export function AutomaticReminders() {
  const { t } = useI18n();
  const queryClient = useQueryClient();
  const { data } = useSettings();
  const change = useMutation({
    mutationFn: (automatic: boolean) => dunningApi.setAutomatic(automatic),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ['settings'] }),
    onError: (err) => toast.error(failureText(err, t('setup.reminders_failed'))),
  });

  return (
    <Card>
      <CardContent className="flex items-start gap-3">
        <Switch
          id="automatic-reminders"
          checked={data?.automatic_reminders === true}
          disabled={!data || change.isPending}
          onCheckedChange={(on) => change.mutate(on)}
        />
        <div className="space-y-1">
          <Label htmlFor="automatic-reminders">{t('setup.reminders_auto')}</Label>
          <p className="text-sm text-muted-foreground">{t('setup.reminders_auto_desc')}</p>
        </div>
      </CardContent>
    </Card>
  );
}
