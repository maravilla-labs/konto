import { Fragment, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router-dom';
import { extractErrorMessage } from '@/api/client';
import { getVatReturn, type UstvaBooking } from '@/api/ustva';
import { Card, CardContent } from '@/components/ui/card';
import { useI18n } from '@/i18n';
import { formatAmount } from '@/lib/format';

const YEARS = [2026, 2027];
/** Untaxed and 0 % sales, which do not wait for the payment. */
const BY_SERVICE = [21, 41, 43, 45, 48, 60, 87];
/** Fields of the form that Konto does not fill. */
const NOT_COVERED = ['39', '42', '44, 49', '59', '62', '63', '64', '65', '69', '70', '73/74', '76/80, 77', '90, 91, 94/96, 95/98'];

/** The figures of the German advance VAT return, to be copied into ELSTER. */
export function UstvaPage() {
  const { t, language } = useI18n();
  const today = new Date();
  // The period before the current one is the one that is due.
  const last = new Date(today.getFullYear(), today.getMonth() - 1, 1);
  const [year, setYear] = useState(YEARS.includes(last.getFullYear()) ? last.getFullYear() : YEARS[1]);
  const [period, setPeriod] = useState(`m${last.getMonth() + 1}`);
  const [open, setOpen] = useState<number | null>(null);
  const number = Number(period.slice(1));
  const { data, error } = useQuery({
    queryKey: ['ustva', year, period],
    queryFn: () => getVatReturn(period.startsWith('m') ? { year, month: number } : { year, quarter: number }),
  });
  const month = new Intl.DateTimeFormat(language, { month: 'long' });

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-2">
        <select className="h-9 rounded-md border bg-background px-3 text-sm" value={year}
          onChange={(e) => setYear(Number(e.target.value))}>
          {YEARS.map((y) => <option key={y} value={y}>{y}</option>)}
        </select>
        <select className="h-9 rounded-md border bg-background px-3 text-sm" value={period}
          onChange={(e) => setPeriod(e.target.value)}>
          {Array.from({ length: 12 }, (_, i) => (
            <option key={i} value={`m${i + 1}`}>{month.format(new Date(2027, i, 1))}</option>
          ))}
          {[1, 2, 3, 4].map((q) => <option key={q} value={`q${q}`}>{t('germany.quarter')} {q}</option>)}
        </select>
      </div>
      <p className="text-sm text-muted-foreground">
        {t('germany.ustva_hint')} {data && t(data.on_payment ? 'germany.on_payment' : 'germany.on_invoice')}
      </p>
      {error && <p className="text-sm text-destructive">{extractErrorMessage(error)}</p>}
      {data?.small_business && <p className="text-sm">{t('germany.ustva_small')}</p>}
      {data && !data.small_business && (
        <Card>
          <CardContent className="overflow-x-auto py-2">
            <table className="w-full text-sm">
              <thead>
                <tr className="border-b text-left text-xs text-muted-foreground">
                  <th className="py-2 pr-3">{t('germany.field')}</th>
                  <th className="py-2" />
                  <th className="py-2 text-right">{t('germany.amount')}</th>
                  <th className="py-2 text-right">{t('germany.computed_tax')}</th>
                </tr>
              </thead>
              <tbody>
                {data.figures.map((f) => (
                  <Fragment key={f.field}>
                    <tr className="cursor-pointer border-b" onClick={() => setOpen(open === f.field ? null : f.field)}>
                      <td className="py-2 pr-3 font-mono font-semibold">{f.field}</td>
                      <td className="py-2">
                        <button type="button" className="text-left underline-offset-2 hover:underline">
                          {t(`germany.kz_${f.field}`)}
                        </button>
                        {data.on_payment && BY_SERVICE.includes(f.field) && (
                          <span className="block text-xs text-muted-foreground">
                            {t(f.field === 41 ? 'germany.not_by_payment_eu' : 'germany.not_by_payment')}
                          </span>
                        )}
                      </td>
                      <td className="py-2 text-right font-mono">
                        {f.is_base ? Number(f.amount).toLocaleString('de-DE') : formatAmount(f.amount)}
                      </td>
                      <td className="py-2 text-right font-mono text-muted-foreground">
                        {f.computed_tax != null && formatAmount(f.computed_tax)}
                      </td>
                    </tr>
                    {open === f.field && <Bookings bookings={f.bookings} />}
                  </Fragment>
                ))}
                <tr className="font-semibold">
                  <td className="py-2 pr-3 font-mono">83</td>
                  <td className="py-2">{t('germany.kz_83')}</td>
                  <td className="py-2 text-right font-mono">{formatAmount(data.to_pay)}</td>
                  <td />
                </tr>
              </tbody>
            </table>
          </CardContent>
        </Card>
      )}
      {data && !data.small_business && (
        <div className="text-sm text-muted-foreground">
          <p className="font-medium">{t('germany.not_covered')}</p>
          <p>{NOT_COVERED.map((fields) => `${fields}: ${t(`germany.not_covered_${fields.split(/[ ,/]/)[0]}`)}`).join(' · ')}</p>
        </div>
      )}
      {data?.foreign_currency && (
        <p role="alert" className="text-sm font-medium text-amber-700 dark:text-amber-400">
          {t('germany.foreign_currency')}
        </p>
      )}
      {data && data.without_code.length > 0 && (
        <Card>
          <CardContent className="py-3">
            <p className="text-sm font-medium text-destructive">{t('germany.without_code')}</p>
            <table className="w-full text-sm"><tbody><Bookings bookings={data.without_code} /></tbody></table>
          </CardContent>
        </Card>
      )}
    </div>
  );
}

function Bookings({ bookings }: { bookings: UstvaBooking[] }) {
  return (
    <>
      {bookings.map((b, i) => (
        <tr key={`${b.entry_id}-${i}`} className="border-b bg-muted/30 text-xs">
          <td className="py-1 pr-3 font-mono">{b.posting_number}</td>
          <td className="py-1">
            <Link className="hover:underline" to={`/journal/${b.entry_id}`}>{b.date} · {b.description}</Link>
          </td>
          <td className="py-1 text-right font-mono">{formatAmount(b.amount)}</td>
          <td />
        </tr>
      ))}
    </>
  );
}
