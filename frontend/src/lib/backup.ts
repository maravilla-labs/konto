/** Backup and restore IPC wrappers (Tauri desktop only). */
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

/** Must match MIN_PASSWORD_LEN in the konto-backup crate. */
export const MIN_BACKUP_PASSWORD = 10;

const FILTERS = [{ name: 'Konto Backup', extensions: ['kontobackup'] }];

const KNOWN_ERRORS = [
  'wrong_password',
  'password_too_short',
  'not_a_backup',
  'damaged',
  'too_new',
  'bad_location',
  'pending',
  'busy',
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

/** Ask where to save; `null` if cancelled. */
export async function chooseBackupTarget(): Promise<string | null> {
  const { save } = await import('@tauri-apps/plugin-dialog');
  const now = new Date();
  const pad = (n: number) => String(n).padStart(2, '0');
  const day = `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
  return save({ defaultPath: `konto-${day}.kontobackup`, filters: FILTERS });
}

/** Ask for an existing backup; `null` if cancelled. */
export async function chooseBackupFile(): Promise<string | null> {
  const { open } = await import('@tauri-apps/plugin-dialog');
  return open({ multiple: false, directory: false, filters: FILTERS });
}

export async function createBackup(path: string, password: string): Promise<void> {
  await invoke('backup_create', { path, password });
}

export async function inspectBackup(path: string, password: string): Promise<BackupInfo> {
  return invoke<BackupInfo>('backup_inspect', { path, password });
}

/**
 * Check and prepare the whole backup, then restart into it. If this rejects,
 * the current data is unchanged.
 */
export async function restoreBackup(path: string, password: string): Promise<void> {
  await invoke('backup_restore', { path, password });
  // The session belongs to a user of the data being replaced.
  localStorage.removeItem('konto_tokens');
  localStorage.removeItem('konto_user');
  await invoke('restart_app');
}
