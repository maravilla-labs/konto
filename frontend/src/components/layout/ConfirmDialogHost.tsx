import { useSyncExternalStore } from 'react';
import {
  AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent,
  AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { useI18n } from '@/i18n';
import { answerConfirm, currentConfirm, subscribeConfirm } from '@/lib/confirm';

/** Shows the question asked with `confirmDelete`. Mounted once in the app. */
export function ConfirmDialogHost() {
  const { t } = useI18n();
  const request = useSyncExternalStore(subscribeConfirm, currentConfirm);
  if (!request) return null;
  return (
    <AlertDialog open onOpenChange={(open) => { if (!open) answerConfirm(false); }}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{t('common.confirm_delete_title')}</AlertDialogTitle>
          <AlertDialogDescription>{request.message}</AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>{t('common.cancel')}</AlertDialogCancel>
          <AlertDialogAction variant="destructive" onClick={() => answerConfirm(true)}>
            {t('common.delete')}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
