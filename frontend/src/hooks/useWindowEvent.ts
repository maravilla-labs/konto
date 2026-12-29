import { useEffect, useRef } from 'react';
import { isTauri } from '@/lib/platform';

/** Listens to the desktop app; does nothing in the browser. */
export function useWindowEvent(name: string, handler: () => void) {
  const latest = useRef(handler);
  useEffect(() => {
    latest.current = handler;
  }, [handler]);

  useEffect(() => {
    if (!isTauri()) return;
    let stop: (() => void) | undefined;
    let gone = false;
    void (async () => {
      const { getCurrentWindow } = await import('@tauri-apps/api/window');
      if (getCurrentWindow().label !== 'main') return;
      const unlisten = await getCurrentWindow().listen(name, () => latest.current());
      if (gone) unlisten();
      else stop = unlisten;
    })();
    return () => {
      gone = true;
      stop?.();
    };
  }, [name]);
}
