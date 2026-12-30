import { toast } from 'sonner';
import { useI18n } from '@/i18n';
import { useUndoMatch } from '@/hooks/useBankingApi';
import { bankError } from '@/lib/bank-error';
import { confirmAction } from '@/lib/confirm';
import type { BankTransaction } from '@/types/bank-transaction';

/** Takes a match back after asking. An ignored transaction has booked nothing. */
export function useUndo() {
  const { t } = useI18n();
  const undo = useUndoMatch();
  return async (tx: BankTransaction) => {
    if (tx.status === 'matched' && !(await confirmAction(t('bank.undo_title'), t('bank.undo_text'), t('bank.undo')))) return;
    try {
      await undo.mutateAsync(tx.id);
      toast.success(t('bank.undone'));
    } catch (error) {
      // Undoing is refused for one reason only: a salary, and not an administrator.
      const refused = (error as { response?: { status?: number } }).response?.status === 403;
      toast.error(refused ? t('bank.error_salary_admin') : bankError(error));
    }
  };
}
