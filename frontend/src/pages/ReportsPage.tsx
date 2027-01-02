import { Link } from 'react-router-dom';
import { useAccess } from '@/hooks/useAccess';
import { canOpen } from '@/lib/access';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import {
  Scale,
  Building2,
  TrendingUp,
  BookMarked,
  Receipt,
  Banknote,
  ClipboardList,
  FileOutput,
  FileBarChart,
} from 'lucide-react';
import { useI18n } from '@/i18n';
import { translate } from '@/i18n/translate';

const reports = [
  {
    to: '/reports/trial-balance',
    get title() { return translate('x.trial_balance'); },
    get description() { return translate('x.overview_of_all_account_balances_with_de'); },
    icon: Scale,
  },
  {
    to: '/reports/balance-sheet',
    get title() { return translate('x.balance_sheet'); },
    get description() { return translate('x.assets_liabilities_and_equity_at_a_point'); },
    icon: Building2,
  },
  {
    to: '/reports/profit-loss',
    get title() { return translate('x.profit_loss'); },
    get description() { return translate('x.revenue_and_expenses_over_a_period_to_se'); },
    icon: TrendingUp,
  },
  {
    to: '/reports/cash-flow',
    get title() { return translate('x.cash_flow'); },
    get description() { return translate('x.operating_investing_and_financing_cash_f'); },
    icon: Banknote,
  },
  {
    to: '/reports/vat-report',
    get title() { return translate('x.vat_report'); },
    get description() { return translate('x.swiss_vat_summary_grouped_by_tax_code_fo'); },
    icon: Receipt,
  },
  {
    to: '/reports/ar-aging',
    get title() { return translate('x.ar_aging'); },
    get description() { return translate('x.outstanding_receivables_grouped_by_age_b'); },
    icon: ClipboardList,
  },
  {
    to: '/reports/ap-aging',
    get title() { return translate('x.ap_aging'); },
    get description() { return translate('x.outstanding_payables_grouped_by_age_buck'); },
    icon: FileOutput,
  },
  {
    to: '/reports/account-ledger',
    get title() { return translate('x.account_ledger'); },
    get description() { return translate('x.detailed_transaction_history_for_individ'); },
    icon: BookMarked,
  },
  {
    to: '/reports/annual-report',
    get title() { return translate('x.annual_report'); },
    get description() { return translate('x.swiss_annual_report_in_legal_format_or_a'); },
    icon: FileBarChart,
  },
  {
    to: '/reports/salary-certificates',
    get title() { return translate('x.salary_certificates'); },
    get description() { return translate('x.annual_salary_certificates_estv_formular'); },
    icon: FileOutput,
  },
];

export function ReportsPage() {
  const { t } = useI18n();
  const { role } = useAccess();

  return (
    <div className="space-y-6">
      <div>
        <h2 className="text-lg font-semibold">{t('x.reports')}</h2>
        <p className="text-sm text-muted-foreground">
          {t('x.generate_financial_reports_and_statement')}
        </p>
      </div>
      <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
        {reports.filter((report) => canOpen(role, report.to)).map((report) => (
          <Link key={report.to} to={report.to} className="group">
            <Card className="transition-colors group-hover:border-primary/50">
              <CardHeader className="flex flex-row items-center gap-3 pb-2">
                <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-muted group-hover:bg-primary/10">
                  <report.icon className="h-5 w-5 text-muted-foreground group-hover:text-primary" />
                </div>
                <CardTitle className="text-base">{report.title}</CardTitle>
              </CardHeader>
              <CardContent>
                <p className="text-sm text-muted-foreground">{report.description}</p>
              </CardContent>
            </Card>
          </Link>
        ))}
      </div>
    </div>
  );
}
