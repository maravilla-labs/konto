import { useCallback } from 'react';
import { useQuery } from '@tanstack/react-query';
import { expensesApi } from '@/api/expenses';
import { Button } from '@/components/ui/button';
import { Skeleton } from '@/components/ui/skeleton';
import { useI18n } from '@/i18n';
import { saveFile } from '@/lib/native';

interface ReceiptFileProps {
  expenseId: string;
  /** Changes with every upload; its file name carries the extension. */
  url: string;
}

/** The receipt of an expense. It needs the login, so it cannot be a plain image or link. */
export function ReceiptFile({ expenseId, url }: ReceiptFileProps) {
  const { t } = useI18n();
  const { data: file, isLoading } = useQuery({
    queryKey: ['expenses', expenseId, 'receipt', url],
    queryFn: () => expensesApi.downloadReceipt(expenseId).then((r) => r.data),
  });

  const showImage = useCallback((img: HTMLImageElement | null) => {
    if (!img || !file) return;
    const objectUrl = URL.createObjectURL(file);
    img.src = objectUrl;
    return () => URL.revokeObjectURL(objectUrl);
  }, [file]);

  if (isLoading) return <Skeleton className="h-24 w-48" />;
  if (!file) {
    return (
      <p className="text-sm text-muted-foreground">
        {t('expenses.receipt_unavailable', 'The receipt could not be loaded.')}
      </p>
    );
  }
  if (file.type.startsWith('image/')) {
    return (
      <img
        ref={showImage}
        alt={t('expenses.receipt', 'Receipt')}
        className="max-h-96 rounded border"
      />
    );
  }
  return (
    <Button
      variant="link"
      className="h-auto p-0"
      onClick={() => saveFile(file, url.split('/').pop() ?? 'receipt')}
    >
      {t('expenses.download_receipt', 'Download receipt')}
    </Button>
  );
}
