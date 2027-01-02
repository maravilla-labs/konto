import { failureText } from '@/api/client';
import { useState } from 'react';
import { Link } from 'react-router-dom';
import { Button } from '@/components/ui/button';
import {
  useSendDocument,
  useAcceptDocument,
  useRejectDocument,
  useDeleteDocument,
} from '@/hooks/useDocumentsApi';
import { DocumentConvertDialog } from './DocumentConvertDialog';
import { toast } from 'sonner';
import { Pencil, Send, CheckCircle, XCircle, Trash2, RefreshCw } from 'lucide-react';
import { useI18n } from '@/i18n';

interface DocumentStatusActionsProps {
  id: string;
  docType: string;
  status: string;
  title: string;
  onDeleted: () => void;
}

export function DocumentStatusActions({
  id,
  docType,
  status,
  title,
  onDeleted,
}: DocumentStatusActionsProps) {
  const { t } = useI18n();
  const sendDoc = useSendDocument();
  const acceptDoc = useAcceptDocument();
  const rejectDoc = useRejectDocument();
  const deleteDoc = useDeleteDocument();
  const [convertOpen, setConvertOpen] = useState(false);

  function handleSend() {
    sendDoc.mutate(id, {
      onSuccess: () => toast.success(t('x.document_sent')),
      onError: (err) => toast.error(failureText(err, t('x.failed_to_send_document'))),
    });
  }

  function handleAccept() {
    acceptDoc.mutate(id, {
      onSuccess: () => toast.success(t('x.document_accepted')),
      onError: (err) => toast.error(failureText(err, t('x.failed_to_accept_document'))),
    });
  }

  function handleReject() {
    rejectDoc.mutate(id, {
      onSuccess: () => toast.success(t('x.document_rejected')),
      onError: (err) => toast.error(failureText(err, t('x.failed_to_reject_document'))),
    });
  }

  function handleDelete() {
    deleteDoc.mutate(id, {
      onSuccess: () => {
        toast.success(t('x.document_deleted'));
        onDeleted();
      },
      onError: (err) => toast.error(failureText(err, t('x.failed_to_delete_document'))),
    });
  }

  const targetType = getConvertTarget(docType);

  return (
    <div className="flex flex-wrap gap-2">
      {status === 'draft' && (
        <>
          <Button asChild variant="outline" size="sm">
            <Link to={`/documents/${id}/edit`}>
              <Pencil className="mr-1 h-3.5 w-3.5" /> {t('x.edit')}
            </Link>
          </Button>
          <Button size="sm" onClick={handleSend} disabled={sendDoc.isPending}>
            <Send className="mr-1 h-3.5 w-3.5" /> {t('x.send')}
          </Button>
          <Button
            variant="destructive"
            size="sm"
            onClick={handleDelete}
            disabled={deleteDoc.isPending}
          >
            <Trash2 className="mr-1 h-3.5 w-3.5" /> {t('x.delete')}
          </Button>
        </>
      )}

      {status === 'sent' && (
        <>
          <Button size="sm" onClick={handleAccept} disabled={acceptDoc.isPending}>
            <CheckCircle className="mr-1 h-3.5 w-3.5" /> {t('x.accept')}
          </Button>
          <Button
            variant="destructive"
            size="sm"
            onClick={handleReject}
            disabled={rejectDoc.isPending}
          >
            <XCircle className="mr-1 h-3.5 w-3.5" /> {t('x.reject')}
          </Button>
        </>
      )}

      {(status === 'accepted' || status === 'signed') && targetType && (
        <Button size="sm" variant="outline" onClick={() => setConvertOpen(true)}>
          <RefreshCw className="mr-1 h-3.5 w-3.5" /> {t('x.convert_to')} {targetType}
        </Button>
      )}

      {targetType && (
        <DocumentConvertDialog
          open={convertOpen}
          onOpenChange={setConvertOpen}
          documentId={id}
          documentTitle={title}
          sourceType={docType}
          targetType={targetType}
        />
      )}
    </div>
  );
}

function getConvertTarget(docType: string): string | null {
  switch (docType) {
    case 'quote':
    case 'offer':
      return 'sow';
    case 'sow':
      return 'contract';
    default:
      return null;
  }
}
