import type { Role, User } from '@/types/user';

/** The change would leave nobody who can manage users. The server refuses it too. */
export function removesLastAdmin(
  users: User[],
  roles: Role[],
  user: User,
  next: { role_id: string; is_active: boolean },
): boolean {
  const adminRole = roles.find((r) => r.name === 'admin')?.id;
  const isAdmin = (u: { role_id: string; is_active: boolean }) =>
    u.is_active && u.role_id === adminRole;
  return isAdmin(user) && !isAdmin(next) && !users.some((u) => u.id !== user.id && isAdmin(u));
}
