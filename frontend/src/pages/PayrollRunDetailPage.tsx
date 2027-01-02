import { useState } from 'react';
import { useParams, useNavigate } from 'react-router-dom';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { Button } from '@/components/ui/button';
import { Badge } from '@/components/ui/badge';
import { Skeleton } from '@/components/ui/skeleton';
import {
  Table, TableBody, TableCell, TableHead, TableHeader, TableRow,
} from '@/components/ui/table';
import {
  usePayrollRun, useCalculatePayrollRun, useApprovePayrollRun,
  useMarkPayrollRunPaid, useDeletePayrollRun, usePayrollSettings, useEmployees,
} from '@/hooks/useApi';
import { toast } from 'sonner';
import { useAccess } from '@/hooks/useAccess';
import { useI18n } from '@/i18n';
import { payrollRunsApi } from '@/api/payroll-runs';
import { EmployerContributions } from '@/components/payroll/EmployerContributions';
import { LineDetailsDialog } from '@/components/payroll/LineDetailsDialog';
import { PayrollNotices } from '@/components/payroll/PayrollNotices';
import { SetOffCard } from '@/components/payroll/SetOffCard';
import type { PayrollRunLine } from '@/types/payroll-run';
import { ArrowLeft, Calculator, CheckCircle, Banknote, Info, Trash2, FileOutput, Download, FileDown } from 'lucide-react';

const MONTH_NAMES_DE = ['Jan', 'Feb', 'Mar', 'Apr', 'Mai', 'Jun', 'Jul', 'Aug', 'Sep', 'Okt', 'Nov', 'Dez'];

function fmt(n: number) {
  return n.toLocaleString('de-CH', { minimumFractionDigits: 2, maximumFractionDigits: 2 });
}

function statusColor(status: string) {
  switch (status) {
    case 'draft': return 'secondary';
    case 'calculated': return 'outline';
    case 'approved': return 'default';
    case 'paid': return 'default';
    default: return 'secondary';
  }
}

export function PayrollRunDetailPage() {
  const { t } = useI18n();
  const { role } = useAccess();
  const isAdmin = role === 'admin';
  const canReadPayslips = isAdmin || role === 'auditor';
  const { id } = useParams<{ id: string }>();
  const navigate = useNavigate();
  const { data, isLoading } = usePayrollRun(id!);
  const { data: rates } = usePayrollSettings();
  const { data: employees } = useEmployees();
  const [explained, setExplained] = useState<PayrollRunLine | null>(null);
  const calculate = useCalculatePayrollRun();
  const approve = useApprovePayrollRun();
  const markPaid = useMarkPayrollRunPaid();
  const deleteRun = useDeletePayrollRun();

  if (isLoading || !data) {
    return (
      <div className="space-y-4">
        <Skeleton className="h-8 w-64" />
        <Skeleton className="h-48 w-full" />
        <Skeleton className="h-64 w-full" />
      </div>
    );
  }

  const { run, lines } = data;
  const open = run.status === 'draft' || run.status === 'calculated';
  const period = `${MONTH_NAMES_DE[run.period_month - 1]} ${run.period_year}`;

  function handleCalculate() {
    if (!hasRates()) return;
    calculate.mutate(id!, {
      onSuccess: () => toast.success(t('payroll.calculated')),
      onError: () => toast.error(t('payroll.calculate_failed')),
    });
  }

  function handleApprove() {
    approve.mutate(id!, {
      onSuccess: () => toast.success(t('payroll.approved')),
      onError: (error: unknown) => {
        // The server's words for a run that has to be calculated again.
        const data = (error as { response?: { data?: unknown } }).response?.data;
        const said = JSON.stringify(data ?? '');
        if (said.includes('no longer matches the figures')) toast.error(t('payroll.approve_stale'));
        else if (said.includes('later month of this year')) toast.error(t('payroll.approve_later_approved'));
        else toast.error(t('payroll.approve_failed'));
      },
    });
  }

  function handleMarkPaid() {
    markPaid.mutate(id!, {
      onSuccess: () => toast.success(t('payroll.marked_paid')),
      onError: () => toast.error(t('payroll.mark_paid_failed')),
    });
  }

  function handleDelete() {
    deleteRun.mutate(id!, {
      onSuccess: () => {
        toast.success(t('payroll.deleted'));
        navigate('/payroll');
      },
      onError: () => toast.error(t('payroll.delete_failed')),
    });
  }

  function downloadBlob(data: Blob, filename: string) {
    const url = URL.createObjectURL(data);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    a.click();
    URL.revokeObjectURL(url);
  }

  function hasRates() {
    if (!rates || rates.some((r) => r.year === run.period_year)) return true;
    toast.error(t('payroll.no_rates_for_year'));
    return false;
  }

  async function handleDownloadPayslip(employeeId: string) {
    if (!hasRates()) return;
    try {
      const res = await payrollRunsApi.downloadPayslip(id!, employeeId);
      downloadBlob(new Blob([res.data]), `payslip-${period}-${employeeId}.pdf`);
    } catch {
      toast.error(t('payroll.download_failed'));
    }
  }

  async function handleDownloadAllPayslips() {
    if (!hasRates()) return;
    try {
      const res = await payrollRunsApi.downloadPayslips(id!);
      downloadBlob(new Blob([res.data]), `payslips-${period}.zip`);
    } catch {
      toast.error(t('payroll.download_failed'));
    }
  }

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-2">
        <Button variant="ghost" size="icon" onClick={() => navigate('/payroll')}>
          <ArrowLeft className="h-4 w-4" />
        </Button>
        <div className="flex-1">
          <h2 className="text-lg font-semibold">{t('payroll.run_detail')} — {period}</h2>
          <p className="text-sm text-muted-foreground">
            <Badge variant={statusColor(run.status)}>{t(`payroll.status_${run.status}`)}</Badge>
          </p>
        </div>
        <div className="flex flex-wrap gap-2">
          {isAdmin && open && (
            <Button
              size="sm" variant={run.status === 'draft' ? 'default' : 'outline'}
              onClick={handleCalculate} disabled={calculate.isPending}
            >
              <Calculator className="mr-1 h-4 w-4" />
              {t(run.status === 'draft' ? 'payroll.calculate' : 'payroll.calculate_again')}
            </Button>
          )}
          {isAdmin && run.status === 'calculated' && (
            <Button size="sm" onClick={handleApprove} disabled={approve.isPending}>
              <CheckCircle className="mr-1 h-4 w-4" /> {t('payroll.approve')}
            </Button>
          )}
          {(run.status === 'approved' || run.status === 'paid') && (
            <Button size="sm" variant="outline" onClick={() => navigate(`/payroll/${id}/payouts`)}>
              <FileOutput className="mr-1 h-4 w-4" /> {t('payout.title')}
            </Button>
          )}
          {isAdmin && run.status === 'approved' && (
            <Button size="sm" onClick={handleMarkPaid} disabled={markPaid.isPending}>
              <Banknote className="mr-1 h-4 w-4" /> {t('payroll.mark_paid')}
            </Button>
          )}
          {isAdmin && open && (
            <Button size="sm" variant="destructive" onClick={handleDelete} disabled={deleteRun.isPending}>
              <Trash2 className="mr-1 h-4 w-4" /> {t('common.delete')}
            </Button>
          )}
        </div>
      </div>

      <div className="grid gap-4 sm:grid-cols-3">
        <Card>
          <CardHeader className="pb-2"><CardTitle className="text-sm">{t('payroll.total_gross')}</CardTitle></CardHeader>
          <CardContent><p className="text-2xl font-bold">{fmt(run.total_gross)}</p></CardContent>
        </Card>
        <Card>
          <CardHeader className="pb-2"><CardTitle className="text-sm">{t('payroll.total_net')}</CardTitle></CardHeader>
          <CardContent><p className="text-2xl font-bold">{fmt(run.total_net)}</p></CardContent>
        </Card>
        <Card>
          <CardHeader className="pb-2"><CardTitle className="text-sm">{t('payroll.total_employer_cost')}</CardTitle></CardHeader>
          <CardContent><p className="text-2xl font-bold">{fmt(run.total_employer_cost)}</p></CardContent>
        </Card>
      </div>

      {open && <PayrollNotices lines={lines} />}
      {open && <SetOffCard runId={run.id} lines={lines} />}

      <Card>
        <CardHeader className="flex flex-row items-center justify-between">
          <CardTitle className="text-base">{t('payroll.employee_lines')}</CardTitle>
          {canReadPayslips && lines.length > 0 && run.status !== 'draft' && (
            <Button size="sm" variant="outline" onClick={handleDownloadAllPayslips}>
              <FileDown className="mr-1 h-4 w-4" /> {t('payroll.download_all_payslips')}
            </Button>
          )}
        </CardHeader>
        <CardContent>
          {lines.length === 0 ? (
            <p className="text-sm text-muted-foreground py-8 text-center">{t('payroll.no_lines')}</p>
          ) : (
            <div className="overflow-x-auto">
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead>{t('payroll.employee')}</TableHead>
                    <TableHead className="text-right">{t('payroll.gross')}</TableHead>
                    <TableHead className="text-right">{t('payroll.ahv')}</TableHead>
                    <TableHead className="text-right">{t('payroll.alv')}</TableHead>
                    <TableHead className="text-right">{t('payroll.bvg')}</TableHead>
                    <TableHead className="text-right">{t('payroll.nbu')}</TableHead>
                    <TableHead className="text-right">{t('payroll.ktg')}</TableHead>
                    <TableHead className="text-right">{t('payroll.net')}</TableHead>
                    <TableHead className="text-right">{t('payroll.payout')}</TableHead>
                    {canReadPayslips && run.status !== 'draft' && <TableHead className="w-10" />}
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {lines.map((line) => (
                    <TableRow key={line.id}>
                      <TableCell className="font-medium">
                        {line.employee_name || line.employee_id}
                        {line.details && (
                          <Button
                            variant="ghost" size="icon" className="ml-1 h-6 w-6" onClick={() => setExplained(line)}
                            title={t('payroll.how_open')} aria-label={t('payroll.how_open')}
                          >
                            <Info className="h-3.5 w-3.5" />
                          </Button>
                        )}
                      </TableCell>
                      <TableCell className="text-right">{fmt(line.gross_salary)}</TableCell>
                      <TableCell className="text-right">{fmt(line.ahv_employee)}</TableCell>
                      <TableCell className="text-right">{fmt(line.alv_employee)}</TableCell>
                      <TableCell className="text-right">{fmt(line.bvg_employee)}</TableCell>
                      <TableCell className="text-right">{fmt(line.nbu_employee)}</TableCell>
                      <TableCell className="text-right">{fmt(line.ktg_employee)}</TableCell>
                      <TableCell className="text-right font-medium">{fmt(line.net_salary)}</TableCell>
                      <TableCell className="text-right font-bold">{fmt(line.payout_amount)}</TableCell>
                      {canReadPayslips && run.status !== 'draft' && (
                        <TableCell>
                          <Button variant="ghost" size="icon" onClick={() => handleDownloadPayslip(line.employee_id)}>
                            <Download className="h-4 w-4" />
                          </Button>
                        </TableCell>
                      )}
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            </div>
          )}
        </CardContent>
      </Card>

      {lines.length > 0 && <EmployerContributions lines={lines} />}
      {explained?.details && (
        <LineDetailsDialog
          line={explained}
          details={explained.details}
          canChange={isAdmin && open && !!employees?.find((e) => e.id === explained.employee_id)?.annual_salary_13th}
          onClose={() => setExplained(null)}
        />
      )}
    </div>
  );
}
