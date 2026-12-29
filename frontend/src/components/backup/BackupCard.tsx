import { useEffect, useState } from 'react';
import { Loader2 } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { useI18n } from '@/i18n';
import {
  backupErrorMessage,
  createBackup,
  getBackupStatus,
  MIN_BACKUP_PASSWORD,
  type BackupStatus,
} from '@/lib/backup';
import { localeForLanguage } from '@/lib/i18n-locale';
import { RestoreButton } from './RestoreButton';

export function BackupCard() {
  const { t, language } = useI18n();
  const [status, setStatus] = useState<BackupStatus | null>(null);
  const [password, setPassword] = useState('');
  const [confirm, setConfirm] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    void getBackupStatus().then((s) => {
      if (active) setStatus(s);
    });
    return () => {
      active = false;
    };
  }, []);

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    if ([...password].length < MIN_BACKUP_PASSWORD) {
      setError(t('backup.error_password_too_short'));
      return;
    }
    if (password !== confirm) {
      setError(t('security.passwords_mismatch'));
      return;
    }
    setError(null);
    setBusy(true);
    try {
      const result = await createBackup(password);
      if (!result) return;
      toast.success(t('backup.created'));
      if (result.skipped.length > 0) {
        setError(`${t('backup.skipped')} ${result.skipped.join(', ')}`);
      }
      setPassword('');
      setConfirm('');
      setStatus(await getBackupStatus());
    } catch (err) {
      setError(backupErrorMessage(err, t));
    } finally {
      setBusy(false);
    }
  }

  const last = status?.lastBackupAt
    ? new Date(status.lastBackupAt).toLocaleString(localeForLanguage(language))
    : t('backup.never');

  return (
    <Card>
      <CardHeader className="pb-3">
        <CardTitle className="text-base">{t('backup.title')}</CardTitle>
        <p className="text-sm text-muted-foreground">{t('backup.desc')}</p>
        <p className={`text-sm ${status?.overdue ? 'text-destructive' : 'text-muted-foreground'}`}>
          {t('backup.last')} {last}
        </p>
      </CardHeader>
      <CardContent className="space-y-6">
        <form onSubmit={submit} className="flex max-w-sm flex-col gap-3">
          <div className="space-y-1.5">
            <Label htmlFor="backup-pw">{t('backup.password')}</Label>
            <Input
              id="backup-pw"
              type="password"
              autoComplete="new-password"
              aria-describedby="backup-pw-hint"
              value={password}
              onChange={(e) => setPassword(e.target.value)}
            />
          </div>
          <div className="space-y-1.5">
            <Label htmlFor="backup-pw2">{t('security.confirm_password')}</Label>
            <Input
              id="backup-pw2"
              type="password"
              autoComplete="new-password"
              value={confirm}
              onChange={(e) => setConfirm(e.target.value)}
            />
          </div>
          <p id="backup-pw-hint" className="text-sm font-medium">
            {t('backup.password_warning')}
          </p>
          {error && (
            <p role="alert" className="text-sm text-destructive">
              {error}
            </p>
          )}
          <Button type="submit" disabled={busy} className="self-start">
            {busy && <Loader2 className="mr-2 h-4 w-4 animate-spin" />}
            {t('backup.create_button')}
          </Button>
        </form>
        <div className="space-y-3 border-t pt-4">
          <p className="text-sm text-muted-foreground">{t('backup.restore_intro')}</p>
          <RestoreButton signedIn disabled={busy} />
        </div>
      </CardContent>
    </Card>
  );
}
