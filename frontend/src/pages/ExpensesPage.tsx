import { useCurrencyCode } from '@/hooks/useCurrencyCode';
import { EInvoiceImportButton } from '@/components/expenses/EInvoiceImportButton';
import { useState, useMemo } from 'react';
import { Link, useNavigate } from 'react-router-dom';
import { useExpenses, useExpenseCategories, useContacts } from '@/hooks/useApi';
import { Card, CardContent } from '@/components/ui/card';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Skeleton } from '@/components/ui/skeleton';
import { Badge } from '@/components/ui/badge';
import { Pagination } from '@/components/ui/pagination';
import { StickyToolbar, type ToolbarAction, type ToolbarOverflowItem } from '@/components/ui/sticky-toolbar';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select';
import {
  Table, TableBody, TableCell, TableHead, TableHeader, TableRow,
} from '@/components/ui/table';
import { Plus, Search, Download, FileOutput, BookOpen } from 'lucide-react';
import { formatAmount } from '@/lib/format';
import { downloadCsv } from '@/lib/export';
import { useI18n } from '@/i18n';
import { useAccess } from '@/hooks/useAccess';
import type { Contact } from '@/types/contacts';
import { VatCheckPanel } from '@/components/expenses/VatCheckPanel';
import { translate } from '@/i18n/translate';

const statusTabs: { label: string; value: string | undefined }[] = [
  { get label() { return translate('x.all'); }, value: undefined },
  { get label() { return translate('x.pending'); }, value: 'pending' },
  { get label() { return translate('x.approved'); }, value: 'approved' },
  { get label() { return translate('x.paid'); }, value: 'paid' },
  { get label() { return translate('x.cancelled'); }, value: 'cancelled' },
];

const typeTabs: { label: string; value: string | undefined }[] = [
  { get label() { return translate('x.all_types'); }, value: undefined },
  { get label() { return translate('x.vendor_bills'); }, value: 'single' },
  { get label() { return translate('x.expense_reports'); }, value: 'report' },
];

const statusVariant: Record<string, 'default' | 'secondary' | 'destructive' | 'outline'> = {
  pending: 'secondary',
  approved: 'default',
  paid: 'outline',
  cancelled: 'destructive',
};

export function ExpensesPage() {
  const { code: currencyCode } = useCurrencyCode();
  const { t } = useI18n();
  const navigate = useNavigate();
  const { canKeepBooks } = useAccess();
  const [search, setSearch] = useState('');
  const [statusFilter, setStatusFilter] = useState<string | undefined>();
  const [typeFilter, setTypeFilter] = useState<string | undefined>();
  const [categoryFilter, setCategoryFilter] = useState<string | undefined>();
  const [page, setPage] = useState(1);

  const { data, isLoading } = useExpenses({
    search: search || undefined,
    status: statusFilter,
    category_id: categoryFilter,
    page,
  });

  const { data: categories } = useExpenseCategories();
  const contacts = useContacts({ per_page: 500 });
  const allExpenses = data?.data ?? [];
  const expenses = typeFilter
    ? allExpenses.filter((e) => e.expense_type === typeFilter)
    : allExpenses;

  const categoryMap = useMemo(() => {
    return new Map((categories ?? []).map((c) => [c.id, c.name]));
  }, [categories]);

  const contactMap = useMemo(() => {
    const list: Contact[] = contacts.data?.data ?? [];
    return new Map(
      list.map((c) => [c.id, c.name2 ? `${c.name1} (${c.name2})` : c.name1]),
    );
  }, [contacts.data]);

  const actions: ToolbarAction[] = [
    {
      icon: <Plus className="h-4 w-4" />,
      label: t('expenses.new_expense', 'New Expense'),
      onClick: () => navigate('/expenses/new'),
      primary: true,
      writes: true,
    },
    {
      icon: <FileOutput className="h-4 w-4" />,
      label: t('expense_payments.title', 'Pay expenses'),
      onClick: () => navigate('/expenses/payments'),
    },
  ];

  const overflow: ToolbarOverflowItem[] = [
    ...(canKeepBooks
      ? [{
          icon: <BookOpen className="h-4 w-4" />,
          label: t('books.title'),
          onClick: () => navigate('/expenses/from-books'),
        }]
      : []),
    {
      icon: <Download className="h-4 w-4" />,
      label: t('invoices.export_csv', 'Export CSV'),
      onClick: () => downloadCsv('/expenses'),
    },
  ];

  return (
    <div className="space-y-4">
      <StickyToolbar actions={actions} overflow={overflow}>
        <EInvoiceImportButton />
        <Badge variant="secondary">
          {t('expenses.subtitle', 'Manage supplier bills and expenses')}
        </Badge>
      </StickyToolbar>

      <VatCheckPanel />

      <div className="flex flex-wrap items-center gap-4">
        <div className="flex flex-wrap gap-1">
          {typeTabs.map((tab) => (
            <Button
              key={tab.label}
              variant={typeFilter === tab.value ? 'default' : 'outline'}
              size="sm"
              onClick={() => { setTypeFilter(tab.value); setPage(1); }}
            >
              {tab.label}
            </Button>
          ))}
        </div>
        <div className="h-5 w-px bg-border" />
        <div className="flex flex-wrap gap-1">
          {statusTabs.map((tab) => (
            <Button
              key={tab.label}
              variant={statusFilter === tab.value ? 'default' : 'outline'}
              size="sm"
              onClick={() => { setStatusFilter(tab.value); setPage(1); }}
            >
              {tab.label}
            </Button>
          ))}
        </div>
      </div>

      <div className="flex gap-2">
        <div className="relative flex-1">
          <Search className="absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground" />
          <Input
            placeholder={t('x.search_expenses')}
            value={search}
            onChange={(e) => { setSearch(e.target.value); setPage(1); }}
            className="pl-9"
          />
        </div>
        <Select
          value={categoryFilter ?? '__all__'}
          onValueChange={(v) => { setCategoryFilter(v === '__all__' ? undefined : v); setPage(1); }}
        >
          <SelectTrigger className="w-48">
            <SelectValue placeholder={t('x.all_categories')} />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="__all__">{t('x.all_categories')}</SelectItem>
            {(categories ?? []).map((c) => (
              <SelectItem key={c.id} value={c.id}>{c.name}</SelectItem>
            ))}
          </SelectContent>
        </Select>
      </div>

      <Card>
        <CardContent className="p-0">
          {isLoading ? (
            <div className="space-y-2 p-4">
              {Array.from({ length: 5 }).map((_, i) => (
                <Skeleton key={i} className="h-10 w-full" />
              ))}
            </div>
          ) : expenses.length > 0 ? (
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>{t('x.number')}</TableHead>
                  <TableHead className="hidden sm:table-cell">{t('x.type')}</TableHead>
                  <TableHead>{t('x.contact')}</TableHead>
                  <TableHead className="hidden sm:table-cell">{t('x.category')}</TableHead>
                  <TableHead>{t('x.description')}</TableHead>
                  <TableHead className="hidden md:table-cell">{t('x.date')}</TableHead>
                  <TableHead className="text-right">{t('x.total')}</TableHead>
                  <TableHead>{t('x.status')}</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {expenses.map((exp) => (
                  <TableRow key={exp.id}>
                    <TableCell>
                      <Link
                        to={`/expenses/${exp.id}`}
                        className="font-mono text-sm font-medium text-primary hover:underline"
                      >
                        {exp.expense_number ?? '—'}
                      </Link>
                    </TableCell>
                    <TableCell className="hidden sm:table-cell">
                      <Badge variant="outline" className="text-xs">
                        {exp.expense_type === 'report' ? t('x.report') : t('x.bill')}
                      </Badge>
                    </TableCell>
                    <TableCell className="text-sm">
                      {exp.contact_id ? (contactMap.get(exp.contact_id) || '—') : '—'}
                    </TableCell>
                    <TableCell className="hidden sm:table-cell text-sm text-muted-foreground">
                      {exp.category_id ? (categoryMap.get(exp.category_id) || '—') : '—'}
                    </TableCell>
                    <TableCell className="max-w-[200px] truncate text-sm">
                      {exp.description}
                    </TableCell>
                    <TableCell className="hidden md:table-cell font-mono text-sm">
                      {exp.expense_date}
                    </TableCell>
                    <TableCell className="text-right font-mono text-sm font-medium">
                      {currencyCode(exp.currency_id)} {formatAmount(exp.total)}
                    </TableCell>
                    <TableCell>
                      <Badge variant={statusVariant[exp.status] ?? 'outline'}>
                        {translate(`status.${exp.status}`)}
                      </Badge>
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          ) : (
            <div className="py-8 text-center text-sm text-muted-foreground">
              {t('x.no_expenses_found_create_your_first_expe')}
              {canKeepBooks && (
                <div className="mt-3">
                  <Button variant="outline" size="sm" onClick={() => navigate('/expenses/from-books')}>
                    {t('books.title')}
                  </Button>
                </div>
              )}
            </div>
          )}
        </CardContent>
      </Card>

      {data && (
        <Pagination
          page={page}
          totalPages={data.total_pages}
          onPageChange={setPage}
        />
      )}
    </div>
  );
}
