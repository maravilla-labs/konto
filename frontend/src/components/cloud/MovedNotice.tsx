import { useState } from 'react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { useAuth } from '@/hooks/useAuth';
import { useI18n } from '@/i18n';
import { cloudStatus, isLocalDesktop, resumeLocal, switchKonto } from '@/lib/cloud';

/** Shown on the books that were copied to the cloud and now rest here. */
export function MovedNotice() {
  const { t } = useI18n();
  const { user } = useAuth();
  const [resting, setResting] = useState(() => isLocalDesktop() && cloudStatus().moved);
  if (!resting) return null;

  async function resume() {
    try {
      await resumeLocal();
      setResting(false);
    } catch {
      toast.error(t('copy.error_other'));
    }
  }

  return (
    <div role="status" className="flex flex-wrap items-center gap-3 border-b bg-muted px-4 py-2 text-sm">
      <span className="min-w-60 flex-1">{t('copy.moved')}</span>
      {cloudStatus().known.length === 1 && (
        <Button size="sm" onClick={() => void switchKonto(cloudStatus().known[0].handle)}>{t('cloud.use_cloud')}</Button>
      )}
      {user?.role === 'admin' && (
        <Button size="sm" variant="ghost" onClick={() => void resume()}>{t('copy.resume')}</Button>
      )}
    </div>
  );
}
