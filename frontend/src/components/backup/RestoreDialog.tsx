import { useState } from 'react';
import { FolderOpen, Loader2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { useI18n } from '@/i18n';
import {
  backupErrorMessage,
  chooseBackupFile,
  inspectBackup,
  restoreBackup,
  type BackupInfo,
} from '@/lib/backup';
import { localeForLanguage } from '@/lib/i18n-locale';

interface RestoreDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** Whether a user is signed in, who must then be an administrator. */
  signedIn: boolean;
}

/**
 * Restore from a backup file: choose file and password, confirm what was found,
 * then replace the data and restart. Works without a running backend, so it is
 * also offered when the app is locked or failed to start.
 */
export function RestoreDialog({ open, onOpenChange, signedIn }: RestoreDialogProps) {
  const { t, language } = useI18n();
  const [file, setFile] = useState<string | null>(null);
  const [password, setPassword] = useState('');
  const [info, setInfo] = useState<BackupInfo | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  function change(next: boolean) {
    if (busy) return;
    setFile(null);
    setPassword('');
    setInfo(null);
    setError(null);
    onOpenChange(next);
  }

  async function run(work: () => Promise<void>) {
    setBusy(true);
    setError(null);
    try {
      await work();
    } catch (err) {
      setError(backupErrorMessage(err, t));
    } finally {
      setBusy(false);
    }
  }

  const choose = () =>
    run(async () => {
      const chosen = await chooseBackupFile();
      if (!chosen) return;
      setFile(chosen);
      setInfo(null);
    });

  function submit(e: React.FormEvent) {
    e.preventDefault();
    if (!file || !password || busy) return;
    void run(async () => {
      if (info) await restoreBackup(password, signedIn);
      else setInfo(await inspectBackup(password));
    });
  }

  return (
    <Dialog open={open} onOpenChange={change}>
      <DialogContent>
        <form onSubmit={submit} className="space-y-4">
          <DialogHeader>
            <DialogTitle>{t('backup.restore_title')}</DialogTitle>
            <DialogDescription>{t('backup.restore_desc')}</DialogDescription>
          </DialogHeader>

          <div className="flex items-center gap-3">
            <Button type="button" variant="outline" onClick={() => void choose()} disabled={busy}>
              <FolderOpen className="mr-2 h-4 w-4" />
              {t('backup.choose_file')}
            </Button>
            <span className="min-w-0 truncate text-sm text-muted-foreground" title={file ?? ''}>
              {file ?? t('backup.no_file')}
            </span>
          </div>

          <div className="space-y-1.5">
            <Label htmlFor="restore-pw">{t('backup.password')}</Label>
            <Input
              id="restore-pw"
              type="password"
              autoComplete="off"
              value={password}
              disabled={busy}
              onChange={(e) => {
                setPassword(e.target.value);
                setInfo(null);
              }}
            />
          </div>

          {info && (
            <div className="space-y-2 rounded-lg bg-muted p-3 text-sm">
              <p className="font-medium">
                {info.company ?? t('backup.no_company')}
                {', '}
                {new Date(info.createdAt).toLocaleString(localeForLanguage(language))}
              </p>
              <p>{t('backup.restore_warning')}</p>
            </div>
          )}
          {error && (
            <p role="alert" className="text-sm text-destructive">
              {error}
            </p>
          )}

          <DialogFooter>
            <Button type="button" variant="ghost" onClick={() => change(false)} disabled={busy}>
              {t('common.cancel')}
            </Button>
            <Button
              type="submit"
              variant={info ? 'destructive' : 'default'}
              disabled={busy || !file || !password}
            >
              {busy && <Loader2 className="mr-2 h-4 w-4 animate-spin" />}
              {info ? t('backup.restore_confirm') : t('backup.check')}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
