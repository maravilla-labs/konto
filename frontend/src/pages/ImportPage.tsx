import { useState, useRef } from 'react';
import { useUploadImport, useImportPreview, useExecuteImport } from '@/hooks/useApi';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { Button } from '@/components/ui/button';
import { Label } from '@/components/ui/label';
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
import { Upload, FileUp, Loader2 } from 'lucide-react';
import { toast } from 'sonner';
import { extractErrorMessage } from '@/api/client';
import { isGermanCompany } from '@/lib/books';
import { useI18n } from '@/i18n';
import { ImportResultCard } from '@/components/import/ImportResultCard';
import type { ImportType, ImportResult } from '@/types/imports';

type Step = 'upload' | 'preview' | 'executing' | 'result';

const IMPORT_TYPES: ImportType[] = [
  'accounts',
  'contacts',
  'time_entries',
  'projects',
  'journal',
  'opening_balances',
  'open_items',
];

// Column names as the server reads them, not translated.
const COLUMNS: Partial<Record<ImportType, string>> = {
  opening_balances: 'Datum; Konto; Bezeichnung; Soll; Haben',
  open_items:
    'Typ (Kunde / Lieferant); Nummer; Kontakt-Nr; Kontakt; Datum; Fällig am; Offener Betrag; Währung; Kurs; Beschreibung',
};

export function ImportPage() {
  const { t } = useI18n();
  const [step, setStep] = useState<Step>('upload');
  const [importType, setImportType] = useState<ImportType>('contacts');
  const [batchId, setBatchId] = useState<string | null>(null);
  const [result, setResult] = useState<ImportResult | null>(null);
  const fileRef = useRef<HTMLInputElement>(null);

  const uploadMutation = useUploadImport();
  const { data: preview, isLoading: previewLoading } = useImportPreview(batchId);
  const executeMutation = useExecuteImport();

  function handleFileSelect(e: React.ChangeEvent<HTMLInputElement>) {
    const file = e.target.files?.[0];
    if (!file) return;
    uploadMutation.mutate(
      { file, importType },
      {
        onSuccess: (res) => {
          setBatchId(res.data.id);
          setStep('preview');
          toast.success(t('import.uploaded'));
        },
        onError: (err) => toast.error(extractErrorMessage(err)),
      }
    );
  }

  function handleExecute() {
    if (!batchId) return;
    setStep('executing');
    executeMutation.mutate(batchId, {
      onSuccess: (res) => {
        setResult(res.data);
        setStep('result');
        toast.success(t('import.completed'));
      },
      onError: (err) => {
        setStep('preview');
        toast.error(extractErrorMessage(err));
      },
    });
  }

  function handleReset() {
    setStep('upload');
    setBatchId(null);
    setResult(null);
    if (fileRef.current) fileRef.current.value = '';
  }

  // Derive columns from preview rows
  const previewRows = preview?.preview ?? [];
  const columns = previewRows.length > 0 ? Object.keys(previewRows[0]) : [];

  const steps: { key: Step; label: string }[] = [
    { key: 'upload', label: t('import.step_upload') },
    { key: 'preview', label: t('import.step_preview') },
    { key: 'executing', label: t('import.step_import') },
    { key: 'result', label: t('import.step_result') },
  ];
  const currentIdx = steps.findIndex((s) => s.key === step);

  return (
    <div className="space-y-4">
      <div>
        <h2 className="text-lg font-semibold">{t('import.title')}</h2>
        <p className="text-sm text-muted-foreground">
          {t('import.subtitle')}
        </p>
      </div>

      {/* Progress bar */}
      <div className="flex flex-wrap items-center gap-1">
        {steps.map((s, i) => (
          <div key={s.key} className="flex items-center gap-1">
            <div className={`flex h-7 items-center gap-1.5 rounded-full px-3 text-xs font-medium ${
              i < currentIdx ? 'bg-primary/10 text-primary' :
              i === currentIdx ? 'bg-primary text-primary-foreground' :
              'bg-muted text-muted-foreground'
            }`}>
              <span className="font-bold">{i + 1}</span>
              {s.label}
            </div>
            {i < steps.length - 1 && (
              <div className={`h-px w-6 ${i < currentIdx ? 'bg-primary' : 'bg-border'}`} />
            )}
          </div>
        ))}
      </div>

      {step === 'upload' && (
        <Card>
          <CardHeader>
            <CardTitle className="text-base">{t('import.upload_file')}</CardTitle>
          </CardHeader>
          <CardContent className="space-y-4">
            <div>
              <Label>{t('import.type')}</Label>
              <Select value={importType} onValueChange={(v) => setImportType(v as ImportType)}>
                <SelectTrigger className="w-72">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {IMPORT_TYPES.filter((type) => type !== 'journal' || !isGermanCompany()).map((key) => (
                    <SelectItem key={key} value={key}>{t(`import.type_${key}`)}</SelectItem>
                  ))}
                </SelectContent>
              </Select>
              {COLUMNS[importType] && (
                <div className="mt-2 space-y-1 text-xs text-muted-foreground">
                  <p>{t(`import.hint_${importType}`)}</p>
                  <p>{t('import.columns')}: <code>{COLUMNS[importType]}</code></p>
                </div>
              )}
            </div>
            <div
              className="flex cursor-pointer flex-col items-center gap-2 rounded-lg border-2 border-dashed p-8 text-center transition hover:border-primary hover:bg-primary/5"
              onClick={() => fileRef.current?.click()}
            >
              <Upload className="h-8 w-8 text-muted-foreground" />
              <p className="text-sm font-medium">{t('import.click_to_upload')}</p>
              <p className="text-xs text-muted-foreground">{t('import.formats')}</p>
              <input
                ref={fileRef}
                type="file"
                accept=".csv,.xlsx,.xls"
                className="hidden"
                onChange={handleFileSelect}
              />
            </div>
            {uploadMutation.isPending && (
              <div className="flex items-center gap-2 text-sm text-muted-foreground">
                <Loader2 className="h-4 w-4 animate-spin" />
                {t('import.uploading')}
              </div>
            )}
          </CardContent>
        </Card>
      )}

      {step === 'preview' && (
        <Card>
          <CardHeader>
            <CardTitle className="flex items-center gap-2 text-base">
              <FileUp className="h-4 w-4" /> {t('import.step_preview')}
            </CardTitle>
          </CardHeader>
          <CardContent>
            {previewLoading ? (
              <div className="flex items-center gap-2 py-8 text-sm text-muted-foreground">
                <Loader2 className="h-4 w-4 animate-spin" />
                {t('import.loading_preview')}
              </div>
            ) : preview && previewRows.length > 0 ? (
              <div className="space-y-4">
                <p className="text-sm text-muted-foreground">
                  {t('import.total_records')}: <strong>{preview.total}</strong> — {t('import.showing_first')} {previewRows.length}
                </p>
                <div className="max-h-96 overflow-auto rounded border">
                  <Table>
                    <TableHeader>
                      <TableRow>
                        <TableHead className="sticky top-0 bg-background">#</TableHead>
                        {columns.map((col) => (
                          <TableHead key={col} className="sticky top-0 bg-background whitespace-nowrap">
                            {col}
                          </TableHead>
                        ))}
                      </TableRow>
                    </TableHeader>
                    <TableBody>
                      {previewRows.map((row, i) => (
                        <TableRow key={i}>
                          <TableCell className="text-muted-foreground">{i + 1}</TableCell>
                          {columns.map((col) => (
                            <TableCell key={col} className="max-w-40 truncate text-xs">
                              {String(row[col] ?? '')}
                            </TableCell>
                          ))}
                        </TableRow>
                      ))}
                    </TableBody>
                  </Table>
                </div>
                <div className="flex gap-2">
                  <Button onClick={handleExecute}>{t('import.import_records')} ({preview.total})</Button>
                  <Button variant="outline" onClick={handleReset}>{t('common.cancel')}</Button>
                </div>
              </div>
            ) : (
              <p className="text-sm text-muted-foreground">{t('import.no_preview')}</p>
            )}
          </CardContent>
        </Card>
      )}

      {step === 'executing' && (
        <Card>
          <CardContent className="flex flex-col items-center gap-3 py-12">
            <Loader2 className="h-8 w-8 animate-spin text-primary" />
            <p className="text-sm font-medium">{t('import.importing')}</p>
          </CardContent>
        </Card>
      )}

      {step === 'result' && result && <ImportResultCard result={result} onReset={handleReset} />}
    </div>
  );
}
