import { toast } from 'sonner';
import { translate } from '@/i18n/translate';
import { connectCloud } from './cloud';

/** Opens the sign-in in the browser and says so. */
export async function startConnecting(org?: string | null) {
  try {
    await connectCloud(org);
    toast.info(translate('cloud.continue_in_browser'));
  } catch {
    toast.error(translate('cloud.failed'));
  }
}
