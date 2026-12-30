import { navItems } from '@/lib/navigation';
import { isHiddenPage } from '@/lib/books';
import { isLocalDesktop } from '@/lib/cloud';
import type { Role } from '@/types/auth';

/** The first page after login. The dashboard shows financial data. */
export function homePath(role: Role): string {
  return role === 'employee' ? '/time-entries' : '/dashboard';
}

/** Whether a role can use the page at this path. Pages inherit the roles of the closest navigation item. */
export function canOpen(role: Role, pathname: string): boolean {
  // The address of the books on this computer changes at every start.
  if (pathname === '/settings/api' && isLocalDesktop()) return false;
  if (isHiddenPage(pathname)) return false;
  if (role === 'auditor' && /\/(new|edit)$/.test(pathname)) return false;

  let closest: (typeof navItems)[number] | undefined;
  for (const item of navItems) {
    const matches = pathname === item.path || pathname.startsWith(`${item.path}/`);
    if (matches && item.path.length > (closest?.path.length ?? 0)) closest = item;
  }
  return !closest || closest.roles.length === 0 || closest.roles.includes(role);
}
