import { useState } from 'react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Card, CardContent } from '@/components/ui/card';
import { useI18n } from '@/i18n';
import { CHATGPT_LINK, claudeLink, mcpAddress } from '@/lib/webAssistants';

/** ChatGPT, Claude and others in the browser and on the phone, for a hosted Konto. */
export function WebAssistants({ site }: { site: { name: string; url: string } }) {
  const { t } = useI18n();
  const [steps, setSteps] = useState(false);
  const address = mcpAddress(site);
  const copy = () =>
    void navigator.clipboard.writeText(address).then(
      () => toast.success(t('assistants.web.copied')),
      // The address is on screen and can be selected.
      () => undefined,
    );
  return (
    <Card>
      <CardContent className="space-y-4">
        <div>
          <h3 className="text-sm font-medium">{t('assistants.web.title')}</h3>
          <p className="text-sm text-muted-foreground">{t('assistants.web.text')}</p>
        </div>
        <div className="flex flex-wrap gap-2">
          <Button size="sm" asChild>
            <a href={CHATGPT_LINK} target="_blank" rel="noopener noreferrer" onClick={() => { copy(); setSteps(true); }}>
              {t('assistants.web.chatgpt')}
            </a>
          </Button>
          <Button size="sm" asChild>
            <a href={claudeLink(address)} target="_blank" rel="noopener noreferrer">{t('assistants.web.claude')}</a>
          </Button>
        </div>
        {steps && (
          <ol className="list-decimal space-y-1 pl-5 text-sm">
            {[1, 2, 3, 4].map((step) => <li key={step}>{t(`assistants.web.step${step}`)}</li>)}
          </ol>
        )}
        <div className="space-y-2">
          <p className="text-sm">{t('assistants.web.address')}</p>
          <div className="flex flex-wrap items-center gap-2">
            <code className="min-w-0 break-all rounded bg-muted p-2 text-xs select-text">{address}</code>
            <Button size="sm" variant="outline" onClick={copy}>{t('assistants.web.copy')}</Button>
          </div>
        </div>
        <p className="text-sm text-muted-foreground">{t('assistants.web.how')}</p>
      </CardContent>
    </Card>
  );
}
