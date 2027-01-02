import { NavLink } from 'react-router-dom';
import {
  Building2,
  BookOpen,
  FileText,
  CreditCard,
  Shield,
  UserCog,
  ChevronRight,
  type LucideIcon,
} from 'lucide-react';
import { useAccess } from '@/hooks/useAccess';
import { useI18n } from '@/i18n';
import { canOpen } from '@/lib/access';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { translate } from '@/i18n/translate';

interface SettingsLink {
  label: string;
  path: string;
}

interface SettingsSection {
  title: string;
  icon: LucideIcon;
  links: SettingsLink[];
}

const sections: SettingsSection[] = [
  {
    get title() { return translate('x.general'); },
    icon: Building2,
    links: [
      { get label() { return translate('x.company_settings'); }, path: '/settings/company' },
      { get label() { return translate('x.fiscal_years'); }, path: '/settings/fiscal-years' },
      { get label() { return translate('x.currencies'); }, path: '/settings/currencies' },
      { get label() { return translate('x.exchange_rates'); }, path: '/settings/exchange-rates' },
      { get label() { return translate('x.currency_exchanges'); }, path: '/settings/currency-exchanges' },
      { get label() { return translate('x.employees'); }, path: '/settings/employees' },
    ],
  },
  {
    get title() { return translate('x.accounting'); },
    icon: BookOpen,
    links: [
      { get label() { return translate('x.default_accounts'); }, path: '/settings/default-accounts' },
      { get label() { return translate('x.vat_rates'); }, path: '/settings/vat-rates' },
      { get label() { return translate('x.expense_categories'); }, path: '/settings/expense-categories' },
      { get label() { return translate('x.activity_types'); }, path: '/settings/activity-types' },
      { get label() { return translate('x.rate_functions'); }, path: '/settings/rate-functions' },
      { get label() { return translate('x.fixed_assets'); }, path: '/settings/fixed-assets' },
    ],
  },
  {
    get title() { return translate('x.documents_email'); },
    icon: FileText,
    links: [
      { get label() { return translate('x.templates'); }, path: '/settings/templates' },
      { get label() { return translate('x.letterhead'); }, path: '/settings/letterhead' },
      { get label() { return translate('x.email_settings'); }, path: '/settings/email' },
      { get label() { return translate('x.email_templates'); }, path: '/settings/email-templates' },
    ],
  },
  {
    get title() { return translate('x.billing'); },
    icon: CreditCard,
    links: [
      { get label() { return translate('x.bank_accounts'); }, path: '/settings/bank-accounts' },
      { get label() { return translate('x.dunning'); }, path: '/settings/dunning' },
      { get label() { return translate('x.payroll_settings'); }, path: '/settings/payroll-settings' },
      { get label() { return translate('x.project_sub_statuses'); }, path: '/settings/project-sub-statuses' },
    ],
  },
  {
    get title() { return translate('x.legal_compliance'); },
    icon: Shield,
    links: [
      { get label() { return translate('x.shareholders'); }, path: '/settings/shareholders' },
      { get label() { return translate('x.audit_log'); }, path: '/settings/audit-log' },
    ],
  },
  {
    get title() { return translate('x.administration'); },
    icon: UserCog,
    links: [
      { get label() { return translate('x.users'); }, path: '/settings/users' },
      { get label() { return translate('x.security'); }, path: '/settings/security' },
      { label: 'API', path: '/settings/api' },
      { get label() { return translate('x.assistants'); }, path: '/settings/assistants' },
      { get label() { return translate('x.data_import'); }, path: '/import' },
    ],
  },
];

export function SettingsHubPage() {
  const { t } = useI18n();
  const { role } = useAccess();
  const visibleSections = sections
    .map((section) => ({ ...section, links: section.links.filter((l) => canOpen(role, l.path)) }))
    .filter((section) => section.links.length > 0);

  return (
    <div className="space-y-6">
      <div>
        <h2 className="text-lg font-semibold">{t('x.settings')}</h2>
        <p className="text-sm text-muted-foreground">
          {t('x.manage_your_application_configuration_an')}
        </p>
      </div>
      <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
        {visibleSections.map((section) => (
          <Card key={section.title}>
            <CardHeader className="flex flex-row items-center gap-3 pb-3">
              <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-muted">
                <section.icon className="h-5 w-5 text-muted-foreground" />
              </div>
              <CardTitle className="text-base">{section.title}</CardTitle>
            </CardHeader>
            <CardContent className="pt-0">
              <ul className="space-y-1">
                {section.links.map((link) => (
                  <li key={link.path}>
                    <NavLink
                      to={link.path}
                      className="flex items-center justify-between rounded-md px-2 py-1.5 text-sm text-muted-foreground hover:bg-accent hover:text-accent-foreground transition-colors"
                    >
                      <span>{t(`nav.${link.path.slice(1).replace('/', '-')}`, link.label)}</span>
                      <ChevronRight className="h-4 w-4 opacity-50" />
                    </NavLink>
                  </li>
                ))}
              </ul>
            </CardContent>
          </Card>
        ))}
      </div>
    </div>
  );
}
