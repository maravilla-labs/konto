import { Label } from '@/components/ui/label';
import {
  Select, SelectContent, SelectItem, SelectTrigger, SelectValue,
} from '@/components/ui/select';
import { useRoles } from '@/hooks/useApi';
import { useI18n } from '@/i18n';

/** The role with a sentence on what it allows. */
export function RoleSelect({ value, onChange }: { value: string; onChange: (id: string) => void }) {
  const { t } = useI18n();
  const { data: roles } = useRoles();
  const chosen = roles?.find((r) => r.id === value);
  return (
    <div className="space-y-1">
      <Label htmlFor="user-role">{t('users.role')}</Label>
      <Select value={value} onValueChange={onChange}>
        <SelectTrigger id="user-role"><SelectValue /></SelectTrigger>
        <SelectContent>
          {(roles ?? []).map((r) => (
            <SelectItem key={r.id} value={r.id}>{t(`roles.${r.name}`, r.name)}</SelectItem>
          ))}
        </SelectContent>
      </Select>
      {chosen && <p className="text-xs text-muted-foreground">{t(`roles.${chosen.name}_text`, '')}</p>}
    </div>
  );
}
