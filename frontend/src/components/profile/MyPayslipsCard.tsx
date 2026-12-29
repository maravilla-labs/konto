import { useQuery } from '@tanstack/react-query';
import { Download } from 'lucide-react';
import { toast } from 'sonner';
import { authApi } from '@/api/auth';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { useI18n } from '@/i18n';
import { saveFile } from '@/lib/native';
import { useAuthStore } from '@/stores/authStore';
import type { MyPayslip } from '@/types/auth';

/** The user's own payslips; nothing when there are none. */
export function MyPayslipsCard() {
  const { t, language } = useI18n();
  const userId = useAuthStore((s) => s.user?.id);
  const { data: payslips } = useQuery({
    queryKey: ['my-payslips', userId],
    queryFn: () => authApi.payslips().then((r) => r.data),
  });

  if (!payslips?.length) return null;

  async function download(p: MyPayslip) {
    try {
      const { data } = await authApi.downloadPayslip(p.payroll_run_id, p.employee_id);
      await saveFile(data, `payslip-${p.period_year}-${String(p.period_month).padStart(2, '0')}.pdf`);
    } catch {
      toast.error(t('payroll.download_failed', 'Download failed'));
    }
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle className="text-base">{t('profile.payslips', 'My payslips')}</CardTitle>
      </CardHeader>
      <CardContent className="flex flex-wrap gap-2">
        {payslips.map((p) => (
          <Button
            key={`${p.payroll_run_id}-${p.employee_id}`}
            variant="outline"
            size="sm"
            onClick={() => download(p)}
          >
            <Download className="mr-1 h-3.5 w-3.5" />
            {new Date(p.period_year, p.period_month - 1).toLocaleDateString(language, {
              month: 'long',
              year: 'numeric',
            })}
          </Button>
        ))}
      </CardContent>
    </Card>
  );
}
