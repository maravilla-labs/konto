/**
 * Platform detection utilities for Tauri desktop vs web browser mode.
 */

/** Address of the embedded server or the hosted Konto, without a slash at the end. */
let cachedAddress: string | null = null;

/** Check if running inside a Tauri desktop app. */
export function isTauri(): boolean {
  return '__TAURI_INTERNALS__' in window;
}

/** Get the API base URL depending on platform. */
export async function getApiBaseUrl(): Promise<string> {
  if (!isTauri()) {
    return '/api/v1';
  }

  // In Tauri mode, get the address from the IPC command
  if (cachedAddress === null) {
    try {
      const { invoke } = await import('@tauri-apps/api/core');
      cachedAddress = await invoke<string>('get_server_address');
    } catch {
      // Fallback if IPC fails
      cachedAddress = 'http://127.0.0.1:3000';
    }
  }

  return `${cachedAddress}/api/v1`;
}

/** Get the uploads base URL depending on platform. */
export async function getUploadsBaseUrl(): Promise<string> {
  if (!isTauri()) {
    return '/uploads';
  }

  if (cachedAddress === null) {
    await getApiBaseUrl(); // populates cachedAddress
  }

  return `${cachedAddress}/uploads`;
}

/**
 * Resolve an upload path (e.g. "/uploads/logo.png") to a full URL.
 * In web mode, returns the path as-is (Vite proxy handles it).
 * In Tauri mode, prepends the backend's dynamic host:port.
 * Safe to call synchronously after app init (cachedAddress is set by ensureBaseUrl).
 */
export function resolveUploadUrl(path: string | null | undefined): string | null {
  if (!path) return null;
  // Normalize: ensure leading slash
  const normalized = path.startsWith('/') ? path : `/${path}`;
  if (!isTauri() || cachedAddress === null) {
    return normalized;
  }
  // In Tauri mode, point directly to the embedded backend server
  return `${cachedAddress}${normalized}`;
}

/** Address of an API path for `fetch`; the desktop app has no server of its own origin. */
export function apiUrl(path: string): string {
  return `${isTauri() ? (cachedAddress ?? '') : ''}/api/v1${path}`;
}
