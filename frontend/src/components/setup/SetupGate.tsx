import type { ReactNode } from 'react';
import { Loader2 } from 'lucide-react';
import { useAuth } from '@/hooks/useAuth';
import { useSettings } from '@/hooks/useSettingsApi';
import { SetupPage } from '@/pages/SetupPage';

/** Asks an administrator what the setup left open before showing the books. */
export function SetupGate({ children }: { children: ReactNode }) {
  const { user } = useAuth();
  const { data: settings, isLoading } = useSettings();
  if (user?.role !== 'admin') return children;
  if (isLoading) {
    return (
      <div className="flex h-screen items-center justify-center">
        <Loader2 className="h-8 w-8 animate-spin text-primary" />
      </div>
    );
  }
  return settings && settings.automatic_reminders === null ? <SetupPage settings={settings} /> : children;
}
