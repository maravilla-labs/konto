import { useEffect, useState } from 'react';
import { Button } from '@/components/ui/button';
import { useI18n } from '@/i18n';
import { invoke } from '@/lib/cloud';
import { isTauri } from '@/lib/platform';

const EVERY = 6 * 60 * 60 * 1000;

/**
 * Offers a new version of the desktop app. Outside the unlock gate, so a version
 * that does not start can still be replaced.
 */
export function UpdateNotice() {
  const { t } = useI18n();
  const [version, setVersion] = useState<string | null>(null);
  const [later, setLater] = useState<string | null>(null);
  const [state, setState] = useState<'idle' | 'installing' | 'failed'>('idle');

  useEffect(() => {
    if (!isTauri()) return;
    let active = true;
    const check = async () => {
      const { getCurrentWindow } = await import('@tauri-apps/api/window');
      if (getCurrentWindow().label !== 'main') return;
      // Without a connection there is simply no news.
      const found = await invoke<string | null>('update_check').catch(() => null);
      if (active && found) setVersion(found);
    };
    void check();
    const timer = setInterval(() => void check(), EVERY);
    return () => {
      active = false;
      clearInterval(timer);
    };
  }, []);

  if (!version || version === later) return null;

  async function install() {
    setState('installing');
    try {
      await invoke('update_install');
    } catch {
      setState('failed');
    }
  }

  return (
    <div role="status" className="fixed bottom-4 left-4 z-50 w-80 space-y-3 rounded-lg border bg-popover p-4 text-sm text-popover-foreground shadow-lg">
      <p className="font-medium">{`${t('update.available')} ${version}`}</p>
      <p className="text-muted-foreground">
        {t(state === 'failed' ? 'update.failed' : state === 'installing' ? 'update.installing' : 'update.hint')}
      </p>
      <div className="flex gap-2">
        <Button size="sm" disabled={state === 'installing'} onClick={() => void install()}>
          {t('update.install')}
        </Button>
        <Button size="sm" variant="ghost" disabled={state === 'installing'} onClick={() => setLater(version)}>
          {t('update.later')}
        </Button>
      </div>
    </div>
  );
}
