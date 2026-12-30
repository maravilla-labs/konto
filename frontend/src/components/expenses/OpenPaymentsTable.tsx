import { Link } from 'react-router-dom';
import { Pencil } from 'lucide-react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import {
  Table, TableBody, TableCell, TableHead, TableHeader, TableRow,
} from '@/components/ui/table';
import { useI18n } from '@/i18n';
import { formatAmount } from '@/lib/format';
import type { OpenPayment } from '@/types/expense-payment';
import { amountLocale } from '@/lib/books';

interface Props {
  payments: OpenPayment[];
  selected: Set<string>;
  onSelect: (selected: Set<string>) => void;
  onEdit: (payment: OpenPayment) => void;
}

export function OpenPaymentsTable({ payments, selected, onSelect, onEdit }: Props) {
  const { t } = useI18n();
  const payable = payments.filter((p) => !p.problem);

  function toggle(id: string) {
    const next = new Set(selected);
    if (!next.delete(id)) next.add(id);
    onSelect(next);
  }

  return (
    <Table>
      <TableHeader>
        <TableRow>
          <TableHead className="w-10">
            <Checkbox
              aria-label={t('expense_payments.select_all', 'Select all')}
              disabled={payable.length === 0}
              checked={payable.length > 0 && payable.every((p) => selected.has(p.expense_id))}
              onCheckedChange={(on) =>
                onSelect(new Set(on === true ? payable.map((p) => p.expense_id) : []))}
            />
          </TableHead>
          <TableHead>{t('expense_payments.number', 'Number')}</TableHead>
          <TableHead>{t('expense_payments.payee', 'Payee')}</TableHead>
          <TableHead className="hidden md:table-cell">{t('expense_payments.account', 'IBAN and reference')}</TableHead>
          <TableHead className="hidden sm:table-cell">{t('expense_payments.due', 'Due')}</TableHead>
          <TableHead className="text-right">{t('expense_payments.amount', 'Amount')}</TableHead>
          <TableHead>{t('common.status', 'Status')}</TableHead>
          <TableHead className="w-10" />
        </TableRow>
      </TableHeader>
      <TableBody>
        {payments.map((p) => (
          <TableRow key={p.expense_id}>
            <TableCell>
              <Checkbox
                aria-label={p.expense_number ?? p.expense_id}
                disabled={!!p.problem}
                checked={selected.has(p.expense_id)}
                onCheckedChange={() => toggle(p.expense_id)}
              />
            </TableCell>
            <TableCell>
              <Link
                to={`/expenses/${p.expense_id}`}
                className="font-mono text-sm font-medium text-primary hover:underline"
              >
                {p.expense_number ?? '—'}
              </Link>
            </TableCell>
            <TableCell className="text-sm">{p.payee_name ?? '—'}</TableCell>
            <TableCell className="hidden font-mono text-xs md:table-cell">
              <div>{p.iban ?? '—'}</div>
              <div className="text-muted-foreground">{p.payment_reference}</div>
            </TableCell>
            <TableCell className="hidden font-mono text-sm sm:table-cell">{p.due_date ?? '—'}</TableCell>
            <TableCell className="text-right font-mono text-sm font-medium">
              {p.currency} {formatAmount(p.amount)}
            </TableCell>
            <TableCell className="space-y-1 whitespace-normal text-xs">
              {p.problem && (
                <p className="text-destructive">{t(`expense_payments.problem_${p.problem}`, p.problem)}</p>
              )}
              {p.iban_changed && (
                <p className="text-destructive">
                  {p.approved_iban
                    ? t('expense_payments.iban_changed', 'IBAN changed since approval')
                    : t('expense_payments.iban_unapproved', 'No IBAN at approval')}
                  {p.approved_iban && (
                    <span className="block font-mono">
                      {t('expense_payments.iban_approved', 'Approved')}: {p.approved_iban}
                    </span>
                  )}
                  <span className="block font-mono">
                    {t('expense_payments.iban_now', 'Now')}: {p.iban}
                  </span>
                </p>
              )}
              {p.last_exported_at && (
                <Badge variant="outline">
                  {t('expense_payments.exported_on', 'Exported on')}{' '}
                  {new Date(p.last_exported_at).toLocaleDateString(amountLocale())}
                </Badge>
              )}
            </TableCell>
            <TableCell>
              <Button
                variant="ghost"
                size="icon"
                title={t('expense_payments.details', 'Payment details')}
                aria-label={t('expense_payments.details', 'Payment details')}
                onClick={() => onEdit(p)}
              >
                <Pencil className="h-4 w-4" />
              </Button>
            </TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  );
}
