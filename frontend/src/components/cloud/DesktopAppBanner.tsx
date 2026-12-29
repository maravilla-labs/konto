import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { useI18n } from '@/i18n';
import { desktopOffer } from '@/lib/cloud';

const SEEN = 'konto_desktop_offer_seen';

/** Hosted web version: offers the desktop app until it is dismissed. */
export function DesktopAppBanner() {
  const { t } = useI18n();
  const [seen, setSeen] = useState(() => localStorage.getItem(SEEN) !== null);
  const offer = desktopOffer();
  if (!offer || seen) return null;

  function dismiss() {
    localStorage.setItem(SEEN, '1');
    setSeen(true);
  }

  return (
    <div role="status" className="flex flex-wrap items-center gap-3 border-b bg-muted px-4 py-2 text-sm">
      <span className="flex-1">{t('cloud.offer')}</span>
      <Button asChild size="sm"><a href={offer.download}>{t('cloud.download')}</a></Button>
      <Button asChild size="sm" variant="outline"><a href={offer.open}>{t('cloud.open_in_app')}</a></Button>
      <Button size="sm" variant="ghost" onClick={dismiss}>{t('cloud.not_now')}</Button>
    </div>
  );
}
