import { useRef } from 'react';
import { useNavigate } from 'react-router-dom';
import { FileCode } from 'lucide-react';
import { toast } from 'sonner';
import { extractErrorMessage } from '@/api/client';
import { receiveEInvoice } from '@/api/einvoice';
import { Button } from '@/components/ui/button';
import { useI18n } from '@/i18n';

/** Takes an XRechnung or ZUGFeRD file and opens the expense made from it. */
export function EInvoiceImportButton() {
  const { t } = useI18n();
  const navigate = useNavigate();
  const input = useRef<HTMLInputElement>(null);

  async function take(file: File | undefined) {
    if (!file) return;
    try {
      const received = await receiveEInvoice(file);
      for (const warning of received.warnings) {
        toast.warning(t(`germany.einvoice_${warning}`), { duration: 15000 });
      }
      navigate(`/expenses/${received.expense_id}`);
    } catch (error) {
      toast.error(extractErrorMessage(error));
    }
  }

  return (
    <>
      <input ref={input} type="file" accept=".xml,.pdf" className="hidden"
        onChange={(e) => { void take(e.target.files?.[0]); e.target.value = ''; }} />
      <Button variant="outline" size="sm" onClick={() => input.current?.click()}>
        <FileCode className="mr-2 h-4 w-4" />
        {t('germany.einvoice_import')}
      </Button>
    </>
  );
}
