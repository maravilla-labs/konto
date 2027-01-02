import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { exchangeRatesApi } from '@/api/exchange-rates';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { useI18n } from '@/i18n';
import { formatAmount } from '@/lib/format';
import { fill, sourceLabel } from './text';

interface Props {
  currencyId: string;
  /** The document date, which the rate is of. */
  date: string;
  amount: string;
  /** What the button does, such as "Issue invoice". */
  action: string;
  /** A credit note keeps the rate of its invoice. */
  fixed?: string;
  pending?: boolean;
  /** Without a rate: the one shown is the server's own. */
  onConfirm: (rate?: string) => void;
  onClose: () => void;
}

/** Shows what a document in another currency will be booked at, before it is. */
export function DocumentRateDialog({ currencyId, date, amount, action, fixed, pending, onConfirm, onClose }: Props) {
  const { t } = useI18n();
  const { data, isLoading } = useQuery({
    queryKey: ['rate-for-date', currencyId, date],
    queryFn: () => exchangeRatesApi.forDate(currencyId, date).then((r) => r.data),
    staleTime: 0,
  });
  const [typed, setTyped] = useState<string | null>(null);
  const shown = fixed ?? typed ?? (data?.rate ? String(Number(data.rate)) : '');
  const rate = Number(shown.replace(',', '.'));
  const valid = Number.isFinite(rate) && rate > 0;
  const words = { currency: data?.currency ?? '', base: data?.base_currency ?? '', date };

  return (
    <Dialog open onOpenChange={(next) => { if (!next) onClose(); }}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{t('rates.title')}</DialogTitle>
        </DialogHeader>
        {isLoading ? (
          <p className="text-sm text-muted-foreground">{t('rates.loading')}</p>
        ) : (
          <div className="space-y-3 text-sm">
            <p className="text-muted-foreground">{t('rates.intro')}</p>
            <p className="flex justify-between">
              <span>{t('rates.amount')}</span>
              <span className="font-mono">{words.currency} {formatAmount(amount)}</span>
            </p>
            <div className="space-y-1">
              <Label htmlFor="document-rate">{fill(t('rates.rate'), words)}</Label>
              <Input id="document-rate" inputMode="decimal" value={shown} disabled={fixed !== undefined}
                onChange={(e) => setTyped(e.target.value)} />
              {fixed !== undefined && <p className="text-xs text-muted-foreground">{t('rates.source_invoice')}</p>}
              {fixed === undefined && typed === null && data?.rate && data.source && data.rate_date && (
                <p className="text-xs text-muted-foreground">
                  {fill(t('rates.from'), { source: sourceLabel(t, data.source), date: data.rate_date })}
                </p>
              )}
              {fixed === undefined && typed !== null && <p className="text-xs text-muted-foreground">{t('rates.changed')}</p>}
              {fixed === undefined && data && !data.rate && (
                <p className="text-xs text-destructive">
                  {fill(t('rates.missing'), words)}
                  {data.outdated_rate && data.outdated_date && ` ${fill(t('rates.outdated'), {
                    rate: String(Number(data.outdated_rate)), date: data.outdated_date,
                  })}`}
                </p>
              )}
            </div>
            <p className="flex justify-between font-medium">
              <span>{fill(t('rates.in_books'), words)}</span>
              <span className="font-mono">{valid ? `${words.base} ${formatAmount(Number(amount) * rate)}` : '—'}</span>
            </p>
          </div>
        )}
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>{t('common.cancel')}</Button>
          <Button disabled={!valid || pending || isLoading}
            onClick={() => onConfirm(typed !== null && fixed === undefined ? String(rate) : undefined)}>
            {action}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
