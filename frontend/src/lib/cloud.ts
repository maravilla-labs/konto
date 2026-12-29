/**
 * Hosted Konto (Maravilla Cloud). In the desktop app: the connection to it. In
 * the browser: what the hosting page says about the desktop app. A Konto that
 * people run themselves knows neither.
 */
import { freshToken } from './desktopToken';
import { isTauri } from './platform';

export interface CloudKonto {
  handle: string;
  name: string;
}

interface KnownKonto extends CloudKonto {
  url: string;
}

export interface CloudStatus {
  /** Handle of the hosted Konto on screen, null for the books on this computer. */
  active: string | null;
  /** Every organisation this app is connected to. */
  known: KnownKonto[];
  /** The books on this computer were copied to the cloud and rest here. */
  moved: boolean;
}

export type CloudEvent =
  | { kind: 'connected'; handle: string; name: string; access_token: string; refresh_token: string; empty: boolean; admin: boolean }
  | { kind: 'open'; org: string }
  | { kind: 'failed' };

/** Set by the hosting page before the app loads. */
interface HostedPage {
  org: string;
  name: string;
  /** Page to choose another organisation. */
  switchUrl: string;
  /** Download addresses; missing while there is no suitable version. */
  mac?: string;
  windows?: string;
}

declare global {
  interface Window {
    kontoHosted?: HostedPage;
  }
}

const TOKENS = 'konto_tokens';
let status: CloudStatus = { active: null, known: [], moved: false };

export async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const core = await import('@tauri-apps/api/core');
  return core.invoke<T>(cmd, args);
}

/** Loaded once the database is unlocked, before the first page shows. */
export async function loadCloudStatus(): Promise<void> {
  if (!isTauri()) return;
  try {
    status = await invoke<CloudStatus>('cloud_status');
  } catch {
    // Keep working with the books on this computer.
  }
}

export function cloudStatus(): CloudStatus {
  return status;
}

/** The hosted Konto the desktop app shows, if it does. */
export function activeKonto(): KnownKonto | undefined {
  return status.known.find((k) => k.handle === status.active);
}

/** The desktop app shows a hosted Konto. */
export function isCloudActive(): boolean {
  return status.active !== null;
}

/** Name and address if this Konto is hosted: people sign in with Maravilla there, not with a password. */
export function hostedKonto(): { name: string; url: string } | undefined {
  const page = hostedPage();
  return page ? { name: page.name, url: window.location.origin } : activeKonto();
}

/** In the browser: the organisation whose hosted Konto this is. */
export function hostedPage(): HostedPage | undefined {
  return isTauri() ? undefined : window.kontoHosted;
}

/** The desktop app works with the books on this computer. */
export function isLocalDesktop(): boolean {
  return isTauri() && status.active === null;
}

/** Sign in with the normal browser. */
export function connectCloud(org?: string | null): Promise<void> {
  return invoke('cloud_connect', { org: org ?? null });
}

export function takeCloudEvent(): Promise<CloudEvent | null> {
  return invoke<CloudEvent | null>('cloud_take_event');
}

/** Each Konto keeps its own sign-in, so switching does not ask again. */
function tokenKey(handle: string | null) {
  return handle === null ? `${TOKENS}_local` : `${TOKENS}_cloud_${handle}`;
}

function setAside() {
  const tokens = localStorage.getItem(TOKENS);
  if (tokens) localStorage.setItem(tokenKey(status.active), tokens);
  else localStorage.removeItem(tokenKey(status.active));
}

/** Starts the screens anew with the Konto chosen before. */
function start(handle: string | null) {
  const tokens = localStorage.getItem(tokenKey(handle));
  if (tokens) localStorage.setItem(TOKENS, tokens);
  else localStorage.removeItem(TOKENS);
  localStorage.removeItem('konto_user');
  window.location.replace('/');
}

export interface Tokens {
  access_token: string;
  refresh_token: string;
}

function keepTokens(handle: string, { access_token, refresh_token }: Tokens) {
  localStorage.setItem(tokenKey(handle), JSON.stringify({ access_token, refresh_token }));
}

/** `null`: the books on this computer. */
export async function switchKonto(handle: string | null): Promise<void> {
  // The tokens of the current one are older than those just received for it.
  if (handle !== status.active) setAside();
  await invoke('cloud_use', { handle });
  start(handle);
}

/**
 * After signing in. Resolves to true when the person should choose what happens
 * to the books on this computer, otherwise the hosted ones open.
 */
export async function arrive(
  konto: CloudKonto & Tokens & { admin: boolean },
  hasLocalBooks: () => Promise<boolean>,
): Promise<boolean> {
  keepTokens(konto.handle, konto);
  await loadCloudStatus();
  if (konto.admin && isLocalDesktop() && !status.moved && (await hasLocalBooks())) return true;
  await switchKonto(konto.handle);
  return false;
}

/** Copy the books on this computer to the cloud; returns files left out. */
export async function copyBooks(handle: string, replace: boolean): Promise<string[]> {
  const cloud = JSON.parse(localStorage.getItem(tokenKey(handle)) ?? '{}') as Partial<Tokens>;
  const { skipped, ...tokens } = await invoke<Tokens & { skipped: string[] }>('cloud_copy_books', {
    token: await freshToken(),
    handle,
    cloudToken: cloud.access_token ?? '',
    replace,
  });
  keepTokens(handle, tokens);
  return skipped;
}

/** Work with the books on this computer again after copying them. */
export async function resumeLocal(): Promise<void> {
  await invoke('cloud_resume_local', { token: await freshToken() });
  await loadCloudStatus();
}

export async function disconnectCloud(handle: string): Promise<void> {
  const wasOpen = status.active === handle;
  await invoke('cloud_disconnect', { handle });
  localStorage.removeItem(tokenKey(handle));
  if (wasOpen) start(null);
  else await loadCloudStatus();
}

/** In the browser: every organisation whose Konto the person may open, as of the last sign-in. */
export function hostedOrgs(): CloudKonto[] {
  if (!hostedPage()) return [];
  try {
    return JSON.parse(localStorage.getItem('konto_orgs') ?? '[]') as CloudKonto[];
  } catch {
    return [];
  }
}

/** For the web version; `null` where the desktop app cannot be used. */
export function desktopOffer(): { open: string; download: string } | null {
  const page = hostedPage();
  if (!page) return null;
  const agent = navigator.userAgent;
  // An iPad calls itself a Mac.
  const mac = agent.includes('Macintosh') && navigator.maxTouchPoints < 2;
  const download = mac ? page.mac : agent.includes('Windows') ? page.windows : undefined;
  if (!download) return null;
  return { open: `maravilla-konto://open?org=${encodeURIComponent(page.org)}`, download };
}
