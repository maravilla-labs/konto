import { authApi } from '@/api/auth';

/**
 * The current user's access token, renewed first if it has expired. The desktop
 * shell checks it because its commands do not go through the API.
 */
export async function freshToken(): Promise<string | null> {
  try {
    await authApi.me();
    return JSON.parse(localStorage.getItem('konto_tokens') ?? '{}').access_token ?? null;
  } catch {
    return null;
  }
}
