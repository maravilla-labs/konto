import { useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { Lock } from 'lucide-react';
import { toast } from 'sonner';
import { extractErrorMessage } from '@/api/client';
import { settingsApi } from '@/api/settings';
import {
  AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription,
  AlertDialogFooter, AlertDialogHeader, AlertDialogTitle, AlertDialogTrigger,
} from '@/components/ui/alert-dialog';
import { Button } from '@/components/ui/button';
import { Card, CardContent } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { useSettings } from '@/hooks/useSettingsApi';
import { useI18n } from '@/i18n';
import { isGermanCompany } from '@/lib/books';

/** Locks German books up to a day, usually after the VAT return for it. */
export function BooksLockCard() {
  const { t } = useI18n();
  const { data } = useSettings();
  const queryClient = useQueryClient();
  const [until, setUntil] = useState('');
  if (!isGermanCompany()) return null;

  async function lock() {
    try {
      await settingsApi.lockBooks(until);
      await queryClient.invalidateQueries({ queryKey: ['settings'] });
      setUntil('');
    } catch (error) {
      toast.error(extractErrorMessage(error));
    }
  }

  return (
    <Card>
      <CardContent className="flex flex-wrap items-center justify-between gap-3 py-4">
        <div>
          <p className="text-sm font-medium">{t('germany.lock_title')}</p>
          <p className="text-xs text-muted-foreground">
            {data?.books_locked_until
              ? `${t('germany.locked_until')} ${data.books_locked_until}`
              : t('germany.lock_hint')}
          </p>
        </div>
        <div className="flex items-center gap-2">
          <Input type="date" className="w-44" value={until} onChange={(e) => setUntil(e.target.value)} />
          <AlertDialog>
            <AlertDialogTrigger asChild>
              <Button variant="outline" disabled={!until}>
                <Lock className="mr-2 h-4 w-4" />
                {t('germany.lock_action')}
              </Button>
            </AlertDialogTrigger>
            <AlertDialogContent>
              <AlertDialogHeader>
                <AlertDialogTitle>{t('germany.lock_title')}</AlertDialogTitle>
                <AlertDialogDescription>{t('germany.lock_confirm')} ({until})</AlertDialogDescription>
              </AlertDialogHeader>
              <AlertDialogFooter>
                <AlertDialogCancel>{t('common.cancel', 'Cancel')}</AlertDialogCancel>
                <AlertDialogAction onClick={lock}>{t('germany.lock_action')}</AlertDialogAction>
              </AlertDialogFooter>
            </AlertDialogContent>
          </AlertDialog>
        </div>
      </CardContent>
    </Card>
  );
}
