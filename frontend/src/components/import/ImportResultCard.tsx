import { Card, CardContent } from '@/components/ui/card';
import { Button } from '@/components/ui/button';
import { CheckCircle2, AlertCircle } from 'lucide-react';
import { useI18n } from '@/i18n';
import type { ImportResult } from '@/types/imports';

export function ImportResultCard({ result, onReset }: { result: ImportResult; onReset: () => void }) {
  const { t } = useI18n();
  const skipped = Math.max(
    0,
    (result.total_rows ?? 0) - (result.imported_rows ?? 0) - (result.error_rows ?? 0),
  );

  return (
    <Card>
      <CardContent className="space-y-4 py-6">
        <div className="flex flex-col items-center gap-2 text-center">
          {(result.error_rows ?? 0) === 0 ? (
            <CheckCircle2 className="h-10 w-10 text-green-600" />
          ) : (result.imported_rows ?? 0) > 0 ? (
            <AlertCircle className="h-10 w-10 text-amber-500" />
          ) : (
            <AlertCircle className="h-10 w-10 text-destructive" />
          )}
          <h3 className="text-lg font-semibold">
            {(result.error_rows ?? 0) === 0
              ? t('import.complete')
              : (result.imported_rows ?? 0) > 0
                ? t('import.completed_with_errors')
                : t('import.failed')}
          </h3>
        </div>

        {/* Summary stats */}
        <div className="flex justify-center gap-6 text-sm">
          <div className="flex flex-col items-center">
            <span className="text-2xl font-bold text-green-600">{result.imported_rows ?? 0}</span>
            <span className="text-muted-foreground">{t('import.imported')}</span>
          </div>
          <div className="flex flex-col items-center">
            <span className="text-2xl font-bold text-destructive">{result.error_rows ?? 0}</span>
            <span className="text-muted-foreground">{t('import.errors')}</span>
          </div>
          <div className="flex flex-col items-center">
            <span className="text-2xl font-bold">{skipped}</span>
            <span className="text-muted-foreground">{t('import.skipped')}</span>
          </div>
          <div className="flex flex-col items-center">
            <span className="text-2xl font-bold">{result.total_rows ?? 0}</span>
            <span className="text-muted-foreground">{t('common.total')}</span>
          </div>
        </div>

        {/* Progress bar */}
        {(result.total_rows ?? 0) > 0 && (
          <div className="mx-auto w-64">
            <div className="h-2 overflow-hidden rounded-full bg-muted">
              <div
                className="h-full bg-green-600 transition-all"
                style={{ width: `${((result.imported_rows ?? 0) / (result.total_rows ?? 1)) * 100}%` }}
              />
            </div>
          </div>
        )}

        {/* Errors, skipped rows and what was added on the way */}
        {result.error_log && result.error_log.length > 0 && (
          <div className="mx-auto max-w-2xl">
            <p className="mb-2 text-sm font-medium">{t('import.details')}</p>
            <div className="max-h-48 overflow-auto rounded border bg-muted/50 p-3">
              {result.error_log.map((err, i) => (
                <p key={i} className="break-words text-xs">
                  {err}
                </p>
              ))}
            </div>
          </div>
        )}

        <div className="flex justify-center">
          <Button onClick={onReset}>{t('import.another')}</Button>
        </div>
      </CardContent>
    </Card>
  );
}
