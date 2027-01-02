import { useState, useMemo } from 'react';
import { useAccountTreeWithBalances } from '@/hooks/useApi';
import { CreateAccountDialog, EditAccountDialog } from '@/components/accounts/AccountDialogs';
import { AccountNode } from '@/components/accounts/AccountNode';
import { Card, CardContent } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { Skeleton } from '@/components/ui/skeleton';
import { StickyToolbar, type ToolbarAction } from '@/components/ui/sticky-toolbar';
import { Badge } from '@/components/ui/badge';
import {
  ChevronRight,
  ChevronDown,
  Plus,
  Search,
} from 'lucide-react';
import type { AccountTreeWithBalance } from '@/types/accounts';
import { useI18n } from '@/i18n';
import { showAccountNumber } from '@/lib/books';
import { amountLocale } from '@/lib/books';

const classConfig: { key: string; label: string; types: string[]; color: string }[] = [
  { key: '1', label: 'accounts.type_asset', types: ['asset'], color: 'text-blue-700 bg-blue-50 border-blue-200' },
  { key: '2', label: 'accounts.liabilities_equity', types: ['liability', 'equity'], color: 'text-red-700 bg-red-50 border-red-200' },
  { key: '3', label: 'accounts.type_revenue', types: ['revenue'], color: 'text-green-700 bg-green-50 border-green-200' },
  { key: '4-9', label: 'accounts.type_expense', types: ['expense'], color: 'text-orange-700 bg-orange-50 border-orange-200' },
];

function matchesSearch(account: AccountTreeWithBalance, term: string): boolean {
  const lower = term.toLowerCase();
  if (showAccountNumber(account.number).includes(term)) return true;
  if (account.name.toLowerCase().includes(lower)) return true;
  return account.children.some((c) => matchesSearch(c, term));
}

function countAccounts(nodes: AccountTreeWithBalance[]): number {
  let count = 0;
  for (const n of nodes) {
    count += 1 + countAccounts(n.children);
  }
  return count;
}

function sumBalances(nodes: AccountTreeWithBalance[]): number {
  let total = 0;
  for (const n of nodes) {
    total += parseFloat(n.balance) || 0;
    total += sumBalances(n.children);
  }
  return total;
}

export function AccountsPage() {
  const { data: tree, isLoading } = useAccountTreeWithBalances();
  const [createOpen, setCreateOpen] = useState(false);
  const [editing, setEditing] = useState<AccountTreeWithBalance | null>(null);
  const [search, setSearch] = useState('');
  const [allExpanded, _setAllExpanded] = useState(true);
  const [expandKey, _setExpandKey] = useState(0);
  const [collapsedGroups, setCollapsedGroups] = useState<Set<string>>(new Set());

  const grouped = useMemo(() => {
    if (!tree) return [];
    return classConfig.map((cls) => {
      const accounts = tree.filter((a) => cls.types.includes(a.account_type));
      const filtered = search
        ? accounts.filter((a) => matchesSearch(a, search))
        : accounts;
      const total = sumBalances(filtered);
      return { ...cls, accounts: filtered, total };
    }).filter((g) => g.accounts.length > 0);
  }, [tree, search]);

  const totalAccounts = useMemo(() => (tree ? countAccounts(tree) : 0), [tree]);

  const { t } = useI18n();

  const toolbarActions: ToolbarAction[] = [
    {
      icon: <Plus className="h-4 w-4" />,
      label: t('accounts.add_account', 'Add Account'),
      onClick: () => setCreateOpen(true),
      primary: true,
      writes: true,
    },
  ];

  return (
    <div className="space-y-4">
      <StickyToolbar actions={toolbarActions}>
        <Badge variant="secondary">{totalAccounts} {t('accounts.accounts', 'accounts')}</Badge>
        <div className="relative flex-1 min-w-[120px] max-w-xs">
          <Search className="absolute left-2.5 top-2 h-4 w-4 text-muted-foreground" />
          <Input
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder={t('accounts.search_placeholder', 'Search...')}
            className="pl-9 h-8 text-sm"
          />
        </div>
      </StickyToolbar>

      {createOpen && <CreateAccountDialog onClose={() => setCreateOpen(false)} />}
      {editing && <EditAccountDialog account={editing} onClose={() => setEditing(null)} />}

      {isLoading ? (
        <div className="space-y-2">
          {Array.from({ length: 5 }).map((_, i) => (
            <Skeleton key={i} className="h-8 w-full" />
          ))}
        </div>
      ) : grouped.length > 0 ? (
        <div className="space-y-4">
          {grouped.map((group) => {
            const isGroupCollapsed = collapsedGroups.has(group.key);
            return (
              <Card key={group.key} className="gap-0 py-0">
                <button
                  onClick={() =>
                    setCollapsedGroups((prev) => {
                      const next = new Set(prev);
                      if (next.has(group.key)) next.delete(group.key);
                      else next.add(group.key);
                      return next;
                    })
                  }
                  className={`flex w-full items-center justify-between border-b px-4 py-2.5 transition-colors ${group.color}`}
                >
                  <div className="flex items-center gap-1.5">
                    {isGroupCollapsed ? (
                      <ChevronRight className="h-4 w-4" />
                    ) : (
                      <ChevronDown className="h-4 w-4" />
                    )}
                    <span className="text-sm font-semibold">{t(group.label)}</span>
                  </div>
                  <span className="font-mono text-sm tabular-nums">
                    {group.total.toLocaleString(amountLocale(), {
                      minimumFractionDigits: 2,
                      maximumFractionDigits: 2,
                    })}
                  </span>
                </button>
                {!isGroupCollapsed && (
                  <CardContent className="px-2 py-2">
                    <div className="space-y-0.5">
                      {group.accounts.map((account) => (
                        <AccountNode
                          key={`${account.id}-${expandKey}`}
                          account={account}
                          level={0}
                          onEdit={setEditing}
                          search={search}
                          forceExpand={search ? true : allExpanded}
                        />
                      ))}
                    </div>
                  </CardContent>
                )}
              </Card>
            );
          })}
        </div>
      ) : (
        <Card>
          <CardContent className="py-8 text-center text-sm text-muted-foreground">
            {t(search ? 'accounts.no_match' : 'accounts.empty')}
          </CardContent>
        </Card>
      )}
    </div>
  );
}
