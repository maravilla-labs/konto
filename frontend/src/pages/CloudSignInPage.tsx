import { Navigate } from 'react-router-dom';
import { Button } from '@/components/ui/button';
import { startConnecting } from '@/lib/connect';
import { MacTrafficLights, WinControls, useIsMac } from '@/components/layout/WindowControls';
import { useAuth } from '@/hooks/useAuth';
import { useI18n } from '@/i18n';
import { activeKonto, switchKonto } from '@/lib/cloud';

/** Instead of the password form while the desktop app shows a hosted Konto. */
export function CloudSignInPage() {
  const { t } = useI18n();
  const { isAuthenticated } = useAuth();
  const isMac = useIsMac();
  const konto = activeKonto();
  if (isAuthenticated) return <Navigate to="/dashboard" replace />;

  return (
    <div className="login-bg flex h-screen flex-col overflow-hidden">
      <div className="relative flex h-10 shrink-0 items-center justify-between px-4 select-none">
        <div data-tauri-drag-region className="absolute inset-0 z-0" />
        <div className="relative z-10">{isMac && <MacTrafficLights />}</div>
        <div className="relative z-10">{!isMac && <WinControls />}</div>
      </div>
      <div className="flex flex-1 items-center justify-center px-4">
        <div className="login-card w-full max-w-sm rounded-2xl border border-white/15 p-8 text-center">
          <img src="/logo.png" alt="" className="login-logo-glow mx-auto mb-6 h-14 w-14 rounded-xl" />
          <h1 className="text-xl font-semibold text-white">{konto?.name ?? 'Maravilla Konto'}</h1>
          <p className="mt-1 mb-6 text-sm text-white/60">{t('cloud.sign_in_again')}</p>
          <Button className="w-full" onClick={() => void startConnecting(konto?.handle)}>
            {t('cloud.sign_in')}
          </Button>
          <Button variant="ghost" className="mt-2 w-full text-white/70" onClick={() => void switchKonto(null)}>
            {t('cloud.use_local')}
          </Button>
        </div>
      </div>
    </div>
  );
}
