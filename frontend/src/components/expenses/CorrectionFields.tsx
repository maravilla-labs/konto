import { Button } from '@/components/ui/button';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { useI18n } from '@/i18n';

const NONE = 'none';

export function Choice({ label, value, onChange, options, none }: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  options: [string, string][];
  none?: boolean;
}) {
  return (
    <div>
      <Label>{label}</Label>
      <Select value={value || NONE} onValueChange={(v) => onChange(v === NONE ? '' : v)}>
        <SelectTrigger><SelectValue /></SelectTrigger>
        <SelectContent>
          {none && <SelectItem value={NONE}>—</SelectItem>}
          {options.map(([id, name]) => <SelectItem key={id} value={id}>{name}</SelectItem>)}
        </SelectContent>
      </Select>
    </div>
  );
}

export function YesNo({ question, value, onChange }: {
  question: string;
  value: boolean | undefined;
  onChange: (value: boolean) => void;
}) {
  const { t } = useI18n();
  return (
    <div className="flex flex-wrap items-center gap-2 text-sm">
      <span className="font-medium">{question}</span>
      <span className="flex gap-2">
        <Button size="sm" variant={value === true ? 'default' : 'outline'} onClick={() => onChange(true)}>
          {t('correct.yes')}
        </Button>
        <Button size="sm" variant={value === false ? 'default' : 'outline'} onClick={() => onChange(false)}>
          {t('correct.no')}
        </Button>
      </span>
    </div>
  );
}
