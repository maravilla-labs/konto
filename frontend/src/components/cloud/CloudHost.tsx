import { useCallback, useEffect, useState } from 'react';
import { toast } from 'sonner';
import {
  AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent,
  AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { setupApi } from '@/api/setup';
import { translate } from '@/i18n/translate';
import { arrive, cloudStatus, switchKonto, type CloudKonto, takeCloudEvent } from '@/lib/cloud';
import { BooksChoice } from './BooksChoice';
import { startConnecting } from '@/lib/connect';
import { isTauri } from '@/lib/platform';

/** Reacts to links that open the desktop app. Mounted once in the app. */
export function CloudHost() {
  const [choice, setChoice] = useState<{ konto: CloudKonto; empty: boolean } | null>(null);
  const [asked, setAsked] = useState<string | null>(null);

  const take = useCallback(async () => {
    const event = await takeCloudEvent();
    if (event?.kind === 'connected') {
      const hasBooks = async () => !(await setupApi.getStatus()).data.setup_needed;
      try {
        if (await arrive(event, hasBooks)) setChoice({ konto: event, empty: event.empty });
      } catch {
        toast.error(translate('cloud.failed'));
      }
      return;
    }
    if (event?.kind === 'failed') toast.error(translate('cloud.failed'));
    if (event?.kind !== 'open') return;
    // Any web page can open such a link, so it changes nothing by itself.
    if (cloudStatus().active !== event.org) setAsked(event.org);
  }, []);

  useEffect(() => {
    if (!isTauri()) return;
    let stop: (() => void) | undefined;
    let gone = false;
    void (async () => {
      const { getCurrentWindow } = await import('@tauri-apps/api/window');
      if (getCurrentWindow().label !== 'main') return;
      const unlisten = await getCurrentWindow().listen('cloud', () => void take());
      if (gone) return unlisten();
      stop = unlisten;
      await take();
    })();
    return () => {
      gone = true;
      stop?.();
    };
  }, [take]);

  if (choice) return <BooksChoice {...choice} onClose={() => setChoice(null)} />;
  if (!asked) return null;
  const known = cloudStatus().known.some((k) => k.handle === asked);
  return (
    <AlertDialog open onOpenChange={(open) => { if (!open) setAsked(null); }}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{translate('cloud.open_title')}</AlertDialogTitle>
          <AlertDialogDescription>
            {`${asked}: ${translate(known ? 'cloud.open_known' : 'cloud.open_new')}`}
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>{translate('common.cancel')}</AlertDialogCancel>
          <AlertDialogAction onClick={() => void (known ? switchKonto(asked) : startConnecting(asked))}>
            {translate('cloud.open_action')}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
