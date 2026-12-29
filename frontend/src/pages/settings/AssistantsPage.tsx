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
import { CopyEntry } from '@/components/assistants/CopyEntry';
import { WebAssistants } from '@/components/assistants/WebAssistants';
import {
  afterConnect,
  assistantError,
  commandLine,
  connectAssistant,
  disconnectAssistant,
  listAssistants,
  setWindowStays,
  windowStays,
  type Assistant,
} from '@/lib/assistants';
import { activeKonto, cloudStatus, hostedKonto, isLocalDesktop } from '@/lib/cloud';
import { isTauri } from '@/lib/platform';

export function AssistantsPage() {
  const { t } = useI18n();
  const [list, setList] = useState<Assistant[]>([]);
  const [stays, setStays] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [asked, setAsked] = useState<Assistant | null>(null);
  const hosted = hostedKonto();
  const resting = isLocalDesktop() && cloudStatus().moved ? 'assistants.moved' : null;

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
      // Long enough to read what to do next.
      toast.success(t(done), { duration: 20_000 });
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
      {hosted && <WebAssistants site={hosted} />}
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
                const { kind, installed, state, file } = assistant;
                return (
                  <div key={kind} className="flex flex-wrap items-center justify-between gap-3">
                    <div className="min-w-0 flex-1">
                      <p className="text-sm font-medium">{t(`assistants.name.${kind}`)}</p>
                      <p className="text-sm text-muted-foreground">{t(`assistants.about.${kind}`)}</p>
                      <p className="text-sm">{stateOf(assistant)}</p>
                      {state !== 'off' && file && (
                        <p className="break-all text-sm text-muted-foreground">
                          {t('assistants.file')} {file}
                        </p>
                      )}
                      {state === 'on' && !file && <CopyEntry assistant={assistant} />}
                    </div>
                    <div className="flex gap-2">
                      {busy === kind && <Loader2 className="h-5 w-5 animate-spin self-center text-muted-foreground" />}
                      {state !== 'on' && installed && !resting && (
                        <Button size="sm" disabled={busy !== null} onClick={() => setAsked(assistant)}>
                          {t(state === 'broken' ? 'assistants.reconnect' : state === 'off' ? 'assistants.connect' : 'assistants.connect_here')}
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
          {asked && (
            <div className="min-w-0 space-y-2 text-sm">
              <p>{t('assistants.books')} {activeKonto()?.name ?? t('cloud.this_computer')}</p>
              {asked.file && <p className="break-all">{t('assistants.will_change')} {asked.file}</p>}
              <p>{t('assistants.will_run')}</p>
              <code className="block break-all rounded bg-muted p-2 text-xs">{commandLine(asked.command)}</code>
            </div>
          )}
          <AlertDialogFooter>
            <AlertDialogCancel>{t('common.cancel')}</AlertDialogCancel>
            <AlertDialogAction onClick={() => asked && void change(asked.kind, connectAssistant, afterConnect(asked))}>
              {t('assistants.connect')}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}
