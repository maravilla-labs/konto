import { failureText } from '@/api/client';
import { useState } from 'react';
import { Card, CardContent } from '@/components/ui/card';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Badge } from '@/components/ui/badge';
import { Skeleton } from '@/components/ui/skeleton';
import {
  Dialog, DialogContent, DialogHeader, DialogTitle,
} from '@/components/ui/dialog';
import {
  Table, TableBody, TableCell, TableHead, TableHeader, TableRow,
} from '@/components/ui/table';
import {
  Select, SelectContent, SelectItem, SelectTrigger, SelectValue,
} from '@/components/ui/select';
import { useCurrencies, useCreateCurrency, useUpdateCurrency } from '@/hooks/useApi';
import { useBankAccounts } from '@/hooks/useSettingsApi';
import { toast } from 'sonner';
import { Plus, Pencil } from 'lucide-react';
import { useI18n } from '@/i18n';
import { StickyToolbar, type ToolbarAction } from '@/components/ui/sticky-toolbar';
import type { Currency } from '@/types/currency';

export function CurrenciesPage() {
  const { t } = useI18n();
  const { data: currencies, isLoading } = useCurrencies();
  const { data: bankAccounts } = useBankAccounts();
  const createCurrency = useCreateCurrency();
  const updateCurrency = useUpdateCurrency();

  const [createOpen, setCreateOpen] = useState(false);
  const [createForm, setCreateForm] = useState({ code: '', name: '', symbol: '' });

  const [editCur, setEditCur] = useState<Currency | null>(null);
  const [editForm, setEditForm] = useState({ code: '', name: '', symbol: '' });

  function openEdit(c: Currency) {
    setEditCur(c);
    setEditForm({ code: c.code, name: c.name, symbol: c.symbol });
  }

  function handleCreate() {
    createCurrency.mutate(createForm, {
      onSuccess: () => { toast.success(t('x.currency_created')); setCreateOpen(false); setCreateForm({ code: '', name: '', symbol: '' }); },
      onError: (err) => toast.error(failureText(err, t('x.failed_to_create_currency'))),
    });
  }

  function handleUpdate() {
    if (!editCur) return;
    updateCurrency.mutate(
      { id: editCur.id, data: editForm },
      {
        onSuccess: () => { toast.success(t('x.currency_updated')); setEditCur(null); },
        onError: (err) => toast.error(failureText(err, t('x.failed_to_update'))),
      },
    );
  }

  function handleSetDefaultBankAccount(c: Currency, bankAccountId: string | null) {
    updateCurrency.mutate(
      { id: c.id, data: { code: c.code, name: c.name, symbol: c.symbol, default_bank_account_id: bankAccountId } },
      {
        onSuccess: () => toast.success(t('currencies.default_account_updated', 'Default bank account updated')),
        onError: (err) => toast.error(failureText(err, t('currencies.default_account_failed', 'Failed to update default bank account'))),
      },
    );
  }

  const list = currencies ?? [];
  const accounts = bankAccounts ?? [];

  return (
    <div className="space-y-4">
      <StickyToolbar
        actions={[
          { icon: <Plus className="h-4 w-4" />, label: t('currencies.add', 'Add Currency'), onClick: () => setCreateOpen(true), primary: true, writes: true },
        ] satisfies ToolbarAction[]}
      >
        <Badge variant="secondary">{list.length} {t('currencies.title', 'Currencies')}</Badge>
      </StickyToolbar>

      <Card>
        <CardContent className="p-0">
          {isLoading ? (
            <div className="space-y-2 p-4">
              {Array.from({ length: 3 }).map((_, i) => <Skeleton key={i} className="h-10 w-full" />)}
            </div>
          ) : list.length > 0 ? (
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>{t('x.code')}</TableHead>
                  <TableHead>{t('x.name')}</TableHead>
                  <TableHead>{t('x.symbol')}</TableHead>
                  <TableHead>{t('currencies.default_account', 'Default bank account')}</TableHead>
                  <TableHead>{t('x.primary')}</TableHead>
                  <TableHead className="w-16">{t('x.edit')}</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {list.map((c) => (
                  <TableRow key={c.id}>
                    <TableCell className="font-mono font-medium">{c.code}</TableCell>
                    <TableCell>{c.name}</TableCell>
                    <TableCell className="font-mono">{c.symbol}</TableCell>
                    <TableCell>
                      <Select
                        value={c.default_bank_account_id ?? '__none__'}
                        onValueChange={(v) => handleSetDefaultBankAccount(c, v === '__none__' ? null : v)}
                      >
                        <SelectTrigger className="h-8 w-52">
                          <SelectValue placeholder={t('currencies.default_account_none', 'None')} />
                        </SelectTrigger>
                        <SelectContent>
                          <SelectItem value="__none__">{t('currencies.default_account_none', 'None')}</SelectItem>
                          {accounts
                            .filter((a) => a.currency_id === c.id)
                            .map((a) => (
                              <SelectItem key={a.id} value={a.id}>{a.name}</SelectItem>
                            ))}
                        </SelectContent>
                      </Select>
                    </TableCell>
                    <TableCell>
                      {c.is_primary && <Badge variant="default">{t('x.primary')}</Badge>}
                    </TableCell>
                    <TableCell>
                      <Button variant="ghost" size="icon" className="h-8 w-8" onClick={() => openEdit(c)} title={t('x.edit')}>
                        <Pencil className="h-3.5 w-3.5" />
                      </Button>
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          ) : (
            <p className="py-8 text-center text-sm text-muted-foreground">{t('x.no_currencies_configured')}</p>
          )}
        </CardContent>
      </Card>

      {/* Create Dialog */}
      <Dialog open={createOpen} onOpenChange={setCreateOpen}>
        <DialogContent className="max-w-sm">
          <DialogHeader><DialogTitle>{t('x.new_currency')}</DialogTitle></DialogHeader>
          <div className="space-y-4">
            <div><Label>{t('x.code')}</Label><Input value={createForm.code} onChange={(e) => setCreateForm({ ...createForm, code: e.target.value })} placeholder={t('x.e_g_usd')} /></div>
            <div><Label>{t('x.name')}</Label><Input value={createForm.name} onChange={(e) => setCreateForm({ ...createForm, name: e.target.value })} placeholder={t('x.e_g_us_dollar')} /></div>
            <div><Label>{t('x.symbol')}</Label><Input value={createForm.symbol} onChange={(e) => setCreateForm({ ...createForm, symbol: e.target.value })} placeholder="CHF, €, $" /></div>
            <Button onClick={handleCreate} className="w-full" disabled={createCurrency.isPending || !createForm.code || !createForm.name}>{t('x.create')}</Button>
          </div>
        </DialogContent>
      </Dialog>

      {/* Edit Dialog */}
      <Dialog open={!!editCur} onOpenChange={(open) => !open && setEditCur(null)}>
        <DialogContent className="max-w-sm">
          <DialogHeader><DialogTitle>{t('x.edit_currency')} {editCur?.code}</DialogTitle></DialogHeader>
          <div className="space-y-4">
            <div><Label>{t('x.code')}</Label><Input value={editForm.code} onChange={(e) => setEditForm({ ...editForm, code: e.target.value })} /></div>
            <div><Label>{t('x.name')}</Label><Input value={editForm.name} onChange={(e) => setEditForm({ ...editForm, name: e.target.value })} /></div>
            <div><Label>{t('x.symbol')}</Label><Input value={editForm.symbol} onChange={(e) => setEditForm({ ...editForm, symbol: e.target.value })} /></div>
            <Button onClick={handleUpdate} className="w-full" disabled={updateCurrency.isPending}>{t('x.update')}</Button>
          </div>
        </DialogContent>
      </Dialog>
    </div>
  );
}
