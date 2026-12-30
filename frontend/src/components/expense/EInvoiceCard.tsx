import { useQuery } from '@tanstack/react-query';
import { getEInvoice } from '@/api/einvoice';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { useI18n } from '@/i18n';
import { formatAmount } from '@/lib/format';

/** What an e-invoice says, readable. The booked file stays with the receipts. */
export function EInvoiceCard({ expenseId }: { expenseId: string }) {
  const { t } = useI18n();
  const { data } = useQuery({ queryKey: ['einvoice', expenseId], queryFn: () => getEInvoice(expenseId) });
  if (!data) return null;
  const seller = data.seller;
  const address = [seller.street, [seller.postal_code, seller.city].filter(Boolean).join(' ')].filter(Boolean);

  return (
    <Card>
      <CardHeader>
        <CardTitle className="text-base">{t('germany.einvoice')} {data.number} · {data.issue_date}</CardTitle>
      </CardHeader>
      <CardContent className="space-y-3 text-sm">
        <p>
          <span className="font-medium">{seller.name}</span>
          {address.map((line) => <span key={line}>, {line}</span>)}
          {(seller.vat_id ?? seller.tax_number) && <span> · {seller.vat_id ?? seller.tax_number}</span>}
          {data.iban && <span className="block font-mono">{data.iban}</span>}
        </p>
        <table className="w-full">
          <tbody>
            {data.lines.map((line, i) => (
              <tr key={i} className="border-b">
                <td className="py-1">{line.quantity && `${Number(line.quantity)} × `}{line.name}</td>
                <td className="py-1 text-right font-mono">{formatAmount(line.net)}</td>
              </tr>
            ))}
            {data.taxes.map((tax, i) => (
              <tr key={`tax-${i}`} className="text-muted-foreground">
                <td className="py-1">{Number(tax.rate)} % ({tax.category}) · {formatAmount(tax.basis)}</td>
                <td className="py-1 text-right font-mono">{formatAmount(tax.amount)}</td>
              </tr>
            ))}
            <tr className="font-semibold">
              <td className="py-1">{data.currency}</td>
              <td className="py-1 text-right font-mono">{formatAmount(data.gross_total)}</td>
            </tr>
          </tbody>
        </table>
      </CardContent>
    </Card>
  );
}
