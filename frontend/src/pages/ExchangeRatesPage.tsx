import { isoDate } from '@/lib/date';
import { useState } from 'react';
import {
  useExchangeRates, useCreateExchangeRate, useDeleteExchangeRate,
  useCurrencies, useFetchLatestRatesFromEcb,
} from '@/hooks/useApi';
import { Card, CardContent } from '@/components/ui/card';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Skeleton } from '@/components/ui/skeleton';
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from '@/components/ui/dialog';
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogTrigger,
} from '@/components/ui/alert-dialog';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select';
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table';
import { Plus, Trash2, RefreshCw } from 'lucide-react';
import { toast } from 'sonner';
import { RateMethod } from '@/components/rates/RateMethod';
import { useI18n } from '@/i18n';
import { extractErrorMessage, failureText } from '@/api/client';

export function ExchangeRatesPage() {
  const { t } = useI18n();
  const { data, isLoading } = useExchangeRates();
  const { data: currenciesData } = useCurrencies();
  const createRate = useCreateExchangeRate();
  const deleteRate = useDeleteExchangeRate();
  const fetchFromEcb = useFetchLatestRatesFromEcb();
  const [open, setOpen] = useState(false);
  const [form, setForm] = useState({
    from_currency_id: '',
    to_currency_id: '',
    rate: '',
    valid_date: isoDate(),
    source: '',
  });

  const rates = data?.data ?? [];
  const currencies = currenciesData ?? [];
  const currencyCode = (id: string) => currencies.find((c) => c.id === id)?.code ?? id;

  function handleFetchFromEcb() {
    fetchFromEcb.mutate(undefined, {
      onSuccess: (res) => toast.success(`${t('rates.fetched')} (${res.data.rates_upserted})`),
      onError: (error) => toast.error(extractErrorMessage(error)),
    });
  }

  function handleCreate() {
    createRate.mutate(
      {
        from_currency_id: form.from_currency_id,
        to_currency_id: form.to_currency_id,
        rate: form.rate,
        valid_date: form.valid_date,
        source: form.source || undefined,
      },
      {
        onSuccess: () => {
          toast.success(t('x.exchange_rate_created'));
          setOpen(false);
          setForm({
            from_currency_id: '',
            to_currency_id: '',
            rate: '',
            valid_date: isoDate(),
            source: '',
          });
        },
        onError: (err) => toast.error(failureText(err, t('x.failed_to_create_exchange_rate'))),
      }
    );
  }

  function handleDelete(id: string) {
    deleteRate.mutate(id, {
      onSuccess: () => toast.success(t('x.exchange_rate_deleted')),
      onError: (err) => toast.error(failureText(err, t('x.failed_to_delete_exchange_rate'))),
    });
  }

  return (
    <div className="space-y-4">
      <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <div>
          <h2 className="text-lg font-semibold">{t('x.exchange_rates')}</h2>
          <p className="text-sm text-muted-foreground">{t('x.manage_currency_exchange_rates')}</p>
        </div>
        <div className="flex gap-2">
          <Button size="sm" variant="outline" onClick={handleFetchFromEcb} disabled={fetchFromEcb.isPending}>
            <RefreshCw className="mr-1 h-4 w-4" /> {t('rates.fetch')}
          </Button>
          <Dialog open={open} onOpenChange={setOpen}>
          <DialogTrigger asChild>
            <Button size="sm">
              <Plus className="mr-1 h-4 w-4" /> {t('x.add_rate')}
            </Button>
          </DialogTrigger>
          <DialogContent>
            <DialogHeader>
              <DialogTitle>{t('x.create_exchange_rate')}</DialogTitle>
            </DialogHeader>
            <div className="space-y-4">
              <div className="grid grid-cols-2 gap-4">
                <div>
                  <Label>{t('x.from_currency')}</Label>
                  <Select
                    value={form.from_currency_id}
                    onValueChange={(v) => setForm({ ...form, from_currency_id: v })}
                  >
                    <SelectTrigger><SelectValue placeholder={t('x.select')} /></SelectTrigger>
                    <SelectContent>
                      {currencies.map((c) => (
                        <SelectItem key={c.id} value={c.id}>{c.code} — {c.name}</SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </div>
                <div>
                  <Label>{t('x.to_currency')}</Label>
                  <Select
                    value={form.to_currency_id}
                    onValueChange={(v) => setForm({ ...form, to_currency_id: v })}
                  >
                    <SelectTrigger><SelectValue placeholder={t('x.select')} /></SelectTrigger>
                    <SelectContent>
                      {currencies.map((c) => (
                        <SelectItem key={c.id} value={c.id}>{c.code} — {c.name}</SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </div>
              </div>
              <div>
                <Label>{t('x.rate')}</Label>
                <Input
                  value={form.rate}
                  onChange={(e) => setForm({ ...form, rate: e.target.value })}
                  placeholder="1.0850"
                />
              </div>
              <div>
                <Label>{t('x.valid_date')}</Label>
                <Input
                  type="date"
                  value={form.valid_date}
                  onChange={(e) => setForm({ ...form, valid_date: e.target.value })}
                />
              </div>
              <div>
                <Label>{t('x.source')}</Label>
                <Input
                  value={form.source}
                  onChange={(e) => setForm({ ...form, source: e.target.value })}
                  placeholder={t('x.snb_ecb_manual')}
                />
              </div>
              <Button onClick={handleCreate} className="w-full" disabled={createRate.isPending}>
                {t('x.create_exchange_rate')}
              </Button>
            </div>
          </DialogContent>
          </Dialog>
        </div>
      </div>

      <RateMethod />
      <Card>
        <CardContent className="p-0">
          {isLoading ? (
            <div className="space-y-2 p-4">
              {Array.from({ length: 3 }).map((_, i) => (
                <Skeleton key={i} className="h-10 w-full" />
              ))}
            </div>
          ) : rates.length > 0 ? (
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>{t('x.from')}</TableHead>
                  <TableHead>{t('x.to')}</TableHead>
                  <TableHead className="text-right">{t('x.rate')}</TableHead>
                  <TableHead>{t('x.date')}</TableHead>
                  <TableHead className="hidden sm:table-cell">{t('x.source')}</TableHead>
                  <TableHead className="w-16" />
                </TableRow>
              </TableHeader>
              <TableBody>
                {rates.map((rate) => (
                  <TableRow key={rate.id}>
                    <TableCell className="font-mono font-medium">
                      {currencyCode(rate.from_currency_id)}
                    </TableCell>
                    <TableCell className="font-mono font-medium">
                      {currencyCode(rate.to_currency_id)}
                    </TableCell>
                    <TableCell className="text-right font-mono text-sm">
                      {rate.rate}
                    </TableCell>
                    <TableCell className="font-mono text-sm">{rate.valid_date}</TableCell>
                    <TableCell className="hidden sm:table-cell text-muted-foreground">
                      {rate.source ?? '—'}
                    </TableCell>
                    <TableCell>
                      <AlertDialog>
                        <AlertDialogTrigger asChild>
                          <Button variant="ghost" size="icon">
                            <Trash2 className="h-4 w-4" />
                          </Button>
                        </AlertDialogTrigger>
                        <AlertDialogContent>
                          <AlertDialogHeader>
                            <AlertDialogTitle>{t('x.delete_exchange_rate')}</AlertDialogTitle>
                            <AlertDialogDescription>
                              {t('x.this_will_permanently_delete_this_exchan')}
                            </AlertDialogDescription>
                          </AlertDialogHeader>
                          <AlertDialogFooter>
                            <AlertDialogCancel>{t('x.cancel')}</AlertDialogCancel>
                            <AlertDialogAction onClick={() => handleDelete(rate.id)}>
                              {t('x.delete')}
                            </AlertDialogAction>
                          </AlertDialogFooter>
                        </AlertDialogContent>
                      </AlertDialog>
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          ) : (
            <p className="py-8 text-center text-sm text-muted-foreground">
              {t('x.no_exchange_rates_yet_add_your_first_rat')}
            </p>
          )}
        </CardContent>
      </Card>
    </div>
  );
}
