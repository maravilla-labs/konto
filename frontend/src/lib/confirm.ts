/**
 * In-app replacement for `window.confirm`, which answers "yes" without showing
 * anything in the packaged macOS app.
 */
export interface ConfirmRequest {
  message: string;
  /** Without these it asks whether to delete. */
  title?: string;
  action?: string;
  resolve: (confirmed: boolean) => void;
}

let current: ConfirmRequest | null = null;
const listeners = new Set<() => void>();

function set(next: ConfirmRequest | null) {
  current = next;
  listeners.forEach((listener) => listener());
}

/** Ask before deleting something. Resolves to `false` if the user cancels. */
export function confirmDelete(message: string): Promise<boolean> {
  current?.resolve(false);
  return new Promise((resolve) => set({ message, resolve }));
}

/** Ask before anything else that has consequences. */
export function confirmAction(title: string, message: string, action: string): Promise<boolean> {
  current?.resolve(false);
  return new Promise((resolve) => set({ title, message, action, resolve }));
}

export function answerConfirm(confirmed: boolean) {
  const request = current;
  set(null);
  request?.resolve(confirmed);
}

export function subscribeConfirm(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export const currentConfirm = () => current;
