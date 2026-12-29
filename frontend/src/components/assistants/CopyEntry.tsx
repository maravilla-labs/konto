import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { useI18n } from '@/i18n';
import { commandLine, type Assistant } from '@/lib/assistants';

/** For assistants Konto does not know: what to put into their settings. */
export function CopyEntry({ assistant: { snippet, command } }: { assistant: Assistant }) {
  const { t } = useI18n();
  const copy = (text: string) =>
    void navigator.clipboard.writeText(text).then(
      () => toast.success(t('assistants.copied')),
      // The entry is on screen and can be selected.
      () => undefined,
    );
  return (
    <div className="mt-2 space-y-2">
      <pre className="overflow-x-auto rounded bg-muted p-2 text-xs select-text">{snippet}</pre>
      <div className="flex flex-wrap gap-2">
        <Button size="sm" variant="outline" onClick={() => copy(snippet)}>{t('assistants.copy_entry')}</Button>
        <Button size="sm" variant="outline" onClick={() => copy(commandLine(command))}>{t('assistants.copy_command')}</Button>
      </div>
    </div>
  );
}
