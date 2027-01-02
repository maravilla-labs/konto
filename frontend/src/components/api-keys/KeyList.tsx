import { failureText } from '@/api/client';
import { useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import { apiKeysApi } from '@/api/api-keys';
import {
  AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription,
  AlertDialogFooter, AlertDialogHeader, AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Skeleton } from '@/components/ui/skeleton';
import { useI18n } from '@/i18n';
import { formatDate } from '@/lib/format';
import { useAuthStore } from '@/stores/authStore';
import type { ApiKey } from '@/types/api-key';

export function KeyList() {
  const { t } = useI18n();
  const me = useAuthStore((s) => s.user?.id);
  const queryClient = useQueryClient();
  const [asked, setAsked] = useState<ApiKey | null>(null);
  const { data: keys, isLoading, isError } = useQuery({
    queryKey: ['api-keys'],
    queryFn: () => apiKeysApi.list().then((r) => r.data),
  });
  const revoke = useMutation({
    mutationFn: (id: string) => apiKeysApi.revoke(id),
    onSuccess: () => toast.success(t('api.revoked')),
    onError: (err) => toast.error(failureText(err, t('api.failed'))),
    onSettled: () => queryClient.invalidateQueries({ queryKey: ['api-keys'] }),
  });

  function facts(key: ApiKey): string {
    return [
      key.user_id !== me && key.user_name,
      `${t('api.created_on')} ${formatDate(key.created_at.slice(0, 10))}`,
      key.last_used_on ? `${t('api.last_used')} ${formatDate(key.last_used_on)}` : t('api.never_used'),
      key.expires_on && !key.expired && `${t('api.valid_until')} ${formatDate(key.expires_on)}`,
    ].filter(Boolean).join(' · ');
  }

  if (isLoading) return <Skeleton className="h-12 w-full" />;
  if (isError) return <p className="text-sm text-destructive">{t('api.load_failed')}</p>;
  if (!keys?.length) return <p className="text-sm text-muted-foreground">{t('api.none')}</p>;
  return (
    <>
      <ul className="divide-y">
        {keys.map((key) => (
          <li key={key.id} className="flex items-center justify-between gap-3 py-3 first:pt-0 last:pb-0">
            <div className="min-w-0 flex-1 space-y-1">
              <div className="flex flex-wrap items-center gap-2">
                <span className="min-w-0 break-words text-sm font-medium">{key.name}</span>
                <Badge variant="outline">{t(key.read_only ? 'api.read_only' : 'api.full')}</Badge>
                {key.expired && <Badge variant="secondary">{t('api.expired')}</Badge>}
              </div>
              <p className="font-mono text-xs text-muted-foreground">{key.start}…</p>
              <p className="text-sm text-muted-foreground">{facts(key)}</p>
            </div>
            <Button size="sm" variant="outline" disabled={revoke.isPending} onClick={() => setAsked(key)}>
              {t('api.revoke')}
            </Button>
          </li>
        ))}
      </ul>
      <AlertDialog open={asked !== null} onOpenChange={(open) => { if (!open) setAsked(null); }}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t('api.revoke_title')}</AlertDialogTitle>
            <AlertDialogDescription>{t('api.revoke_text')}</AlertDialogDescription>
          </AlertDialogHeader>
          {asked && <p className="break-words text-sm font-medium">{asked.name} ({asked.start}…)</p>}
          <AlertDialogFooter>
            <AlertDialogCancel>{t('common.cancel')}</AlertDialogCancel>
            <AlertDialogAction variant="destructive" onClick={() => asked && revoke.mutate(asked.id)}>
              {t('api.revoke')}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  );
}
