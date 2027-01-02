import { useEffect, useId, useMemo, useRef, useState } from 'react';
import { Check, ChevronsUpDown } from 'lucide-react';
import { Input } from '@/components/ui/input';
import { Popover, PopoverAnchor, PopoverContent } from '@/components/ui/popover';
import { useAllAccounts } from '@/hooks/useAllAccounts';
import { searchAccounts } from '@/lib/account-search';
import { showAccountNumber } from '@/lib/books';
import { cn } from '@/lib/utils';
import { useI18n } from '@/i18n';

export interface PickableAccount {
  id: string;
  number: number;
  name: string;
  account_type?: string;
  account_class?: string;
  is_active?: boolean;
}

interface Props {
  value: string;
  onChange: (accountId: string) => void;
  /** Which accounts are offered. The chosen one is always named. */
  filter?: (account: PickableAccount) => boolean;
  /** Instead of all accounts of the chart. */
  accounts?: PickableAccount[];
  /** A first entry that stands for no account, such as "None" or "All accounts". */
  emptyLabel?: string;
  placeholder?: string;
  className?: string;
  id?: string;
  'aria-label'?: string;
  autoFocus?: boolean;
}

const label = (a: PickableAccount) => `${showAccountNumber(a.number)} ${a.name}`;

/** The one way to choose an account: type a part of its number or name. */
export function AccountPicker({
  value, onChange, filter, accounts: given, emptyLabel, placeholder, className, id, autoFocus,
  'aria-label': ariaLabel,
}: Props) {
  const { t } = useI18n();
  const all = useAllAccounts();
  const accounts: PickableAccount[] = useMemo(() => given ?? all.data ?? [], [given, all.data]);
  const [open, setOpen] = useState(false);
  /** What was typed; null while the chosen account is shown. */
  const [query, setQuery] = useState<string | null>(null);
  const [active, setActive] = useState(0);
  /** Whether the highlight was moved by hand, so that Tab may take it. */
  const moved = useRef(false);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const listId = useId();

  const selected = accounts.find((a) => a.id === value);
  const options = useMemo(() => {
    const offered = filter ? accounts.filter(filter) : accounts;
    const found: (PickableAccount | null)[] = searchAccounts(offered, query ?? '', showAccountNumber);
    return emptyLabel && !query ? [null, ...found] : found;
  }, [accounts, filter, query, emptyLabel]);

  useEffect(() => {
    if (open) list.current?.children[active]?.scrollIntoView({ block: 'nearest' });
  }, [open, active]);

  function show() {
    if (open) return;
    moved.current = false;
    setActive(Math.max(0, options.findIndex((a) => (a?.id ?? '') === value)));
    setOpen(true);
  }

  function close() {
    setOpen(false);
    setQuery(null);
  }

  function choose(account: PickableAccount | null) {
    onChange(account?.id ?? '');
    close();
  }

  function onKeyDown(e: React.KeyboardEvent) {
    if (e.nativeEvent.isComposing) return;
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      if (!open) return show();
      moved.current = true;
      const step = e.key === 'ArrowDown' ? 1 : -1;
      setActive((i) => Math.min(Math.max(i + step, 0), options.length - 1));
    } else if (e.key === 'Enter' && open) {
      e.preventDefault();
      if (options[active] !== undefined) choose(options[active]);
    } else if (e.key === 'Escape' && open) {
      e.preventDefault();
      e.stopPropagation();
      close();
    } else if (e.key === 'Tab' && open) {
      // Leaving keeps what was searched for or picked with the arrows, else the choice stays.
      if ((query || moved.current) && options[active] !== undefined) choose(options[active]);
      else close();
    }
  }

  return (
    <Popover open={open} onOpenChange={(next) => !next && close()}>
      <PopoverAnchor asChild>
        <div className="relative w-full">
          <Input
            ref={input}
            id={id}
            role="combobox"
            aria-label={ariaLabel ?? (id ? undefined : placeholder ?? t('account_picker.label'))}
            aria-expanded={open}
            aria-controls={open ? listId : undefined}
            aria-autocomplete="list"
            aria-activedescendant={open && options.length ? `${listId}-${active}` : undefined}
            autoComplete="off"
            autoCorrect="off"
            spellCheck={false}
            autoFocus={autoFocus}
            placeholder={placeholder ?? t('account_picker.placeholder')}
            className={cn('pr-7', className)}
            value={query ?? (selected ? label(selected) : value ? '' : emptyLabel ?? '')}
            onFocus={(e) => e.target.select()}
            onClick={(e) => { e.currentTarget.select(); show(); }}
            onChange={(e) => { setQuery(e.target.value); setActive(0); setOpen(true); }}
            onKeyDown={onKeyDown}
          />
          <ChevronsUpDown aria-hidden className="pointer-events-none absolute right-2 top-1/2 h-3.5 w-3.5 -translate-y-1/2 opacity-50" />
        </div>
      </PopoverAnchor>
      <PopoverContent
        align="start"
        collisionPadding={8}
        className="w-[max(var(--radix-popover-trigger-width),min(24rem,calc(100vw-1rem)))] p-1"
        onOpenAutoFocus={(e) => e.preventDefault()}
        onCloseAutoFocus={(e) => e.preventDefault()}
        onInteractOutside={(e) => { if (e.target === input.current) e.preventDefault(); }}
        // Inside a dialog the page's scroll lock would otherwise stop the list from scrolling.
        onWheel={(e) => e.stopPropagation()}
        onTouchMove={(e) => e.stopPropagation()}
      >
        <ul ref={list} id={listId} role="listbox" className="max-h-[min(16rem,40vh)] overflow-y-auto">
          {options.map((account, i) => (
            <li
              key={account?.id ?? ''}
              id={`${listId}-${i}`}
              role="option"
              aria-selected={i === active}
              className={cn('flex cursor-pointer items-start gap-2 rounded-sm px-2 py-2 text-sm sm:py-1.5', i === active && 'bg-accent text-accent-foreground')}
              onMouseDown={(e) => e.preventDefault()}
              onMouseMove={() => setActive(i)}
              onClick={() => choose(account)}
            >
              {account ? (
                <>
                  <span className="shrink-0 font-mono tabular-nums text-muted-foreground">{showAccountNumber(account.number)}</span>
                  <span className="min-w-0 flex-1 break-words">
                    {account.name}
                    {account.is_active === false && <span className="text-xs text-muted-foreground"> ({t('account_picker.inactive')})</span>}
                  </span>
                </>
              ) : (
                <span className="flex-1 text-muted-foreground">{emptyLabel}</span>
              )}
              {(account?.id ?? '') === value && <Check aria-hidden className="mt-0.5 h-4 w-4 shrink-0" />}
            </li>
          ))}
        </ul>
        {options.length === 0 && (
          <p role="status" className="px-2 py-3 text-center text-sm text-muted-foreground">{t('account_picker.none_found')}</p>
        )}
      </PopoverContent>
    </Popover>
  );
}
