import { useEffect, useState } from 'react';
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { useWindowEvent } from '@/hooks/useWindowEvent';
import { useI18n } from '@/i18n';
import { putWindowAway, setMenuTexts } from '@/lib/assistants';
import { isTauri } from '@/lib/platform';

/** Says once that Konto keeps running when its window closes, and names the entries of its icon. */
export function WindowStays() {
  const { t } = useI18n();
  const [asked, setAsked] = useState(false);
  const open = t('window.open');
  const quit = t('window.quit');
  const choose = t('assistants.choose_file');

  useWindowEvent('window-stays', () => setAsked(true));

  useEffect(() => {
    if (isTauri()) void setMenuTexts(open, quit, choose).catch(() => undefined);
  }, [open, quit, choose]);

  function putAway(end: boolean) {
    setAsked(false);
    void putWindowAway(end);
  }

  return (
    <AlertDialog open={asked} onOpenChange={setAsked}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{t('window.stays_title')}</AlertDialogTitle>
          <AlertDialogDescription>{t('window.stays_text')}</AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel onClick={() => putAway(true)}>{quit}</AlertDialogCancel>
          <AlertDialogAction onClick={() => putAway(false)}>{t('window.stays_ok')}</AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
