import { isGermanCompany } from '@/lib/books';
import { UstvaPage } from '@/pages/UstvaPage';
import { VatReportPage } from '@/pages/VatReportPage';

/** Each country has its own VAT report. */
export function VatPage() {
  return isGermanCompany() ? <UstvaPage /> : <VatReportPage />;
}
