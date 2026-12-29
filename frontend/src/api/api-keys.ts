import client from './client';
import type { ApiKey, CreateApiKey, CreatedApiKey } from '@/types/api-key';

export const apiKeysApi = {
  /** One's own; administrators get those of everybody. */
  list() {
    return client.get<ApiKey[]>('/api-keys');
  },

  create(data: CreateApiKey) {
    return client.post<CreatedApiKey>('/api-keys', data);
  },

  revoke(id: string) {
    return client.delete<void>(`/api-keys/${id}`);
  },
};
