import { useState } from 'react';
import { Check, Copy } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { useI18n } from '@/i18n';
import { copyToClipboard } from '@/lib/native';

/** A text to pass on, complete on every screen, with a button to copy it. */
export function CopyField({ text, label }: { text: string; label: string }) {
  const { t } = useI18n();
  const [copied, setCopied] = useState(false);

  async function copy() {
    try {
      await copyToClipboard(text);
      setCopied(true);
    } catch {
      toast.error(t('api.copy_failed'));
    }
  }

  return (
    <div className="flex min-w-0 flex-col gap-2 sm:flex-row sm:items-center">
      <code aria-label={label} className="min-w-0 flex-1 break-all rounded-md bg-muted px-3 py-2 text-sm select-text">
        {text}
      </code>
      <Button type="button" variant="outline" size="sm" className="shrink-0 self-start sm:self-auto" onClick={() => void copy()}>
        {copied ? <Check className="mr-1 h-4 w-4" /> : <Copy className="mr-1 h-4 w-4" />}
        <span aria-live="polite">{t(copied ? 'api.copied' : 'api.copy')}</span>
      </Button>
    </div>
  );
}
