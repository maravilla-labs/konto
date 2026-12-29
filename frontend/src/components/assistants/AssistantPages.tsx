import { useCallback, useEffect } from 'react';
import { useLocation, useNavigate } from 'react-router-dom';
import { toast } from 'sonner';
import { useI18n } from '@/i18n';
import { takeAssistantPage } from '@/lib/assistants';
import { isLocalDesktop } from '@/lib/cloud';
import { useWindowEvent } from '@/hooks/useWindowEvent';

/** Opens the page an assistant was asked to show in Konto. */
export function AssistantPages() {
  const { t } = useI18n();
  const navigate = useNavigate();
  const { pathname } = useLocation();
  const writing = /\/(new|edit)$/.test(pathname);

  const take = useCallback(async () => {
    if (!isLocalDesktop()) return;
    const page = await takeAssistantPage();
    if (!page) return;
    // Leaving would lose what is being written.
    if (!writing) return navigate(page);
    toast(t('assistants.wants_page'), {
      duration: 30_000,
      action: { label: t('assistants.show_page'), onClick: () => navigate(page) },
    });
  }, [navigate, t, writing]);

  useWindowEvent('assistant-page', take);

  useEffect(() => {
    void take();
    // Once: later pages are announced.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return null;
}
