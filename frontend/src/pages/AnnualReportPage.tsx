import { ReportNotices } from '@/components/reports/ReportNotices';
import { failureText } from '@/api/client';
import { useState } from 'react';
import { Card, CardContent } from '@/components/ui/card';
import { Button } from '@/components/ui/button';
import { Badge } from '@/components/ui/badge';
import { Skeleton } from '@/components/ui/skeleton';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { useQuery } from '@tanstack/react-query';
import { fiscalYearsApi } from '@/api/fiscal-years';
import {
  useAnnualReport,
  useSwissBalanceSheet,
  useSwissIncomeStatement,
  useGenerateAnnualReport,
  useFinalizeAnnualReport,
} from '@/hooks/useAnnualReportApi';
import { annualReportApi } from '@/api/annual-report';
import { SwissBalanceSheetPreview } from '@/components/reports/SwissBalanceSheetPreview';
import { SwissIncomeStatementPreview } from '@/components/reports/SwissIncomeStatementPreview';
import { AnnualReportNotesEditor } from '@/components/reports/AnnualReportNotesEditor';
import { toast } from 'sonner';
import { FileText, Download, CheckCircle, Loader2 } from 'lucide-react';
import type { FiscalYear } from '@/types/fiscal-year';
import { useI18n } from '@/i18n';

export function AnnualReportPage() {
  const { t } = useI18n();
  const { data: fiscalYears, isLoading: fyLoading } = useQuery({
    queryKey: ['fiscal-years'],
    queryFn: () => fiscalYearsApi.list({ per_page: 100 }).then((r) => r.data.data),
  });

  const [selectedFyId, setSelectedFyId] = useState<string>('');
  const selectedFy = fiscalYears?.find((fy: FiscalYear) => fy.id === selectedFyId);

  const { data: report } = useAnnualReport(selectedFyId || undefined);
  const { data: balanceSheet } = useSwissBalanceSheet(
    selectedFy ? selectedFy.end_date : undefined,
  );
  const { data: incomeStatement } = useSwissIncomeStatement(
    selectedFy ? selectedFy.start_date : undefined,
    selectedFy ? selectedFy.end_date : undefined,
  );

  const generatePdf = useGenerateAnnualReport();
  const finalize = useFinalizeAnnualReport();

  function handleGenerate() {
    if (!selectedFyId) return;
    generatePdf.mutate(selectedFyId, {
      onSuccess: () => toast.success(t('x.pdf_generated')),
      onError: (err) => toast.error(failureText(err, t('x.failed_to_generate_pdf'))),
    });
  }

  async function handleDownload() {
    if (!selectedFyId) return;
    try {
      const res = await annualReportApi.downloadPdf(selectedFyId);
      const blob = new Blob([res.data], { type: 'application/pdf' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `jahresrechnung_${selectedFy?.name ?? selectedFyId}.pdf`;
      a.click();
      URL.revokeObjectURL(url);
    } catch {
      toast.error(t('x.failed_to_download_pdf'));
    }
  }

  function handleFinalize() {
    if (!selectedFyId) return;
    finalize.mutate(selectedFyId, {
      onSuccess: () => toast.success(t('x.report_finalized')),
      onError: (err) => toast.error(failureText(err, t('x.failed_to_finalize'))),
    });
  }

  return (
    <div className="space-y-4">
      <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <div>
          <h2 className="text-lg font-semibold">{t('x.annual_report')}</h2>
          <p className="text-sm text-muted-foreground">
            {t('x.annual_financial_statements_or_art_957_9')}
          </p>
        </div>
      </div>

      {/* Fiscal Year Selector */}
      <Card>
        <CardContent className="flex flex-col gap-4 p-4 sm:flex-row sm:items-center sm:justify-between">
          <div className="flex items-center gap-3">
            <label className="text-sm font-medium">{t('x.fiscal_year')}</label>
            {fyLoading ? (
              <Skeleton className="h-9 w-48" />
            ) : (
              <Select value={selectedFyId} onValueChange={setSelectedFyId}>
                <SelectTrigger className="w-60">
                  <SelectValue placeholder={t('x.select_fiscal_year')} />
                </SelectTrigger>
                <SelectContent>
                  {(fiscalYears ?? []).map((fy: FiscalYear) => (
                    <SelectItem key={fy.id} value={fy.id}>
                      {fy.name} ({fy.start_date} - {fy.end_date})
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            )}
          </div>

          {report && (
            <div className="flex items-center gap-2">
              <Badge variant={report.status === 'finalized' ? 'default' : 'secondary'}>
                {report.status === 'finalized' ? t('x.finalized') : t('x.draft')}
              </Badge>
              {report.generated_at && (
                <span className="text-xs text-muted-foreground">
                  {t('x.generated')} {new Date(report.generated_at).toLocaleDateString()}
                </span>
              )}
            </div>
          )}
        </CardContent>
      </Card>

      <ReportNotices />

      {selectedFyId && (
        <>
          {/* Action Buttons */}
          <div className="flex flex-wrap gap-2">
            <Button onClick={handleDownload} variant="outline" size="sm">
              <Download className="mr-1 h-4 w-4" /> {t('x.download_pdf')}
            </Button>
            <Button
              onClick={handleGenerate}
              size="sm"
              disabled={generatePdf.isPending}
            >
              {generatePdf.isPending ? (
                <Loader2 className="mr-1 h-4 w-4 animate-spin" />
              ) : (
                <FileText className="mr-1 h-4 w-4" />
              )}
              {t('x.generate_pdf')}
            </Button>
            {report?.status !== 'finalized' && (
              <Button
                onClick={handleFinalize}
                variant="default"
                size="sm"
                disabled={finalize.isPending}
              >
                <CheckCircle className="mr-1 h-4 w-4" /> {t('x.finalize')}
              </Button>
            )}
          </div>

          {/* Tabbed Content */}
          <Tabs defaultValue="balance-sheet">
            <TabsList>
              <TabsTrigger value="balance-sheet">{t('x.balance_sheet_2')}</TabsTrigger>
              <TabsTrigger value="income-statement">{t('x.income_statement')}</TabsTrigger>
              <TabsTrigger value="notes">{t('x.notes')}</TabsTrigger>
            </TabsList>

            <TabsContent value="balance-sheet" className="mt-4">
              {balanceSheet ? (
                <SwissBalanceSheetPreview data={balanceSheet} to={selectedFy?.end_date} />
              ) : (
                <Skeleton className="h-96 w-full" />
              )}
            </TabsContent>

            <TabsContent value="income-statement" className="mt-4">
              {incomeStatement ? (
                <SwissIncomeStatementPreview data={incomeStatement} period={{ from: selectedFy?.start_date, to: selectedFy?.end_date }} />
              ) : (
                <Skeleton className="h-96 w-full" />
              )}
            </TabsContent>

            <TabsContent value="notes" className="mt-4">
              <AnnualReportNotesEditor fiscalYearId={selectedFyId} />
            </TabsContent>
          </Tabs>
        </>
      )}
    </div>
  );
}
