import {
  LayoutDashboard,
  ReceiptText,
  RefreshCw,
  Receipt,
  FileStack,
  BookOpen,
  FileText,
  Wallet,
  Landmark,
  ArrowLeftRight,
  Users,
  FolderKanban,
  Clock,
  Scale,
  Building2,
  TrendingUp,
  Banknote,
  ClipboardList,
  FileOutput,
  BookMarked,
  FileBarChart,
  Settings,
  Upload,
  Plus,
  CalendarCheck,
  Briefcase,
  UserCheck,
  Tag,
  type LucideIcon,
} from 'lucide-react';
import type { Role } from '@/types/auth';
import { translate } from '@/i18n/translate';

// What the API allows is decided in backend/crates/konto-server/src/access.rs.
/** Everybody but employees; auditors may only read. */
export const STAFF: Role[] = ['admin', 'accountant', 'auditor'];
/** Who may write accounting data. */
export const BOOKKEEPERS: Role[] = ['admin', 'accountant'];

export type NavCategory = 'Overview' | 'Sales' | 'Finance' | 'CRM' | 'Reports' | 'Settings' | 'Data';

export interface NavItem {
  id: string;
  label: string;
  category: NavCategory;
  path: string;
  icon: LucideIcon;
  keywords: string[];
  roles: Role[];           // empty = all roles
  showInSidebar: boolean;  // false for settings sub-pages
  parent?: string;         // for sub-items
  experimental?: boolean;  // hidden unless experimental mode is on
}

export interface QuickAction {
  id: string;
  label: string;
  path: string;
  icon: LucideIcon;
  keywords: string[];
  roles: Role[];
  experimental?: boolean;
}

export const navItems: NavItem[] = [
  // Overview
  { id: 'dashboard', get label() { return translate('x.dashboard'); }, category: 'Overview', path: '/dashboard', icon: LayoutDashboard, keywords: ['home', 'übersicht', 'start'], roles: STAFF, showInSidebar: true },

  // Sales
  { id: 'invoices', get label() { return translate('x.invoices'); }, category: 'Sales', path: '/invoices', icon: ReceiptText, keywords: ['rechnung', 'rechnungen', 'bills', 'faktura'], roles: STAFF, showInSidebar: true },
  { id: 'recurring-invoices', get label() { return translate('x.recurring_invoices'); }, category: 'Sales', path: '/invoices/recurring', icon: RefreshCw, keywords: ['wiederkehrend', 'abo', 'subscription', 'recurring'], roles: STAFF, showInSidebar: true, parent: 'invoices' },
  { id: 'credit-notes', get label() { return translate('x.credit_notes'); }, category: 'Sales', path: '/credit-notes', icon: Receipt, keywords: ['gutschrift', 'gutschriften', 'credit'], roles: STAFF, showInSidebar: true },
  { id: 'documents', get label() { return translate('x.quotes_documents'); }, category: 'Sales', path: '/documents', icon: FileStack, keywords: ['angebot', 'offerte', 'dokument', 'vertrag', 'quote', 'offer', 'contract', 'sow'], roles: STAFF, showInSidebar: true, experimental: true },

  // Finance
  { id: 'accounts', get label() { return translate('x.chart_of_accounts'); }, category: 'Finance', path: '/accounts', icon: BookOpen, keywords: ['kontenplan', 'konto', 'konten', 'chart'], roles: STAFF, showInSidebar: true },
  { id: 'journal', get label() { return translate('x.journal_entries'); }, category: 'Finance', path: '/journal', icon: FileText, keywords: ['buchung', 'buchungen', 'journal', 'buchhaltung', 'booking'], roles: STAFF, showInSidebar: true },
  { id: 'expenses', get label() { return translate('x.expenses'); }, category: 'Finance', path: '/expenses', icon: Wallet, keywords: ['ausgaben', 'spesen', 'kosten', 'expense'], roles: [], showInSidebar: true },
  { id: 'expense-payments', get label() { return translate('x.pay_expenses'); }, category: 'Finance', path: '/expenses/payments', icon: Wallet, keywords: ['zahlung', 'lieferant', 'pain.001', 'payment'], roles: BOOKKEEPERS, showInSidebar: false },
  { id: 'banking', get label() { return translate('x.banking'); }, category: 'Finance', path: '/banking', icon: Landmark, keywords: ['bank', 'konto', 'transaktionen', 'transactions'], roles: STAFF, showInSidebar: true },
  { id: 'reconcile', get label() { return translate('x.reconcile'); }, category: 'Finance', path: '/banking/reconcile', icon: ArrowLeftRight, keywords: ['abstimmung', 'reconciliation', 'abgleich'], roles: STAFF, showInSidebar: true, parent: 'banking' },

  // CRM
  { id: 'contacts', get label() { return translate('x.contacts'); }, category: 'CRM', path: '/contacts', icon: Users, keywords: ['kontakt', 'kontakte', 'kunde', 'kunden', 'lieferant', 'customer', 'vendor'], roles: STAFF, showInSidebar: true },
  { id: 'projects', get label() { return translate('x.projects'); }, category: 'CRM', path: '/projects', icon: FolderKanban, keywords: ['projekt', 'projekte', 'project'], roles: STAFF, showInSidebar: true },
  { id: 'time-tracking', get label() { return translate('x.time_tracking'); }, category: 'CRM', path: '/time-entries', icon: Clock, keywords: ['zeit', 'zeiterfassung', 'stunden', 'time', 'hours'], roles: [], showInSidebar: true },
  { id: 'timesheets', get label() { return translate('x.timesheets'); }, category: 'CRM', path: '/timesheets', icon: CalendarCheck, keywords: ['stundenzettel', 'timesheet', 'rapportzettel', 'abrechnung', 'approval', 'rapportierung', 'arbeitszeit'], roles: [], showInSidebar: true, parent: 'time-tracking' },
  { id: 'payroll', get label() { return translate('x.payroll'); }, category: 'CRM', path: '/payroll', icon: Banknote, keywords: ['lohn', 'gehalt', 'payroll', 'lohnlauf', 'salary', 'abrechnung'], roles: STAFF, showInSidebar: true },

  // Reports (hub page lives under Finance in sidebar)
  { id: 'reports', get label() { return translate('x.reports'); }, category: 'Finance', path: '/reports', icon: Scale, keywords: ['berichte', 'report', 'auswertung'], roles: STAFF, showInSidebar: true },
  { id: 'trial-balance', get label() { return translate('x.trial_balance'); }, category: 'Reports', path: '/reports/trial-balance', icon: Scale, keywords: ['saldenliste', 'probebilanz', 'trial'], roles: STAFF, showInSidebar: false },
  { id: 'balance-sheet', get label() { return translate('x.balance_sheet'); }, category: 'Reports', path: '/reports/balance-sheet', icon: Building2, keywords: ['bilanz', 'balance'], roles: STAFF, showInSidebar: false },
  { id: 'profit-loss', get label() { return translate('x.profit_loss'); }, category: 'Reports', path: '/reports/profit-loss', icon: TrendingUp, keywords: ['erfolgsrechnung', 'gewinn', 'verlust', 'p&l', 'pnl'], roles: STAFF, showInSidebar: false },
  { id: 'cash-flow', get label() { return translate('x.cash_flow'); }, category: 'Reports', path: '/reports/cash-flow', icon: Banknote, keywords: ['cashflow', 'geldfluss', 'liquidität'], roles: STAFF, showInSidebar: false },
  { id: 'vat-report', get label() { return translate('x.vat_report'); }, category: 'Reports', path: '/reports/vat-report', icon: Receipt, keywords: ['mwst', 'mehrwertsteuer', 'vat', 'steuer'], roles: STAFF, showInSidebar: false },
  { id: 'ar-aging', get label() { return translate('x.ar_aging'); }, category: 'Reports', path: '/reports/ar-aging', icon: ClipboardList, keywords: ['debitoren', 'fällig', 'ausstehend', 'receivable'], roles: STAFF, showInSidebar: false },
  { id: 'ap-aging', get label() { return translate('x.ap_aging'); }, category: 'Reports', path: '/reports/ap-aging', icon: FileOutput, keywords: ['kreditoren', 'verbindlichkeiten', 'payable'], roles: STAFF, showInSidebar: false },
  { id: 'account-ledger', get label() { return translate('x.account_ledger'); }, category: 'Reports', path: '/reports/account-ledger', icon: BookMarked, keywords: ['kontoblatt', 'ledger', 'hauptbuch'], roles: STAFF, showInSidebar: false },
  { id: 'annual-report', get label() { return translate('x.annual_report'); }, category: 'Reports', path: '/reports/annual-report', icon: FileBarChart, keywords: ['jahresrechnung', 'annual', 'geschäftsbericht', 'jahresabschluss'], roles: STAFF, showInSidebar: false },
  { id: 'salary-certificates', get label() { return translate('x.salary_certificates'); }, category: 'Reports', path: '/reports/salary-certificates', icon: FileOutput, keywords: ['lohnausweis', 'salary certificate', 'formular 11', 'certificat de salaire', 'certificato di salario'], roles: ['admin', 'auditor'], showInSidebar: false },

  // Settings (all hidden from sidebar -- accessible via Settings Hub)
  { id: 'settings', get label() { return translate('x.settings'); }, category: 'Settings', path: '/settings', icon: Settings, keywords: ['einstellungen', 'settings', 'konfiguration'], roles: STAFF, showInSidebar: false },
  { id: 'settings-company', get label() { return translate('x.company_settings'); }, category: 'Settings', path: '/settings/company', icon: Settings, keywords: ['firma', 'unternehmen', 'company'], roles: ['admin'], showInSidebar: false },
  { id: 'settings-bank-accounts', get label() { return translate('x.bank_accounts'); }, category: 'Settings', path: '/settings/bank-accounts', icon: Landmark, keywords: ['bankkonto', 'iban', 'bank'], roles: STAFF, showInSidebar: false },
  { id: 'settings-fiscal-years', get label() { return translate('x.fiscal_years'); }, category: 'Settings', path: '/settings/fiscal-years', icon: Scale, keywords: ['geschäftsjahr', 'fiscal', 'year'], roles: STAFF, showInSidebar: false },
  { id: 'settings-vat-rates', get label() { return translate('x.vat_rates'); }, category: 'Settings', path: '/settings/vat-rates', icon: Receipt, keywords: ['mwst', 'steuersatz', 'vat rate'], roles: STAFF, showInSidebar: false },
  { id: 'settings-currencies', get label() { return translate('x.currencies'); }, category: 'Settings', path: '/settings/currencies', icon: Banknote, keywords: ['währung', 'currency', 'chf', 'eur'], roles: STAFF, showInSidebar: false },
  { id: 'settings-exchange-rates', get label() { return translate('x.exchange_rates'); }, category: 'Settings', path: '/settings/exchange-rates', icon: ArrowLeftRight, keywords: ['wechselkurs', 'exchange', 'kurs'], roles: STAFF, showInSidebar: false },
  { id: 'settings-currency-exchanges', get label() { return translate('x.currency_exchanges'); }, category: 'Settings', path: '/settings/currency-exchanges', icon: RefreshCw, keywords: ['transfer', 'kursgewinn', 'kursverlust', 'fx'], roles: STAFF, showInSidebar: false },
  { id: 'settings-default-accounts', get label() { return translate('x.default_accounts'); }, category: 'Settings', path: '/settings/default-accounts', icon: BookOpen, keywords: ['standardkonten', 'default'], roles: STAFF, showInSidebar: false },
  { id: 'settings-templates', get label() { return translate('x.templates'); }, category: 'Settings', path: '/settings/templates', icon: FileStack, keywords: ['vorlage', 'template'], roles: STAFF, showInSidebar: false },
  { id: 'settings-letterhead', get label() { return translate('x.letterhead'); }, category: 'Settings', path: '/settings/letterhead', icon: FileText, keywords: ['briefkopf', 'letterhead'], roles: ['admin'], showInSidebar: false },
  { id: 'settings-email', get label() { return translate('x.email_settings'); }, category: 'Settings', path: '/settings/email', icon: Settings, keywords: ['email', 'smtp', 'mail'], roles: ['admin'], showInSidebar: false },
  { id: 'settings-email-templates', get label() { return translate('x.email_templates'); }, category: 'Settings', path: '/settings/email-templates', icon: FileText, keywords: ['email vorlage', 'mail template'], roles: ['admin'], showInSidebar: false },
  { id: 'settings-expense-categories', get label() { return translate('x.expense_categories'); }, category: 'Settings', path: '/settings/expense-categories', icon: Wallet, keywords: ['ausgabenkategorie', 'category'], roles: STAFF, showInSidebar: false },
  { id: 'settings-activity-types', get label() { return translate('x.activity_types'); }, category: 'Settings', path: '/settings/activity-types', icon: Clock, keywords: ['aktivitätstyp', 'activity'], roles: STAFF, showInSidebar: false },
  { id: 'settings-rate-functions', get label() { return translate('x.rate_functions'); }, category: 'Settings', path: '/settings/rate-functions', icon: Briefcase, keywords: ['funktion', 'tarif', 'rate', 'stundensatz', 'billing'], roles: STAFF, showInSidebar: false },
  { id: 'settings-fixed-assets', get label() { return translate('x.fixed_assets'); }, category: 'Settings', path: '/settings/fixed-assets', icon: Landmark, keywords: ['anlagevermoegen', 'abschreibung', 'fixed asset', 'depreciation', 'anlage'], roles: STAFF, showInSidebar: false },
  { id: 'settings-dunning', get label() { return translate('x.dunning'); }, category: 'Settings', path: '/settings/dunning', icon: Receipt, keywords: ['mahnung', 'dunning', 'mahnwesen'], roles: STAFF, showInSidebar: false },
  { id: 'settings-shareholders', get label() { return translate('x.shareholders'); }, category: 'Settings', path: '/settings/shareholders', icon: Users, keywords: ['gesellschafter', 'shareholder', 'aktionär'], roles: STAFF, showInSidebar: false },
  { id: 'settings-users', get label() { return translate('x.users'); }, category: 'Settings', path: '/settings/users', icon: Users, keywords: ['benutzer', 'user', 'mitarbeiter'], roles: ['admin'], showInSidebar: false },
  { id: 'settings-security', get label() { return translate('x.security'); }, category: 'Settings', path: '/settings/security', icon: Settings, keywords: ['sicherheit', 'security', 'passwort'], roles: ['admin'], showInSidebar: false },
  { id: 'settings-assistants', get label() { return translate('x.assistants'); }, category: 'Settings', path: '/settings/assistants', icon: Settings, keywords: ['assistent', 'claude', 'codex', 'mcp', 'ki', 'ai', 'tray'], roles: STAFF, showInSidebar: false },
  { id: 'settings-api', label: 'API', category: 'Settings', path: '/settings/api', icon: Settings, keywords: ['api', 'schnittstelle', 'schlüssel', 'key', 'token', 'swagger', 'openapi'], roles: [], showInSidebar: false },
  { id: 'settings-audit-log', get label() { return translate('x.audit_log'); }, category: 'Settings', path: '/settings/audit-log', icon: FileText, keywords: ['protokoll', 'audit', 'log'], roles: ['admin', 'auditor'], showInSidebar: false },
  { id: 'settings-employees', get label() { return translate('x.employees'); }, category: 'Settings', path: '/settings/employees', icon: UserCheck, keywords: ['mitarbeiter', 'angestellte', 'personal', 'employee', 'staff'], roles: ['admin', 'auditor'], showInSidebar: false },
  { id: 'settings-payroll-settings', get label() { return translate('x.payroll_settings'); }, category: 'Settings', path: '/settings/payroll-settings', icon: Banknote, keywords: ['lohn', 'gehalt', 'payroll', 'sozialversicherung', 'ahv', 'bvg'], roles: ['admin'], showInSidebar: false },
  { id: 'settings-project-sub-statuses', get label() { return translate('x.project_sub_statuses'); }, category: 'Settings', path: '/settings/project-sub-statuses', icon: Tag, keywords: ['unterstatus', 'sub-status', 'projekt status', 'project status'], roles: STAFF, showInSidebar: false },
  { id: 'import', get label() { return translate('x.import'); }, category: 'Data', path: '/import', icon: Upload, keywords: ['import', 'daten', 'csv', 'upload'], roles: BOOKKEEPERS, showInSidebar: false },
];

export const quickActions: QuickAction[] = [
  { id: 'new-invoice', get label() { return translate('x.new_invoice'); }, path: '/invoices/new', icon: Plus, keywords: ['neue rechnung', 'rechnung erstellen'], roles: BOOKKEEPERS },
  { id: 'new-journal', get label() { return translate('x.new_journal_entry'); }, path: '/journal/new', icon: Plus, keywords: ['neue buchung', 'buchung erstellen'], roles: BOOKKEEPERS },
  { id: 'new-expense', get label() { return translate('x.new_expense'); }, path: '/expenses/new', icon: Plus, keywords: ['neue ausgabe', 'ausgabe erstellen'], roles: ['admin', 'accountant', 'employee'] },
  { id: 'new-credit-note', get label() { return translate('x.new_credit_note'); }, path: '/credit-notes/new', icon: Plus, keywords: ['neue gutschrift'], roles: BOOKKEEPERS },
  { id: 'new-document', get label() { return translate('x.new_document'); }, path: '/documents/new', icon: Plus, keywords: ['neues dokument', 'neues angebot'], roles: BOOKKEEPERS, experimental: true },
];
