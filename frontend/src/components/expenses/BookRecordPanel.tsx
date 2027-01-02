import { useState } from 'react';
import { toast } from 'sonner';
import { Trash2 } from 'lucide-react';
import { extractErrorMessage } from '@/api/client';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import {
  Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle,
} from '@/components/ui/dialog';
import { useDeleteExpense } from '@/hooks/useApi';
import { useAccess } from '@/hooks/useAccess';
import { useBookPayments, useLinkBookPayment } from '@/hooks/useExpenseBooks';
import { useI18n } from '@/i18n';

interface Props {
  id: string;
  status: string;
  onRemoved: () => void;
}

/** For an expense made from booked entries: what that means, and what can be done. */
export function BookRecordPanel({ id, status, onRemoved }: Props) {
  const { t } = useI18n();
  const { canKeepBooks } = useAccess();
  const remove = useDeleteExpense();
  const link = useLinkBookPayment(id);
  const { data: payments } = useBookPayments(id, canKeepBooks && status === 'approved');
  const [asking, setAsking] = useState(false);

  function confirmRemove() {
    remove.mutate(id, {
      onSuccess: () => { toast.success(t('books.removed')); onRemoved(); },
      onError: (err) => { toast.error(extractErrorMessage(err)); setAsking(false); },
    });
  }

  return (
    <Card>
      <CardContent className="flex flex-col gap-3 py-3 sm:flex-row sm:items-center sm:justify-between">
        <div className="space-y-1">
          <Badge variant="secondary">{t('books.badge')}</Badge>
          <p className="text-sm text-muted-foreground">{t('books.note')}</p>
        </div>
        {canKeepBooks && (
          <Button variant="outline" size="sm" onClick={() => setAsking(true)}>
            <Trash2 className="mr-1 h-3.5 w-3.5" /> {t('books.remove')}
          </Button>
        )}
      </CardContent>
      {!!payments?.length && (
        <>
          <CardHeader className="pt-0">
            <CardTitle className="text-base">{t('books.found_title')}</CardTitle>
          </CardHeader>
          <CardContent className="space-y-2">
            <p className="text-sm">{t('books.found_text')}</p>
            {payments.map((p) => (
              <div key={p.entry_id} className="flex flex-wrap items-center justify-between gap-2 text-sm">
                <span>{p.date} {p.description}</span>
                <Button
                  size="sm"
                  disabled={link.isPending}
                  onClick={() => link.mutate(p.entry_id, {
                    onSuccess: () => toast.success(t('books.linked')),
                    onError: (err) => toast.error(extractErrorMessage(err)),
                  })}
                >
                  {t('books.link')}
                </Button>
              </div>
            ))}
          </CardContent>
        </>
      )}
      <Dialog open={asking} onOpenChange={setAsking}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>{t('books.remove_title')}</DialogTitle>
            <DialogDescription>{t('books.remove_text')}</DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setAsking(false)}>{t('books.keep')}</Button>
            <Button variant="destructive" onClick={confirmRemove} disabled={remove.isPending}>
              {t('books.remove')}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </Card>
  );
}
