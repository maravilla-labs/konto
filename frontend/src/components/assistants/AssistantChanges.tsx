import { useCallback, useEffect, useRef } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { useLocation } from 'react-router-dom';
import { useWindowEvent } from '@/hooks/useWindowEvent';

const WAIT = 300;

/** Shows at once what an assistant has changed, without touching what is being written. */
export function AssistantChanges() {
  const queries = useQueryClient();
  const { pathname } = useLocation();
  const writing = useRef(false);
  const timer = useRef<number | undefined>(undefined);

  useEffect(() => {
    writing.current = /\/(new|edit)$|^\/settings/.test(pathname);
  }, [pathname]);

  const reload = useCallback(() => {
    const look = () => {
      // A dialog may hold a form; its page follows once it is closed.
      if (document.querySelector('[role="dialog"], [role="alertdialog"]')) {
        timer.current = window.setTimeout(look, WAIT);
        return;
      }
      // On a form, the other pages load anew when they are opened.
      void queries.invalidateQueries({ refetchType: writing.current ? 'none' : 'active' });
    };
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(look, WAIT);
  }, [queries]);

  useEffect(() => () => window.clearTimeout(timer.current), []);
  useWindowEvent('assistant-changed', reload);

  return null;
}
