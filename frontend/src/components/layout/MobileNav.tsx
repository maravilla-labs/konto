import { useState } from 'react';
import { NavLink } from 'react-router-dom';
import {
  LayoutDashboard,
  BookOpen,
  Users,
  FileText,
  MoreHorizontal,
  FolderKanban,
  CalendarCheck,
  Clock,
  Wallet,
  Upload,
  BarChart3,
  Settings,
  X,
} from 'lucide-react';
import { useAccess } from '@/hooks/useAccess';
import { useI18n } from '@/i18n';
import { canOpen } from '@/lib/access';
import { translate } from '@/i18n/translate';

const primaryItems = [
  { to: '/dashboard', get label() { return translate('x.dashboard'); }, icon: LayoutDashboard },
  { to: '/accounts', get label() { return translate('x.accounts'); }, icon: BookOpen },
  { to: '/contacts', get label() { return translate('x.contacts'); }, icon: Users },
  { to: '/journal', get label() { return translate('x.journal'); }, icon: FileText },
];

const moreItems = [
  { to: '/projects', get label() { return translate('x.projects'); }, icon: FolderKanban },
  { to: '/time-entries', get label() { return translate('x.time_entries'); }, icon: Clock },
  { to: '/timesheets', get label() { return translate('x.timesheets'); }, icon: CalendarCheck },
  { to: '/expenses', get label() { return translate('x.expenses'); }, icon: Wallet },
  { to: '/import', get label() { return translate('x.import'); }, icon: Upload },
  { to: '/reports', get label() { return translate('x.reports'); }, icon: BarChart3 },
  { to: '/settings/fiscal-years', get label() { return translate('x.fiscal_years'); }, icon: Settings },
  { to: '/settings/exchange-rates', get label() { return translate('x.exchange_rates'); }, icon: Settings },
];

export function MobileNav() {
  const [moreOpen, setMoreOpen] = useState(false);
  const { t } = useI18n();
  const { role } = useAccess();
  // Up to four entries in the bar, the others behind "More".
  const allowed = [...primaryItems, ...moreItems].filter((item) => canOpen(role, item.to));
  const barItems = allowed.slice(0, primaryItems.length);
  const menuItems = allowed.slice(primaryItems.length);

  return (
    <>
      {moreOpen && (
        <div className="fixed inset-0 z-40 bg-background/80 md:hidden" onClick={() => setMoreOpen(false)}>
          <div
            className="absolute bottom-16 left-0 right-0 border-t bg-card p-4"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="mb-3 flex items-center justify-between">
              <span className="text-sm font-medium">{t('ui.more', 'More')}</span>
              <button onClick={() => setMoreOpen(false)}>
                <X className="h-4 w-4" />
              </button>
            </div>
            <div className="grid grid-cols-3 gap-2">
              {menuItems.map((item) => (
                <NavLink
                  key={item.to}
                  to={item.to}
                  onClick={() => setMoreOpen(false)}
                  className={({ isActive }) =>
                    `flex flex-col items-center gap-1 rounded-md p-2 text-xs ${
                      isActive ? 'bg-primary/10 text-primary font-medium' : 'text-muted-foreground'
                    }`
                  }
                >
                  <item.icon className="h-5 w-5" />
                  <span>{t(`nav.${item.to.replace(/^\//, '').replace(/\//g, '-')}`, item.label)}</span>
                </NavLink>
              ))}
            </div>
          </div>
        </div>
      )}
      <nav className="fixed bottom-0 left-0 right-0 z-50 border-t bg-card md:hidden">
        <div className="flex items-center justify-around py-2">
          {barItems.map((item) => (
            <NavLink
              key={item.to}
              to={item.to}
              className={({ isActive }) =>
                `flex flex-col items-center gap-0.5 px-2 py-1 text-xs ${
                  isActive ? 'text-primary font-medium' : 'text-muted-foreground'
                }`
              }
            >
              <item.icon className="h-5 w-5" />
              <span>{t(`nav.${item.to.replace(/^\//, '').replace(/\//g, '-')}`, item.label)}</span>
            </NavLink>
          ))}
          <button
            onClick={() => setMoreOpen(!moreOpen)}
            className={`flex flex-col items-center gap-0.5 px-2 py-1 text-xs ${
              moreOpen ? 'text-primary font-medium' : 'text-muted-foreground'
            }`}
          >
            <MoreHorizontal className="h-5 w-5" />
            <span>{t('ui.more', 'More')}</span>
          </button>
        </div>
      </nav>
    </>
  );
}
