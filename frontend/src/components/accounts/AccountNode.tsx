import { useState } from 'react';
import { Link } from 'react-router-dom';
import { ChevronDown, ChevronRight, Pencil } from 'lucide-react';
import { Badge } from '@/components/ui/badge';
import { useI18n } from '@/i18n';
import type { AccountTreeWithBalance } from '@/types/accounts';
import { showAccountNumber } from '@/lib/books';
import { amountLocale } from '@/lib/books';

const typeColors: Record<string, string> = {
  asset: 'bg-blue-100 text-blue-800',
  liability: 'bg-red-100 text-red-800',
  equity: 'bg-purple-100 text-purple-800',
  revenue: 'bg-green-100 text-green-800',
  expense: 'bg-orange-100 text-orange-800',
};

function formatBalance(balance: string): string {
  const num = parseFloat(balance);
  if (isNaN(num)) return '0.00';
  return num.toLocaleString(amountLocale(), { minimumFractionDigits: 2, maximumFractionDigits: 2 });
}

/** An account with its balance, and the accounts below it. */
export function AccountNode({
  account,
  level,
  onEdit,
  search,
  forceExpand,
}: {
  account: AccountTreeWithBalance;
  level: number;
  onEdit: (a: AccountTreeWithBalance) => void;
  search: string;
  forceExpand: boolean | null;
}) {
  const { t } = useI18n();
  const [expanded, setExpanded] = useState(level < 1);
  const hasChildren = account.children.length > 0;
  const isExpanded = forceExpand !== null ? forceExpand : (search ? true : expanded);
  const bal = parseFloat(account.balance) || 0;

  return (
    <div>
      <div
        className="group flex items-center gap-2 rounded-md px-2 py-1.5 hover:bg-muted"
        style={{ paddingLeft: `${level * 20 + 8}px` }}
      >
        {hasChildren ? (
          <button onClick={() => setExpanded(!expanded)} className="p-0.5">
            {isExpanded ? (
              <ChevronDown className="h-4 w-4 text-muted-foreground" />
            ) : (
              <ChevronRight className="h-4 w-4 text-muted-foreground" />
            )}
          </button>
        ) : (
          <span className="w-5" />
        )}
        <Link
          to={`/reports/account-ledger?account_id=${account.id}`}
          className="font-mono text-sm text-muted-foreground hover:text-primary hover:underline"
        >
          {showAccountNumber(account.number)}
        </Link>
        <div className="min-w-0 flex-1">
          <Link
            to={`/reports/account-ledger?account_id=${account.id}`}
            className="text-sm font-medium hover:text-primary hover:underline"
          >
            {account.name}
          </Link>
        </div>
        <span
          className={`mr-2 font-mono text-sm tabular-nums ${bal < 0 ? 'text-red-600' : 'text-foreground'}`}
        >
          {formatBalance(account.balance)}
        </span>
        <Badge
          variant="secondary"
          className={`text-xs ${typeColors[account.account_type] ?? ''}`}
        >
          {t(`accounts.type_${account.account_type}`)}
        </Badge>
        <button
          onClick={() => onEdit(account)}
          className="ml-1 opacity-0 group-hover:opacity-100 transition-opacity"
        >
          <Pencil className="h-3.5 w-3.5 text-muted-foreground hover:text-foreground" />
        </button>
      </div>
      {isExpanded && hasChildren && (
        <div>
          {account.children.map((child) => (
            <AccountNode
              key={child.id}
              account={child}
              level={level + 1}
              onEdit={onEdit}
              search={search}
              forceExpand={forceExpand}
            />
          ))}
        </div>
      )}
    </div>
  );
}
