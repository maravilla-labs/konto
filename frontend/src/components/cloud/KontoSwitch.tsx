import type { ReactNode } from 'react';
import { Building2, Check, ChevronsUpDown, Cloud, HardDrive, Monitor } from 'lucide-react';
import {
  DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel,
  DropdownMenuSeparator, DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { useI18n } from '@/i18n';
import {
  activeKonto, cloudStatus, desktopOffer, disconnectCloud, hostedOrgs, hostedPage, switchKonto,
} from '@/lib/cloud';
import { startConnecting } from '@/lib/connect';
import { isTauri } from '@/lib/platform';

/**
 * The name of the open books, next to the logo. Where there are others to
 * switch to, it opens the list; otherwise it is just the name.
 */
export function KontoSwitch({ name }: { name: string }) {
  const { t } = useI18n();
  const konto = isTauri() ? activeKonto() : hostedPage();
  const shown = name || konto?.name || '';
  const title = (
    <span className="min-w-0 flex-1 text-left">
      <span className="block truncate text-sm font-semibold leading-tight text-sidebar-foreground">{shown}</span>
      <span className="block truncate text-[11px] leading-tight text-sidebar-foreground/60">Maravilla Konto</span>
    </span>
  );
  const hasMenu = isTauri() || hostedOrgs().length > 1 || desktopOffer() !== null;
  if (!hasMenu) return <div className="flex min-w-0 flex-1 select-none">{title}</div>;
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
        {isTauri() ? <Books t={t} /> : <Organisations t={t} />}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

type T = (key: string) => string;

function Row({ icon, name, current }: { icon: ReactNode; name: string; current: boolean }) {
  return (
    <>
      {icon}
      <span className="min-w-0 flex-1 truncate">{name}</span>
      {current && <Check className="h-4 w-4 shrink-0" />}
    </>
  );
}

/** Web version: each organisation has its own address. */
function Organisations({ t }: { t: T }) {
  const page = hostedPage();
  const orgs = hostedOrgs();
  const offer = desktopOffer();
  return (
    <>
      {orgs.length > 1 && <DropdownMenuLabel>{t('cloud.switch')}</DropdownMenuLabel>}
      {orgs.length > 1 && orgs.map((org) => (
        <DropdownMenuItem key={org.handle} asChild disabled={org.handle === page?.org}>
          <a href={`${page?.switchUrl}?org=${encodeURIComponent(org.handle)}`}>
            <Row icon={<Building2 className="h-4 w-4" />} name={org.name} current={org.handle === page?.org} />
          </a>
        </DropdownMenuItem>
      ))}
      {orgs.length > 1 && offer && <DropdownMenuSeparator />}
      {offer && (
        <>
          <DropdownMenuItem asChild>
            <a href={offer.open}><Monitor className="h-4 w-4" />{t('cloud.open_in_app')}</a>
          </DropdownMenuItem>
          <DropdownMenuItem asChild><a href={offer.download}>{t('cloud.download')}</a></DropdownMenuItem>
        </>
      )}
    </>
  );
}

/** Desktop app: the connected organisations and the books on this computer. */
function Books({ t }: { t: T }) {
  const { known, moved } = cloudStatus();
  const open = activeKonto();
  return (
    <>
      <DropdownMenuLabel>{t('cloud.switch')}</DropdownMenuLabel>
      {known.map((k) => (
        <DropdownMenuItem key={k.handle} disabled={k === open} onSelect={() => void switchKonto(k.handle)}>
          <Row icon={<Cloud className="h-4 w-4" />} name={k.name} current={k === open} />
        </DropdownMenuItem>
      ))}
      <DropdownMenuItem disabled={!open} onSelect={() => void switchKonto(null)}>
        <Row icon={<HardDrive className="h-4 w-4" />} name={t('cloud.this_computer')} current={!open} />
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
