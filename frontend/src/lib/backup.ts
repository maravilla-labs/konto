/** Backup and restore IPC wrappers (Tauri desktop only). */
import { authApi } from '@/api/auth';
import { isTauri } from './platform';

export interface BackupStatus {
  lastBackupAt: string | null;
  overdue: boolean;
}

export interface BackupInfo {
  createdAt: string;
  appVersion: string;
  company: string | null;
}

export interface BackupResult {
  createdAt: string;
  /** Files left out because of their type. */
  skipped: string[];
}

/** Must match MIN_PASSWORD_LEN in the konto-backup crate. */
export const MIN_BACKUP_PASSWORD = 10;

const KNOWN_ERRORS = [
  'wrong_password',
  'password_too_short',
  'not_a_backup',
  'damaged',
  'too_new',
  'bad_location',
  'pending',
  'busy',
  'forbidden',
];

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<T>(cmd, args);
}

/** Text for a rejected backup command. */
export function backupErrorMessage(err: unknown, t: (key: string) => string): string {
  const { code, detail } = (err ?? {}) as { code?: string; detail?: string };
  if (code && KNOWN_ERRORS.includes(code)) return t(`backup.error_${code}`);
  return `${t('backup.error_other')} ${detail ?? String(err)}`;
}

export async function getBackupStatus(): Promise<BackupStatus | null> {
  if (!isTauri()) return null;
  try {
    return await invoke<BackupStatus>('backup_status');
  } catch {
    return null;
  }
}

/**
 * The current user's access token, renewed first if it has expired. The desktop
 * shell checks it because these commands do not go through the API.
 */
async function freshToken(): Promise<string | null> {
  try {
    await authApi.me();
    return JSON.parse(localStorage.getItem('konto_tokens') ?? '{}').access_token ?? null;
  } catch {
    return null;
  }
}

/** Ask where to save and write the backup; `null` if cancelled. */
export async function createBackup(password: string): Promise<BackupResult | null> {
  return invoke<BackupResult | null>('backup_create', { token: await freshToken(), password });
}

/** Let the user pick a backup; resolves to its name, or `null` if cancelled. */
export async function chooseBackupFile(): Promise<string | null> {
  return invoke<string | null>('backup_choose');
}

/** Describe the backup picked last. */
export async function inspectBackup(password: string): Promise<BackupInfo> {
  return invoke<BackupInfo>('backup_inspect', { password });
}

/**
 * Check and prepare the backup picked last, then restart into it. If this
 * rejects, the current data is unchanged. `signedIn` is false where nobody can
 * sign in: during setup, when locked or after a failed start.
 */
export async function restoreBackup(password: string, signedIn: boolean): Promise<void> {
  await invoke('backup_restore', { token: signedIn ? await freshToken() : null, password });
  // The session belongs to a user of the data being replaced.
  localStorage.removeItem('konto_tokens');
  localStorage.removeItem('konto_user');
  await invoke('restart_app');
}
