import type { ReactNode } from 'react';
import { Check, ChevronsUpDown, Cloud, HardDrive } from 'lucide-react';
import {
  DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel,
  DropdownMenuSeparator, DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { host } from '@/host';
import { useI18n } from '@/i18n';
import {
  activeKonto, cloudStatus, disconnectCloud, hostedKonto, switchKonto,
} from '@/lib/cloud';
import { startConnecting } from '@/lib/connect';
import { isTauri } from '@/lib/platform';

/**
 * The name of the open books, next to the logo. Where there are others to
 * switch to, it opens the list; otherwise it is just the name.
 */
export function KontoSwitch({ name }: { name: string }) {
  const { t } = useI18n();
  const konto = hostedKonto();
  const shown = name || konto?.name || '';
  const title = (
    <span className="min-w-0 flex-1 text-left">
      <span className="block truncate text-sm font-semibold leading-tight text-sidebar-foreground">{shown}</span>
      <span className="block truncate text-[11px] leading-tight text-sidebar-foreground/60">Maravilla Konto</span>
    </span>
  );
  const Menu = isTauri() ? Books : host.SwitchMenu;
  if (!Menu) return <div className="flex min-w-0 flex-1 select-none">{title}</div>;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        aria-label={`${shown}: ${t('cloud.switch')}`}
        className="-my-1 flex min-w-0 flex-1 select-none items-center gap-1 rounded-md px-1.5 py-1 outline-none hover:bg-sidebar-accent focus-visible:ring-2 focus-visible:ring-sidebar-ring"
      >
        {title}
        <ChevronsUpDown className="h-4 w-4 shrink-0 text-sidebar-foreground/60" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="w-72">
        <Menu />
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** One of the books; the current one is ticked. */
export function KontoRow({ icon, name, current }: { icon: ReactNode; name: string; current: boolean }) {
  return (
    <>
      {icon}
      <span className="min-w-0 flex-1 truncate">{name}</span>
      {current && <Check className="h-4 w-4 shrink-0" />}
    </>
  );
}

/** Desktop app: the connected organisations and the books on this computer. */
function Books() {
  const { t } = useI18n();
  const { known, moved } = cloudStatus();
  const open = activeKonto();
  return (
    <>
      <DropdownMenuLabel>{t('cloud.switch')}</DropdownMenuLabel>
      {known.map((k) => (
        <DropdownMenuItem key={k.handle} disabled={k === open} onSelect={() => void switchKonto(k.handle)}>
          <KontoRow icon={<Cloud className="h-4 w-4" />} name={k.name} current={k === open} />
        </DropdownMenuItem>
      ))}
      <DropdownMenuItem disabled={!open} onSelect={() => void switchKonto(null)}>
        <KontoRow icon={<HardDrive className="h-4 w-4" />} name={t('cloud.this_computer')} current={!open} />
      </DropdownMenuItem>
      <DropdownMenuSeparator />
      {!open && known.length > 0 && !moved && (
        <DropdownMenuItem onSelect={() => void startConnecting()}>{t('copy.start')}</DropdownMenuItem>
      )}
      <DropdownMenuItem onSelect={() => void startConnecting()}>
        {t(known.length > 0 ? 'cloud.connect_other' : 'cloud.connect')}
      </DropdownMenuItem>
      {open && (
        <DropdownMenuItem onSelect={() => void disconnectCloud(open.handle)}>{t('cloud.disconnect')}</DropdownMenuItem>
      )}
    </>
  );
}
