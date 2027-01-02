import type { ReactNode } from 'react';
import { Loader2 } from 'lucide-react';
import { useAuth } from '@/hooks/useAuth';
import { useSettings } from '@/hooks/useSettingsApi';
import { SetupPage } from '@/pages/SetupPage';

/** Loads what kind of books these are, and asks an administrator what the setup left open. */
export function SetupGate({ children }: { children: ReactNode }) {
  const { user } = useAuth();
  const { data: settings, isLoading } = useSettings();
  // Employees may not read the settings and need nothing from them.
  if (user?.role === 'employee') return children;
  if (isLoading) {
    return (
      <div className="flex h-screen items-center justify-center">
        <Loader2 className="h-8 w-8 animate-spin text-primary" />
      </div>
    );
  }
  return user?.role === 'admin' && settings && settings.automatic_reminders === null ? <SetupPage settings={settings} /> : children;
}
