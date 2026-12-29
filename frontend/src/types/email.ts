/** With `resend` and `brevo`, `smtp_password` is the API key and the server is not used. */
export type EmailProvider = 'smtp' | 'resend' | 'brevo';

export interface EmailSettings {
  id: string;
  provider: EmailProvider;
  smtp_host: string;
  smtp_port: number;
  smtp_username: string;
  smtp_password: string;
  smtp_encryption: string;
  from_email: string;
  from_name: string;
  reply_to_email: string | null;
  bcc_email: string | null;
  is_active: boolean;
}

export interface UpdateEmailSettings {
  provider: EmailProvider;
  smtp_host: string;
  smtp_port: number;
  smtp_username: string;
  smtp_password?: string;
  smtp_encryption: string;
  from_email: string;
  from_name: string;
  reply_to_email?: string;
  bcc_email?: string;
  is_active: boolean;
}

export interface TestEmailRequest {
  to_email?: string;
  /** The own settings, even if they are not switched on. */
  own?: boolean;
}

/** Who emails come from while a host provides the mail server. */
export interface ProvidedEmail {
  from_name: string;
  from_email: string;
  reply_to_email: string | null;
}
