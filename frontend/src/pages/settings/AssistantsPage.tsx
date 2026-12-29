import { useEffect, useState } from 'react';
import { Loader2 } from 'lucide-react';
import { toast } from 'sonner';
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { Button } from '@/components/ui/button';
import { Card, CardContent } from '@/components/ui/card';
import { Label } from '@/components/ui/label';
import { Switch } from '@/components/ui/switch';
import { useI18n } from '@/i18n';
import {
  assistantError,
  connectAssistant,
  disconnectAssistant,
  listAssistants,
  setWindowStays,
  windowStays,
  type Assistant,
} from '@/lib/assistants';
import { cloudStatus, isCloudActive } from '@/lib/cloud';
import { isTauri } from '@/lib/platform';

export function AssistantsPage() {
  const { t } = useI18n();
  const [list, setList] = useState<Assistant[]>([]);
  const [stays, setStays] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [asked, setAsked] = useState<string | null>(null);
  const resting = isCloudActive() ? 'assistants.hosted' : cloudStatus().moved ? 'assistants.moved' : null;

  useEffect(() => {
    if (!isTauri()) return;
    let active = true;
    void listAssistants().then((found) => active && setList(found), () => undefined);
    void windowStays().then((on) => active && setStays(on), () => undefined);
    return () => {
      active = false;
    };
  }, []);

  async function change(kind: string, work: (kind: string) => Promise<void>, done: string) {
    setBusy(kind);
    try {
      await work(kind);
      toast.success(t(done));
    } catch (err) {
      toast.error(assistantError(err, t));
    } finally {
      setBusy(null);
      setList(await listAssistants().catch(() => list));
    }
  }

  async function keep(on: boolean) {
    setStays(on);
    try {
      await setWindowStays(on);
    } catch (err) {
      setStays(!on);
      toast.error(assistantError(err, t));
    }
  }

  function stateOf({ installed, state, user }: Assistant) {
    if (state === 'off' && !installed) return t('assistants.missing');
    return state === 'on' ? `${t('assistants.state.on')} ${user ?? ''}` : t(`assistants.state.${state}`);
  }

  return (
    <div className="space-y-6">
      <div>
        <h2 className="text-lg font-semibold">{t('assistants.title')}</h2>
        <p className="text-sm text-muted-foreground">{t('assistants.subtitle')}</p>
      </div>
      {!isTauri() ? (
        <Card>
          <CardContent className="py-6 text-sm text-muted-foreground">{t('assistants.desktop_only')}</CardContent>
        </Card>
      ) : (
        <>
          {resting && (
            <Card>
              <CardContent className="py-6 text-sm">{t(resting)}</CardContent>
            </Card>
          )}
          <Card>
            <CardContent className="space-y-4">
              {list.map((assistant) => {
                const { kind, installed, state } = assistant;
                return (
                  <div key={kind} className="flex flex-wrap items-center justify-between gap-3">
                    <div className="min-w-0 flex-1">
                      <p className="text-sm font-medium">{t(`assistants.name.${kind}`)}</p>
                      <p className="text-sm text-muted-foreground">{stateOf(assistant)}</p>
                    </div>
                    <div className="flex gap-2">
                      {busy === kind && <Loader2 className="h-5 w-5 animate-spin self-center text-muted-foreground" />}
                      {state !== 'on' && installed && !resting && (
                        <Button size="sm" disabled={busy !== null} onClick={() => setAsked(kind)}>
                          {t(state === 'off' ? 'assistants.connect' : 'assistants.reconnect')}
                        </Button>
                      )}
                      {state !== 'off' && (
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={busy !== null}
                          onClick={() => void change(kind, disconnectAssistant, 'assistants.disconnected')}
                        >
                          {t('assistants.disconnect')}
                        </Button>
                      )}
                    </div>
                  </div>
                );
              })}
              <p className="text-sm text-muted-foreground">{t('assistants.how')}</p>
            </CardContent>
          </Card>
          <Card>
            <CardContent className="flex items-start justify-between gap-4">
              <div>
                <Label htmlFor="window-stays">{t('window.stay_label')}</Label>
                <p className="mt-1 text-sm text-muted-foreground">{t('window.stay_hint')}</p>
              </div>
              <Switch id="window-stays" checked={stays} onCheckedChange={(on) => void keep(on)} />
            </CardContent>
          </Card>
        </>
      )}
      <AlertDialog open={asked !== null} onOpenChange={(open) => { if (!open) setAsked(null); }}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t('assistants.confirm_title')}</AlertDialogTitle>
            <AlertDialogDescription>{t('assistants.confirm_text')}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t('common.cancel')}</AlertDialogCancel>
            <AlertDialogAction onClick={() => asked && void change(asked, connectAssistant, 'assistants.connected')}>
              {t('assistants.connect')}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}
