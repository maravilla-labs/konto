export interface ApiKey {
  id: string;
  name: string;
  /** The first characters, to recognise it. */
  start: string;
  read_only: boolean;
  /** The last day it works. */
  expires_on: string | null;
  expired: boolean;
  last_used_on: string | null;
  created_at: string;
  user_id: string;
  user_name: string;
}

export interface CreateApiKey {
  name: string;
  read_only: boolean;
  expires_on: string | null;
}

/** Only the answer to creating one contains the key itself. */
export interface CreatedApiKey extends ApiKey {
  key: string;
}
