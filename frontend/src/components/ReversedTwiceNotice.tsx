import { useQuery } from '@tanstack/react-query';
import client from '@/api/client';
import { Card, CardContent } from '@/components/ui/card';
import { useI18n } from '@/i18n';

interface Entry {
  id: string;
  date: string;
  reference: string | null;
  description: string;
  reversals: number;
}

/** Names entries that an earlier version reversed twice. */
export function ReversedTwiceNotice() {
  const { t } = useI18n();
  const { data } = useQuery({
    queryKey: ['journal', 'reversed-twice'],
    queryFn: () => client.get<Entry[]>('/journal/reversed-twice').then((r) => r.data),
  });
  if (!data?.length) return null;

  return (
    <Card className="border-destructive">
      <CardContent className="space-y-1 py-3 text-sm">
        <p className="font-medium">{t('germany.reversed_twice')}</p>
        <ul>
          {data.map((entry) => (
            <li key={entry.id}>
              {entry.date} · {entry.reference} · {entry.description} ({entry.reversals}×)
            </li>
          ))}
        </ul>
      </CardContent>
    </Card>
  );
}
