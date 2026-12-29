import { useState } from 'react';
import { Loader2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import {
  Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle,
} from '@/components/ui/dialog';
import { useAuth } from '@/hooks/useAuth';
import { useI18n } from '@/i18n';
import { copyBooks, switchKonto, type CloudKonto } from '@/lib/cloud';

const KNOWN = ['not_empty', 'signed_out', 'forbidden', 'cloud_forbidden', 'cloud_too_old', 'offline', 'busy'];

type Step = 'choose' | 'confirm' | 'copying' | 'done';

interface Props {
  konto: CloudKonto;
  /** Nothing was entered in the hosted Konto so far. */
  empty: boolean;
  onClose: () => void;
}

/** Right after connecting: what happens to the books on this computer. */
export function BooksChoice({ konto, empty, onClose }: Props) {
  const { t } = useI18n();
  const { user } = useAuth();
  const [step, setStep] = useState<Step>('choose');
  const [occupied, setOccupied] = useState(!empty);
  const [error, setError] = useState<string | null>(null);
  const [skipped, setSkipped] = useState<string[]>([]);
  // Only an administrator may take a copy of everything.
  const mayCopy = user?.role === 'admin';

  async function copy() {
    setStep('copying');
    setError(null);
    try {
      const left = await copyBooks(konto.handle, occupied);
      if (left.length === 0) return await switchKonto(konto.handle);
      setSkipped(left);
      setStep('done');
    } catch (e) {
      const code = (e as { code?: string })?.code ?? '';
      if (code === 'not_empty') setOccupied(true);
      setError(t(`copy.error_${KNOWN.includes(code) ? code : 'other'}`));
      setStep('choose');
    }
  }

  const open = () => void switchKonto(konto.handle);
  const text = {
    choose: occupied ? 'copy.occupied' : 'copy.empty',
    confirm: 'copy.confirm',
    copying: 'copy.copying',
    done: 'copy.skipped',
  }[step];

  return (
    <Dialog open onOpenChange={(next) => { if (!next && step !== 'copying') onClose(); }}>
      <DialogContent showCloseButton={step !== 'copying'}>
        <DialogHeader>
          <DialogTitle>{`${t('copy.connected')} ${konto.name}`}</DialogTitle>
          <DialogDescription>{t(text)}</DialogDescription>
        </DialogHeader>
        {error && <p role="alert" className="text-sm text-destructive">{error}</p>}
        {step === 'choose' && !mayCopy && <p className="text-sm text-muted-foreground">{t('copy.admin_only')}</p>}
        {step === 'done' && (
          <ul className="max-h-40 overflow-auto text-sm">{skipped.map((f) => <li key={f}>{f}</li>)}</ul>
        )}
        {step === 'copying' && <Loader2 className="mx-auto h-6 w-6 animate-spin text-primary" />}
        {step === 'choose' && (
          <div className="grid gap-2">
            {occupied && <Button onClick={open}>{t('copy.open')}</Button>}
            <Button
              variant={occupied ? 'outline' : 'default'}
              disabled={!mayCopy}
              onClick={() => (occupied ? setStep('confirm') : void copy())}
            >
              {t(occupied ? 'copy.replace' : 'copy.start')}
            </Button>
            {!occupied && <Button variant="outline" onClick={open}>{t('copy.open_empty')}</Button>}
            <Button variant="ghost" onClick={onClose}>{t('copy.stay')}</Button>
          </div>
        )}
        {step === 'confirm' && (
          <DialogFooter>
            <Button variant="ghost" onClick={() => setStep('choose')}>{t('common.cancel')}</Button>
            <Button variant="destructive" onClick={() => void copy()}>{t('copy.replace')}</Button>
          </DialogFooter>
        )}
        {step === 'done' && <DialogFooter><Button onClick={open}>{t('copy.open')}</Button></DialogFooter>}
      </DialogContent>
    </Dialog>
  );
}
