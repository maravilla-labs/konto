import { failureText } from '@/api/client';
import { useState } from 'react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table';
import { useCatchUpThirteenth, useThirteenthAccrual } from '@/hooks/useApi';
import { useAccess } from '@/hooks/useAccess';
import { useI18n } from '@/i18n';
import { formatAmount } from '@/lib/format';
import { fill } from './months';

/** What is booked for the 13th salary, and the entry that books what is missing. */
export function ThirteenthAccrualCard({ onlyOpen = false }: { onlyOpen?: boolean }) {
  const { t } = useI18n();
  const isAdmin = useAccess().role === 'admin';
  const { data } = useThirteenthAccrual();
  const catchUp = useCatchUpThirteenth();
  const [confirming, setConfirming] = useState(false);

  if (!data || (onlyOpen ? data.catch_up === 0 : data.rows.length === 0)) return null;
  const amount = `CHF ${formatAmount(data.catch_up)}`;

  function book() {
    catchUp.mutate(data!.catch_up, {
      onSuccess: () => { toast.success(t('payroll.accrual_done')); setConfirming(false); },
      onError: (err) => toast.error(failureText(err, t('payroll.accrual_failed'))),
    });
  }

  return (
    <Card>
      <CardHeader><CardTitle className="text-base">{t('payroll.accrual_title')}</CardTitle></CardHeader>
      <CardContent className="space-y-3">
        {data.catch_up !== 0 && (
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border p-3 text-sm">
            <p>{fill(t('payroll.accrual_missing'), { amount, year: data.year ?? '' })}</p>
            {isAdmin && <Button size="sm" onClick={() => setConfirming(true)}>{t('payroll.accrual_book')}</Button>}
          </div>
        )}
        {!onlyOpen && (
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>{t('payroll.accrual_employee')}</TableHead>
                <TableHead>{t('payroll.accrual_year')}</TableHead>
                <TableHead className="text-right">{t('payroll.accrual_booked')}</TableHead>
                <TableHead className="text-right">{t('payroll.accrual_expected')}</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {data.rows.map((row) => (
                <TableRow key={`${row.employee_id}-${row.year}`}>
                  <TableCell>{row.employee_name}</TableCell>
                  <TableCell>{row.year}</TableCell>
                  <TableCell className="text-right font-mono">{formatAmount(row.booked)}</TableCell>
                  <TableCell className="text-right font-mono">{formatAmount(row.expected)}</TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        )}
      </CardContent>

      <Dialog open={confirming} onOpenChange={setConfirming}>
        <DialogContent>
          <DialogHeader><DialogTitle>{t('payroll.accrual_confirm_title')}</DialogTitle></DialogHeader>
          <p className="text-sm">{fill(t('payroll.accrual_confirm'), { amount })}</p>
          <DialogFooter>
            <Button variant="outline" onClick={() => setConfirming(false)}>{t('common.cancel')}</Button>
            <Button onClick={book} disabled={catchUp.isPending}>{t('payroll.accrual_book')}</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </Card>
  );
}
