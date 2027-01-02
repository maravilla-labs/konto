import { useCallback, useRef, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Download, Trash2, Upload } from 'lucide-react';
import { toast } from 'sonner';
import { extractErrorMessage } from '@/api/client';
import { expensesApi } from '@/api/expenses';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { useI18n } from '@/i18n';
import { saveFile } from '@/lib/native';
import type { ExpenseReceipt } from '@/types/expense';

/** The files of an expense need the login, so they are no plain links or images. */
function ReceiptRow({ receipt, removable, onRemove }: {
  receipt: ExpenseReceipt;
  removable: boolean;
  onRemove: () => void;
}) {
  const { t } = useI18n();
  const [sure, setSure] = useState(false);
  const { data: file } = useQuery({
    queryKey: ['expenses', receipt.expense_id, 'receipt-file', receipt.id],
    queryFn: () => expensesApi.downloadReceiptFile(receipt.id).then((r) => r.data),
  });
  const showImage = useCallback((img: HTMLImageElement | null) => {
    if (!img || !file) return;
    const url = URL.createObjectURL(file);
    img.src = url;
    return () => URL.revokeObjectURL(url);
  }, [file]);

  return (
    <li className="space-y-2">
      <div className="flex flex-wrap items-center gap-2">
        <span className="break-all text-sm">{receipt.file_name}</span>
        <Button variant="ghost" size="sm" disabled={!file} aria-label={t('expenses.download_receipt')}
          onClick={() => file && saveFile(file, receipt.file_name)}>
          <Download className="h-4 w-4" />
        </Button>
        {removable && (
          <Button variant={sure ? 'destructive' : 'ghost'} size="sm" aria-label={t('expenses.delete_receipt')}
            onClick={() => (sure ? onRemove() : setSure(true))} onBlur={() => setSure(false)}>
            <Trash2 className="h-4 w-4" />
            {sure && <span className="ml-1">{t('expenses.delete_receipt')}</span>}
          </Button>
        )}
      </div>
      {receipt.mime_type.startsWith('image/') && file && (
        <img ref={showImage} alt={receipt.file_name} className="max-h-96 rounded border" />
      )}
    </li>
  );
}

/** Uploading adds a file; nothing is replaced. */
export function ReceiptList({ expenseId, canAdd, canRemove }: {
  expenseId: string;
  canAdd: boolean;
  canRemove: boolean;
}) {
  const { t } = useI18n();
  const input = useRef<HTMLInputElement>(null);
  const queries = useQueryClient();
  const refresh = () => queries.invalidateQueries({ queryKey: ['expenses'] });
  const onError = (error: unknown) => toast.error(extractErrorMessage(error));
  const { data } = useQuery({
    queryKey: ['expenses', expenseId, 'receipts'],
    queryFn: () => expensesApi.listReceipts(expenseId).then((r) => r.data),
  });
  const add = useMutation({
    mutationFn: (file: File) => expensesApi.uploadReceiptNew(expenseId, file),
    onSuccess: refresh,
    onError,
  });
  const remove = useMutation({
    mutationFn: (id: string) => expensesApi.deleteReceipt(id),
    onSuccess: refresh,
    onError,
  });

  return (
    <Card>
      <CardHeader className="flex flex-row items-center justify-between">
        <CardTitle className="text-base">{t('expenses.receipt')}</CardTitle>
        {canAdd && (
          <Button variant="outline" size="sm" onClick={() => input.current?.click()} disabled={add.isPending}>
            <Upload className="mr-1 h-3.5 w-3.5" />
            {t('expenses.add_receipt')}
          </Button>
        )}
        <input ref={input} type="file" className="hidden" accept=".pdf,.png,.jpg,.jpeg,.gif,.webp,.heic,.xlsx,.csv,.txt"
          onChange={(e) => {
            const file = e.target.files?.[0];
            if (file) add.mutate(file);
            e.target.value = '';
          }} />
      </CardHeader>
      <CardContent>
        {data?.length ? (
          <ul className="space-y-3">
            {data.map((receipt) => (
              <ReceiptRow key={receipt.id} receipt={receipt} removable={canRemove}
                onRemove={() => remove.mutate(receipt.id)} />
            ))}
          </ul>
        ) : (
          <p className="text-sm text-muted-foreground">{t('expenses.no_receipt')}</p>
        )}
      </CardContent>
    </Card>
  );
}
