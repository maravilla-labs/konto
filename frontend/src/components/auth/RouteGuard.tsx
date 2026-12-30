import { Navigate, Outlet, useLocation } from 'react-router-dom';
import { useAccess } from '@/hooks/useAccess';
import { useI18n } from '@/i18n';
import { canOpen, homePath } from '@/lib/access';
import { isHiddenPage } from '@/lib/books';

/** Shows a page only to the roles its navigation item names. */
export function RouteGuard() {
  const { role } = useAccess();
  const { pathname } = useLocation();
  const { t } = useI18n();

  if (canOpen(role, pathname)) return <Outlet />;
  if (pathname === '/dashboard' || isHiddenPage(pathname)) return <Navigate to={homePath(role)} replace />;

  return (
    <div className="flex flex-1 flex-col items-center justify-center gap-4 p-8">
      <h1 className="text-2xl font-bold">{t('access.denied_title', 'Access denied')}</h1>
      <p className="text-muted-foreground">
        {t('access.denied_text', 'Your role does not include this page.')}
      </p>
    </div>
  );
}
