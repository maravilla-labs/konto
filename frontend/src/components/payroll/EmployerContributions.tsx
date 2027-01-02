import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table';
import { useI18n } from '@/i18n';
import { formatAmount } from '@/lib/format';
import type { PayrollRunLine } from '@/types/payroll-run';

export function EmployerContributions({ lines }: { lines: PayrollRunLine[] }) {
  const { t } = useI18n();
  return (
    <Card>
      <CardHeader>
        <CardTitle className="text-base">{t('payroll.employer_contributions')}</CardTitle>
      </CardHeader>
      <CardContent>
        <div className="overflow-x-auto">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>{t('payroll.employee')}</TableHead>
                <TableHead className="text-right">{t('payroll.ahv_er')}</TableHead>
                <TableHead className="text-right">{t('payroll.alv_er')}</TableHead>
                <TableHead className="text-right">{t('payroll.bvg_er')}</TableHead>
                <TableHead className="text-right">{t('payroll.bu')}</TableHead>
                <TableHead className="text-right">{t('payroll.ktg_er')}</TableHead>
                <TableHead className="text-right">{t('payroll.fak')}</TableHead>
                <TableHead className="text-right font-bold">{t('payroll.total_er')}</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {lines.map((line) => (
                <TableRow key={line.id}>
                  <TableCell className="font-medium">{line.employee_name || line.employee_id}</TableCell>
                  <TableCell className="text-right">{formatAmount(line.ahv_employer)}</TableCell>
                  <TableCell className="text-right">{formatAmount(line.alv_employer)}</TableCell>
                  <TableCell className="text-right">{formatAmount(line.bvg_employer)}</TableCell>
                  <TableCell className="text-right">{formatAmount(line.bu_employer)}</TableCell>
                  <TableCell className="text-right">{formatAmount(line.ktg_employer)}</TableCell>
                  <TableCell className="text-right">{formatAmount(line.fak_employer)}</TableCell>
                  <TableCell className="text-right font-bold">{formatAmount(line.total_employer_cost)}</TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </div>
      </CardContent>
    </Card>
  );
}
