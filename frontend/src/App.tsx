import { BrowserRouter, Routes, Route, Navigate } from 'react-router-dom';
import { MutationCache, QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { isAxiosError } from 'axios';
import { toast } from 'sonner';
import { Toaster } from '@/components/ui/sonner';
import { TooltipProvider } from '@/components/ui/tooltip';
import { AuthGuard } from '@/components/auth/AuthGuard';
import { RouteGuard } from '@/components/auth/RouteGuard';
import { ConfirmDialogHost } from '@/components/layout/ConfirmDialogHost';
import { AppLayout } from '@/components/layout/AppLayout';
import { LoginPage } from '@/pages/LoginPage';
import { DashboardPage } from '@/pages/DashboardPage';
import { AccountsPage } from '@/pages/AccountsPage';
import { ContactsPage } from '@/pages/ContactsPage';
import { JournalPage } from '@/pages/JournalPage';
import { JournalCreatePage } from '@/pages/JournalCreatePage';
import { JournalDetailPage } from '@/pages/JournalDetailPage';
import { ProjectsPage } from '@/pages/ProjectsPage';
import { TimeEntriesPage } from '@/pages/TimeEntriesPage';
import { ImportPage } from '@/pages/ImportPage';
import { ReportsPage } from '@/pages/ReportsPage';
import { TrialBalancePage } from '@/pages/TrialBalancePage';
import { BalanceSheetPage } from '@/pages/BalanceSheetPage';
import { ProfitLossPage } from '@/pages/ProfitLossPage';
import { AccountLedgerPage } from '@/pages/AccountLedgerPage';
import { VatReportPage } from '@/pages/VatReportPage';
import { FiscalYearsPage } from '@/pages/FiscalYearsPage';
import { ExchangeRatesPage } from '@/pages/ExchangeRatesPage';
import { CurrencyExchangesPage } from '@/pages/CurrencyExchangesPage';
import { InvoicesPage } from '@/pages/InvoicesPage';
import { InvoiceCreatePage } from '@/pages/InvoiceCreatePage';
import { InvoiceDetailPage } from '@/pages/InvoiceDetailPage';
import { InvoiceEditPage } from '@/pages/InvoiceEditPage';
import { CompanySettingsPage } from '@/pages/settings/CompanySettingsPage';
import { BankAccountsPage } from '@/pages/settings/BankAccountsPage';
import { TemplatesPage } from '@/pages/settings/TemplatesPage';
import { TemplateEditorPage } from '@/pages/settings/TemplateEditorPage';
import { LetterheadPage } from '@/pages/settings/LetterheadPage';
import { UsersPage } from '@/pages/settings/UsersPage';
import { EmailSettingsPage } from '@/pages/settings/EmailSettingsPage';
import { AuditLogPage } from '@/pages/settings/AuditLogPage';
import { DefaultAccountsPage } from '@/pages/settings/DefaultAccountsPage';
import { EmailTemplatesPage } from '@/pages/settings/EmailTemplatesPage';
import { DocumentsPage } from '@/pages/DocumentsPage';
import { DocumentCreatePage } from '@/pages/DocumentCreatePage';
import { DocumentDetailPage } from '@/pages/DocumentDetailPage';
import { DocumentEditPage } from '@/pages/DocumentEditPage';
import { ExpensesPage } from '@/pages/ExpensesPage';
import { ExpenseCreatePage } from '@/pages/ExpenseCreatePage';
import { ExpensePaymentsPage } from '@/pages/ExpensePaymentsPage';
import { ExpenseFromBooksPage } from '@/pages/ExpenseFromBooksPage';
import { ExpenseDetailPage } from '@/pages/ExpenseDetailPage';
import { ExpenseEditPage } from '@/pages/ExpenseEditPage';
import { ExpenseCategoriesPage } from '@/pages/settings/ExpenseCategoriesPage';
import { DunningSettingsPage } from '@/pages/settings/DunningSettingsPage';
import { VatRatesPage } from '@/pages/settings/VatRatesPage';
import { CurrenciesPage } from '@/pages/settings/CurrenciesPage';
import { ActivityTypesPage } from '@/pages/settings/ActivityTypesPage';
import { RateFunctionsPage } from '@/pages/settings/RateFunctionsPage';
import { RecurringInvoicesPage } from '@/pages/RecurringInvoicesPage';
import { CreditNotesPage } from '@/pages/CreditNotesPage';
import { CreditNoteCreatePage } from '@/pages/CreditNoteCreatePage';
import { CreditNoteDetailPage } from '@/pages/CreditNoteDetailPage';
import { CreditNoteEditPage } from '@/pages/CreditNoteEditPage';
import { CashFlowPage } from '@/pages/CashFlowPage';
import { ArAgingPage } from '@/pages/ArAgingPage';
import { ApAgingPage } from '@/pages/ApAgingPage';
import { ContactDetailPage } from '@/pages/ContactDetailPage';
import { ProjectDetailPage } from '@/pages/ProjectDetailPage';
import { BankingPage } from '@/pages/BankingPage';
import { ReconciliationPage } from '@/pages/ReconciliationPage';
import { AnnualReportPage } from '@/pages/AnnualReportPage';
import { ShareholdersPage } from '@/pages/settings/ShareholdersPage';
import { SettingsHubPage } from '@/pages/settings/SettingsHubPage';
import { SecuritySettingsPage } from '@/pages/settings/SecuritySettingsPage';
import { SalesHubPage, FinanceHubPage, CrmHubPage } from '@/pages/CategoryHubPage';
import { ProfilePage } from '@/pages/ProfilePage';
import { TimesheetsPage } from '@/pages/TimesheetsPage';
import { TimesheetDetailPage } from '@/pages/TimesheetDetailPage';
import { FixedAssetsPage } from '@/pages/settings/FixedAssetsPage';
import { EmployeesPage } from '@/pages/settings/EmployeesPage';
import { PayrollSettingsPage } from '@/pages/settings/PayrollSettingsPage';
import { ProjectSubStatusesPage } from '@/pages/settings/ProjectSubStatusesPage';
import { PayrollRunsPage } from '@/pages/PayrollRunsPage';
import { PayrollRunDetailPage } from '@/pages/PayrollRunDetailPage';
import { PayoutSchedulePage } from '@/pages/PayoutSchedulePage';
import { SalaryCertificatesPage } from '@/pages/SalaryCertificatesPage';
import { useEffect } from 'react';
import { useAuthStore } from '@/stores/authStore';
import { useFeatureFlagStore } from '@/stores/featureFlagStore';
import { useFullscreenSync } from '@/components/layout/WindowControls';
import { SetupGate } from '@/components/setup/SetupGate';
import { SetupPage } from '@/pages/SetupPage';
import { PdfViewPage } from '@/pages/PdfViewPage';
import { I18nProvider } from '@/i18n';
import { translate } from '@/i18n/translate';
import { ErrorBoundary } from '@/components/ui/error-boundary';
import { AssistantChanges } from '@/components/assistants/AssistantChanges';
import { AssistantPages } from '@/components/assistants/AssistantPages';
import { WindowStays } from '@/components/assistants/WindowStays';
import { ApiPage } from '@/pages/settings/ApiPage';
import { AssistantsPage } from '@/pages/settings/AssistantsPage';
import { CloudHost } from '@/components/cloud/CloudHost';
import { UpdateNotice } from '@/components/cloud/UpdateNotice';
import { CloudSignInPage } from '@/pages/CloudSignInPage';
import { isCloudActive } from '@/lib/cloud';
import { UnlockGate } from '@/components/auth/UnlockGate';

const queryClient = new QueryClient({
  // Say why when a role does not allow an action that a page still offers.
  mutationCache: new MutationCache({
    onError: (error) => {
      if (isAxiosError(error) && error.response?.status === 403) {
        toast.error(translate('access.action_denied'), { id: 'access-denied' });
      }
    },
  }),
  defaultOptions: {
    queries: {
      retry: 1,
      staleTime: 30_000,
      refetchOnWindowFocus: false,
    },
  },
});

function ExperimentalGuard({ children }: { children: React.ReactNode }) {
  const experimental = useFeatureFlagStore((s) => s.experimental);
  if (!experimental) return <Navigate to="/dashboard" replace />;
  return <>{children}</>;
}

function AppRoutes() {
  const initialize = useAuthStore((s) => s.initialize);

  useEffect(() => {
    initialize();
    useFeatureFlagStore.getState().initialize();
  }, [initialize]);

  // Sync fullscreen class on <html> for Tauri desktop
  useFullscreenSync();

  return (
    <Routes>
      <Route path="/login" element={isCloudActive() ? <CloudSignInPage /> : <LoginPage />} />
      <Route path="/setup" element={isCloudActive() ? <Navigate to="/login" replace /> : <SetupPage />} />
      <Route element={<AuthGuard />}>
        {/* Standalone pages (no AppLayout chrome) — used by Tauri child windows */}
        <Route path="/pdf-view/:id" element={<PdfViewPage />} />
        <Route element={<ErrorBoundary><SetupGate><AppLayout /></SetupGate></ErrorBoundary>}>
          <Route element={<RouteGuard />}>
          <Route path="/dashboard" element={<DashboardPage />} />
          <Route path="/profile" element={<ProfilePage />} />
          <Route path="/sales" element={<SalesHubPage />} />
          <Route path="/finance" element={<FinanceHubPage />} />
          <Route path="/crm" element={<CrmHubPage />} />
          <Route path="/accounts" element={<AccountsPage />} />
          <Route path="/contacts" element={<ContactsPage />} />
          <Route path="/contacts/:id" element={<ContactDetailPage />} />
          <Route path="/journal" element={<JournalPage />} />
          <Route path="/journal/new" element={<JournalCreatePage />} />
          <Route path="/journal/:id" element={<JournalDetailPage />} />
          <Route path="/projects" element={<ProjectsPage />} />
          <Route path="/projects/:id" element={<ProjectDetailPage />} />
          <Route path="/projects/:id/:tab" element={<ProjectDetailPage />} />
          <Route path="/time-entries" element={<TimeEntriesPage />} />
          <Route path="/timesheets" element={<TimesheetsPage />} />
          <Route path="/timesheets/:id" element={<TimesheetDetailPage />} />
          <Route path="/payroll" element={<PayrollRunsPage />} />
          <Route path="/payroll/:id" element={<PayrollRunDetailPage />} />
          <Route path="/payroll/:id/payouts" element={<PayoutSchedulePage />} />
          <Route path="/invoices" element={<InvoicesPage />} />
          <Route path="/invoices/new" element={<InvoiceCreatePage />} />
          <Route path="/invoices/:id" element={<InvoiceDetailPage />} />
          <Route path="/invoices/recurring" element={<RecurringInvoicesPage />} />
          <Route path="/invoices/:id/edit" element={<InvoiceEditPage />} />
          <Route path="/credit-notes" element={<CreditNotesPage />} />
          <Route path="/credit-notes/new" element={<CreditNoteCreatePage />} />
          <Route path="/credit-notes/:id" element={<CreditNoteDetailPage />} />
          <Route path="/credit-notes/:id/edit" element={<CreditNoteEditPage />} />
          <Route path="/expenses" element={<ExpensesPage />} />
          <Route path="/expenses/new" element={<ExpenseCreatePage />} />
          <Route path="/expenses/payments" element={<ExpensePaymentsPage />} />
          <Route path="/expenses/from-books" element={<ExpenseFromBooksPage />} />
          <Route path="/expenses/:id" element={<ExpenseDetailPage />} />
          <Route path="/expenses/:id/edit" element={<ExpenseEditPage />} />
          <Route path="/documents" element={<ExperimentalGuard><DocumentsPage /></ExperimentalGuard>} />
          <Route path="/documents/new" element={<ExperimentalGuard><DocumentCreatePage /></ExperimentalGuard>} />
          <Route path="/documents/:id" element={<ExperimentalGuard><DocumentDetailPage /></ExperimentalGuard>} />
          <Route path="/documents/:id/edit" element={<ExperimentalGuard><DocumentEditPage /></ExperimentalGuard>} />
          <Route path="/banking" element={<BankingPage />} />
          <Route path="/banking/reconcile" element={<ReconciliationPage />} />
          <Route path="/import" element={<ImportPage />} />
          <Route path="/reports" element={<ReportsPage />} />
          <Route path="/reports/trial-balance" element={<TrialBalancePage />} />
          <Route path="/reports/balance-sheet" element={<BalanceSheetPage />} />
          <Route path="/reports/profit-loss" element={<ProfitLossPage />} />
          <Route path="/reports/account-ledger" element={<AccountLedgerPage />} />
          <Route path="/reports/vat-report" element={<VatReportPage />} />
          <Route path="/reports/cash-flow" element={<CashFlowPage />} />
          <Route path="/reports/ar-aging" element={<ArAgingPage />} />
          <Route path="/reports/ap-aging" element={<ApAgingPage />} />
          <Route path="/reports/annual-report" element={<AnnualReportPage />} />
          <Route path="/reports/salary-certificates" element={<SalaryCertificatesPage />} />
          <Route path="/settings" element={<SettingsHubPage />} />
          <Route path="/settings/company" element={<CompanySettingsPage />} />
          <Route path="/settings/bank-accounts" element={<BankAccountsPage />} />
          <Route path="/settings/templates" element={<TemplatesPage />} />
          <Route path="/settings/templates/new" element={<TemplateEditorPage />} />
          <Route path="/settings/templates/:id" element={<TemplateEditorPage />} />
          <Route path="/settings/letterhead" element={<LetterheadPage />} />
          <Route path="/settings/fiscal-years" element={<FiscalYearsPage />} />
          <Route path="/settings/exchange-rates" element={<ExchangeRatesPage />} />
          <Route path="/settings/currency-exchanges" element={<CurrencyExchangesPage />} />
          <Route path="/settings/users" element={<UsersPage />} />
          <Route path="/settings/email" element={<EmailSettingsPage />} />
          <Route path="/settings/email-templates" element={<EmailTemplatesPage />} />
          <Route path="/settings/expense-categories" element={<ExpenseCategoriesPage />} />
          <Route path="/settings/dunning" element={<DunningSettingsPage />} />
          <Route path="/settings/vat-rates" element={<VatRatesPage />} />
          <Route path="/settings/currencies" element={<CurrenciesPage />} />
          <Route path="/settings/activity-types" element={<ActivityTypesPage />} />
          <Route path="/settings/rate-functions" element={<RateFunctionsPage />} />
          <Route path="/settings/default-accounts" element={<DefaultAccountsPage />} />
          <Route path="/settings/shareholders" element={<ShareholdersPage />} />
          <Route path="/settings/fixed-assets" element={<FixedAssetsPage />} />
          <Route path="/settings/audit-log" element={<AuditLogPage />} />
          <Route path="/settings/employees" element={<EmployeesPage />} />
          <Route path="/settings/payroll-settings" element={<PayrollSettingsPage />} />
          <Route path="/settings/project-sub-statuses" element={<ProjectSubStatusesPage />} />
          <Route path="/settings/security" element={<SecuritySettingsPage />} />
          <Route path="/settings/api" element={<ApiPage />} />
          <Route path="/settings/assistants" element={<AssistantsPage />} />
          </Route>
        </Route>
      </Route>
      <Route path="*" element={<Navigate to="/dashboard" replace />} />
    </Routes>
  );
}

export default function App() {
  return (
    <I18nProvider>
      <QueryClientProvider client={queryClient}>
        <TooltipProvider>
          <BrowserRouter>
            <UnlockGate>
              <AppRoutes />
              <CloudHost />
              <AssistantPages />
              <AssistantChanges />
            </UnlockGate>
            <Toaster position="bottom-right" richColors />
            <UpdateNotice />
            <WindowStays />
            <ConfirmDialogHost />
          </BrowserRouter>
        </TooltipProvider>
      </QueryClientProvider>
    </I18nProvider>
  );
}
