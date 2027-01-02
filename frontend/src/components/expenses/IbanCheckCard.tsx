import { useMutation, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import { extractErrorMessage } from '@/api/client';
import { confirmIban } from '@/api/einvoice';
import { Button } from '@/components/ui/button';
import { Card, CardContent } from '@/components/ui/card';
import { useI18n } from '@/i18n';

/** An IBAN that came with a received invoice is not paid before a person says so. */
export function IbanCheckCard({ expenseId, reasons, iban, canConfirm }: {
  expenseId: string;
  reasons: string;
  iban: string;
  canConfirm: boolean;
}) {
  const { t } = useI18n();
  const queries = useQueryClient();
  const confirm = useMutation({
    mutationFn: () => confirmIban(expenseId, iban),
    onSuccess: () => queries.invalidateQueries({ queryKey: ['expenses'] }),
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  return (
    <Card className="border-destructive">
      <CardContent className="space-y-2 py-3 text-sm">
        <p className="font-medium">{t('germany.iban_check')}</p>
        <ul className="list-disc pl-5">
          {reasons.split(',').map((reason) => <li key={reason}>{t(`germany.einvoice_${reason}`)}</li>)}
        </ul>
        <p className="break-all font-mono">{iban}</p>
        {canConfirm && (
          <Button size="sm" variant="outline" disabled={confirm.isPending} onClick={() => confirm.mutate()}>
            {t('germany.iban_confirm')}
          </Button>
        )}
      </CardContent>
    </Card>
  );
}
