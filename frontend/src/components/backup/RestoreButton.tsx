import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { useI18n } from '@/i18n';
import { RestoreDialog } from './RestoreDialog';

/** Button that opens the restore dialog. */
export function RestoreButton({
  signedIn = false,
  ...props
}: Omit<React.ComponentProps<typeof Button>, 'onClick'> & { signedIn?: boolean }) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button type="button" variant="outline" {...props} onClick={() => setOpen(true)}>
        {t('backup.restore_button')}
      </Button>
      <RestoreDialog open={open} onOpenChange={setOpen} signedIn={signedIn} />
    </>
  );
}
