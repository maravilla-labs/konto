import { translate } from '@/i18n/translate';
import axios from 'axios';
import { reportSignIn } from '@/lib/desktopSignIn';
import { getApiBaseUrl } from '@/lib/platform';

const client = axios.create({
  baseURL: '/api/v1',
  headers: { 'Content-Type': 'application/json' },
});

// Bare client for refresh requests — no interceptors to avoid deadlock
const refreshClient = axios.create({
  baseURL: '/api/v1',
  headers: { 'Content-Type': 'application/json' },
});

// Initialize dynamic base URL for Tauri mode
let baseUrlInitialized = false;

async function ensureBaseUrl() {
  if (!baseUrlInitialized) {
    baseUrlInitialized = true;
    const baseURL = await getApiBaseUrl();
    client.defaults.baseURL = baseURL;
    refreshClient.defaults.baseURL = baseURL;
  }
}

// Initialize on module load (non-blocking)
ensureBaseUrl();

let isRefreshing = false;
let failedQueue: Array<{
  resolve: (token: string) => void;
  reject: (err: unknown) => void;
}> = [];

function processQueue(error: unknown, token: string | null) {
  failedQueue.forEach((prom) => {
    if (error) {
      prom.reject(error);
    } else {
      prom.resolve(token!);
    }
  });
  failedQueue = [];
}

client.interceptors.request.use(async (config) => {
  // Ensure base URL is set before any request
  await ensureBaseUrl();

  const tokens = localStorage.getItem('konto_tokens');
  if (tokens) {
    try {
      const { access_token } = JSON.parse(tokens);
      config.headers.Authorization = `Bearer ${access_token}`;
    } catch {
      localStorage.removeItem('konto_tokens');
    }
  }
  return config;
});

client.interceptors.response.use(
  (response) => response,
  async (error) => {
    const originalRequest = error.config;

    // Downloads ask for a blob, so their refusals arrive as one too.
    const body = error.response?.data;
    if (body instanceof Blob && body.type.includes('json')) {
      error.response.data = await body.text().then(JSON.parse).catch(() => body);
    }

    if (error.response?.status !== 401 || originalRequest._retry) {
      return Promise.reject(error);
    }

    if (isRefreshing) {
      return new Promise((resolve, reject) => {
        failedQueue.push({ resolve, reject });
      }).then((token) => {
        originalRequest.headers.Authorization = `Bearer ${token}`;
        return client(originalRequest);
      });
    }

    originalRequest._retry = true;
    isRefreshing = true;

    try {
      const tokens = localStorage.getItem('konto_tokens');
      if (!tokens) throw new Error(translate('x.no_tokens'));

      let refresh_token: string;
      try {
        ({ refresh_token } = JSON.parse(tokens));
      } catch {
        localStorage.removeItem('konto_tokens');
        throw new Error(translate('x.corrupted_tokens'));
      }
      const { data } = await refreshClient.post('/auth/refresh', { refresh_token });

      localStorage.setItem(
        'konto_tokens',
        JSON.stringify({
          access_token: data.access_token,
          refresh_token: data.refresh_token,
        })
      );

      void reportSignIn();
      processQueue(null, data.access_token);
      originalRequest.headers.Authorization = `Bearer ${data.access_token}`;
      return client(originalRequest);
    } catch (refreshError) {
      processQueue(refreshError, null);
      localStorage.removeItem('konto_tokens');
      localStorage.removeItem('konto_user');
      void reportSignIn();
      window.location.href = '/login';
      return Promise.reject(refreshError);
    } finally {
      isRefreshing = false;
    }
  }
);

/** Where the text for a refusal with this code is looked up. */
const ERROR_KEYS = ['errors.', 'germany.error_', 'bank.error_', 'mail.error_'];
/** These come with the missing fields; see `invoiceErrorMessage`. */
const WITH_DETAILS = ['invoice_incomplete', 'einvoice_incomplete'];

function byCode(code: string, message: string): string | undefined {
  if (WITH_DETAILS.includes(code)) return undefined;
  const rate = code === 'rate_missing' && /for (\S+) on (\d{4}-\d{2}-\d{2})/.exec(message);
  if (rate) return translate('errors.rate_missing_for').replace('{currency}', rate[1]).replace('{date}', rate[2]);
  const turnover = code === 'vat_turnover_differs' && /is (-?[\d.]+), but the ledger shows (-?[\d.]+)\./.exec(message);
  if (turnover) return translate('errors.vat_turnover_differs').replace('{declared}', turnover[1]).replace('{booked}', turnover[2]);
  const key = ERROR_KEYS.map((prefix) => prefix + code).find((k) => translate(k) !== k);
  return key && translate(key);
}

/**
 * Extract a human-readable error message from an API error.
 * The backend returns { error: "code", message } for AppError responses.
 */
export function extractErrorMessage(error: unknown): string {
  if (axios.isAxiosError(error)) {
    const data = error.response?.data;
    if (data && typeof data === 'object') {
      const code = 'error' in data && typeof data.error === 'string' ? data.error : '';
      const message = 'message' in data && typeof data.message === 'string' ? data.message : '';
      const text = code && byCode(code, message);
      if (text) return text;
      if (message) return message;
      if (code) return code;
    }
    if (error.response?.status === 413) return translate('errors.too_large');
    if (error.response?.status === 422) return translate('errors.invalid');
    if (error.message) return error.message;
  }
  if (error instanceof Error) return error.message;
  return translate('errors.unexpected');
}

/** "What failed: why", or only what failed when the server gave no reason. */
export function failureText(error: unknown, what: string): string {
  const refused = axios.isAxiosError(error) && typeof error.response?.data === 'object';
  return refused ? `${what}: ${extractErrorMessage(error)}` : what;
}

export default client;
