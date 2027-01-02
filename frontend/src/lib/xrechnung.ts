import axios, { type AxiosResponse } from 'axios';
import { toast } from 'sonner';
import { invoiceErrorMessage } from './invoice-errors';
import { saveFile } from './native';

/** Saves an XRechnung, or says what is missing for one. */
export async function saveXRechnung(
  request: Promise<AxiosResponse<Blob>>,
  filename: string,
  t: (key: string, fallback?: string) => string,
) {
  try {
    const res = await request;
    await saveFile(new Blob([res.data], { type: 'application/xml' }), filename);
  } catch (error) {
    // The file was asked for as a blob, so the error comes as one too.
    if (axios.isAxiosError(error) && error.response?.data instanceof Blob) {
      error.response.data = JSON.parse(await error.response.data.text());
    }
    toast.error(invoiceErrorMessage(error, t), { duration: 15000 });
  }
}
