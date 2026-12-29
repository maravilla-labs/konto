import { isTauri } from './platform';

/**
 * Tells the desktop app who is signed in now. While a hosted Konto is open,
 * assistants use this sign-in, and lose it when the person signs out.
 */
export async function reportSignIn(): Promise<void> {
  if (!isTauri()) return;
  let refreshToken: string | null = null;
  try {
    refreshToken = JSON.parse(localStorage.getItem('konto_tokens') ?? '{}').refresh_token ?? null;
  } catch {
    // Unreadable is the same as signed out.
  }
  const { invoke } = await import('@tauri-apps/api/core');
  await invoke('assistant_sign_in', { refreshToken }).catch(() => undefined);
}
