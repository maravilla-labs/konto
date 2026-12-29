import { invoke } from './cloud';
import { reportSignIn } from './desktopSignIn';
import { freshToken } from './desktopToken';

export interface Assistant {
  kind: string;
  installed: boolean;
  /** `elsewhere`: allowed for other books than those open now. `broken`: the assistant's settings or the place of the app have changed. */
  state: 'off' | 'on' | 'elsewhere' | 'broken';
  user: string | null;
  /** The settings Konto changes; null if people enter Konto there themselves. */
  file: string | null;
  /** What the assistant starts. */
  command: string[];
  /** The entry to copy, without any secret. */
  snippet: string;
}

/** What to do before an assistant notices its new connection. */
export function afterConnect({ kind, file }: Assistant): string {
  if (kind === 'codex') return 'assistants.connected.codex';
  if (file === null) return 'assistants.connected.copy';
  return ['claude-code', 'gemini-cli'].includes(kind) ? 'assistants.connected.session' : 'assistants.connected.quit';
}

/** For a terminal: with quotes where the path has spaces. */
export const commandLine = (command: string[]) =>
  command.map((part) => (/^[\w./:-]+$/.test(part) ? part : `"${part}"`)).join(' ');

export const listAssistants = () => invoke<Assistant[]>('assistant_list');

/** The assistant works as the person who is signed in. */
export async function connectAssistant(kind: string): Promise<void> {
  const token = await freshToken();
  await reportSignIn();
  await invoke('assistant_connect', { token, kind });
}

export const disconnectAssistant = (kind: string) => invoke<void>('assistant_disconnect', { kind });

/** The page an assistant was asked to show. */
export const takeAssistantPage = () => invoke<string | null>('assistant_take_page');

export const windowStays = () => invoke<boolean>('window_stays');
export const setWindowStays = (stay: boolean) => invoke<void>('window_set_stays', { stay });
export const putWindowAway = (quit: boolean) => invoke<void>('window_put_away', { quit });
export const setMenuTexts = (open: string, quit: string, choose: string) =>
  invoke<void>('window_menu_texts', { open, quit, choose });

const KNOWN_ERRORS = ['forbidden', 'move_app', 'config', 'taken', 'trial', 'lost'];

export function assistantError(err: unknown, t: (key: string) => string): string {
  const { code, detail } = (err ?? {}) as { code?: string; detail?: string };
  if (code && KNOWN_ERRORS.includes(code)) return t(`assistants.error_${code}`);
  return `${t('assistants.error_other')} ${detail || code || String(err)}`;
}
