import type { ComponentType } from 'react';
import type { SupportedLanguage } from '@/lib/language';

/**
 * What whoever hosts Konto may add to the web version. Empty here: a host
 * replaces this folder when building, see TD-090.
 */
export interface Host {
  /** People sign in with the host here, not with a password. */
  site?: { name: string; url: string };
  /** Shown above every page. */
  Banner?: ComponentType;
  /** Entries of the menu behind the company's name beside the logo. */
  SwitchMenu?: ComponentType;
  messages?: Record<SupportedLanguage, Record<string, string>>;
}

export const host: Host = {};
