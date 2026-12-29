import { useEffect, useState } from 'react';
import { Link, useLocation } from 'react-router-dom';
import { Button } from '@/components/ui/button';
import { useI18n } from '@/i18n';
import { useAuth } from '@/hooks/useAuth';
import { getBackupStatus } from '@/lib/backup';

const SNOOZE_KEY = 'konto_backup_snooze';
const SNOOZE_MS = 7 * 24 * 60 * 60 * 1000;

/** Asks administrators of the desktop app for a backup when the last is old. */
export function BackupReminder() {
  const { t } = useI18n();
  const { user } = useAuth();
  const { pathname } = useLocation();
  const [due, setDue] = useState(false);
  const isAdmin = user?.role === 'admin';

  useEffect(() => {
    if (!isAdmin) return;
    let active = true;
    void getBackupStatus().then((status) => {
      const snoozed = Date.now() < Number(localStorage.getItem(SNOOZE_KEY) ?? 0);
      if (active) setDue(!!status?.overdue && !snoozed);
    });
    return () => {
      active = false;
    };
  }, [isAdmin, pathname]);

  if (!due || !isAdmin || pathname === '/settings/security') return null;

  function later() {
    localStorage.setItem(SNOOZE_KEY, String(Date.now() + SNOOZE_MS));
    setDue(false);
  }

  return (
    <div role="status" className="flex flex-wrap items-center gap-3 border-b bg-muted px-4 py-2 text-sm">
      <span className="flex-1">{t('backup.reminder')}</span>
      <Button asChild size="sm">
        <Link to="/settings/security">{t('backup.reminder_action')}</Link>
      </Button>
      <Button size="sm" variant="ghost" onClick={later}>
        {t('backup.reminder_later')}
      </Button>
    </div>
  );
}
