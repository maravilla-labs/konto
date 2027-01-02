import { failureText } from '@/api/client';
import { useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Trash2 } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Switch } from '@/components/ui/switch';
import { employeeLeavesApi } from '@/api/employee-leaves';
import { useI18n } from '@/i18n';
import { confirmDelete } from '@/lib/confirm';
import { formatDate } from '@/lib/format';
import type { Employee } from '@/types/employee';

/** Unpaid leave of one employee. */
export function LeaveDialog({ employee, onClose }: { employee: Employee; onClose: () => void }) {
  const { t } = useI18n();
  const qc = useQueryClient();
  const key = ['employee-leaves', employee.id];
  const { data: leaves } = useQuery({
    queryKey: key,
    queryFn: () => employeeLeavesApi.list(employee.id).then((r) => r.data),
  });
  const [from, setFrom] = useState('');
  const [to, setTo] = useState('');
  const [bvg, setBvg] = useState(true);
  const changed = () => qc.invalidateQueries({ queryKey: key });
  const add = useMutation({
    mutationFn: () => employeeLeavesApi.create(employee.id, { start_date: from, end_date: to, bvg_continues: bvg }),
    onSuccess: () => { setFrom(''); setTo(''); setBvg(true); changed(); },
    onError: (err) => toast.error(failureText(err, t('leave.failed'))),
  });
  const remove = useMutation({
    mutationFn: (id: string) => employeeLeavesApi.delete(employee.id, id),
    onSuccess: changed,
  });

  async function handleDelete(id: string) {
    if (await confirmDelete(t('leave.delete_confirm'))) remove.mutate(id);
  }

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-h-[85vh] overflow-y-auto">
        <DialogHeader>
          <DialogTitle>{t('leave.title')}: {employee.first_name} {employee.last_name}</DialogTitle>
        </DialogHeader>
        <p className="text-xs text-muted-foreground">{t('leave.hint')}</p>
        {leaves?.length === 0 && <p className="text-sm text-muted-foreground">{t('leave.none')}</p>}
        <ul className="space-y-1 text-sm">
          {leaves?.map((leave) => (
            <li key={leave.id} className="flex items-center justify-between gap-2">
              <span className="font-mono">{formatDate(leave.start_date)} – {formatDate(leave.end_date)}</span>
              <Button variant="ghost" size="icon" className="h-8 w-8" title={t('leave.delete')} onClick={() => handleDelete(leave.id)}>
                <Trash2 className="h-3.5 w-3.5" />
              </Button>
            </li>
          ))}
        </ul>
        <div className="grid gap-4 sm:grid-cols-2">
          <div>
            <Label>{t('leave.from')}</Label>
            <Input type="date" value={from} onChange={(e) => setFrom(e.target.value)} />
          </div>
          <div>
            <Label>{t('leave.to')}</Label>
            <Input type="date" value={to} min={from} onChange={(e) => setTo(e.target.value)} />
          </div>
        </div>
        {employee.bvg_insured && (
          <div className="flex items-start gap-2">
            <Switch checked={bvg} onCheckedChange={setBvg} />
            <div>
              <Label>{t('leave.bvg')}</Label>
              <p className="mt-1 text-xs text-muted-foreground">{t('leave.bvg_hint')}</p>
            </div>
          </div>
        )}
        <Button className="w-full" disabled={!from || !to || add.isPending} onClick={() => add.mutate()}>
          {t('leave.add')}
        </Button>
      </DialogContent>
    </Dialog>
  );
}
