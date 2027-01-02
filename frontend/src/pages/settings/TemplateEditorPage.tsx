import { failureText } from '@/api/client';
import { useState, useEffect, useCallback } from 'react';
import { useParams, useNavigate } from 'react-router-dom';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Checkbox } from '@/components/ui/checkbox';
import { Skeleton } from '@/components/ui/skeleton';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select';
import {
  useTemplate,
  useCreateTemplate,
  useUpdateTemplate,
} from '@/hooks/useTemplatesApi';
import { DocumentEditor } from '@/components/editor/DocumentEditor';
import { createDefaultDocument } from '@/lib/editor/block-factory';
import type { DocumentModel } from '@/lib/editor/types';
import { DEFAULT_PAGE_SETUP } from '@/lib/editor/types';
import { toast } from 'sonner';
import { Save } from 'lucide-react';
import { useI18n } from '@/i18n';
import { translate } from '@/i18n/translate';

const templateTypes = [
  { value: 'invoice', get label() { return translate('x.invoice'); } },
  { value: 'quote', get label() { return translate('documents.type.quote'); } },
  { value: 'offer', get label() { return translate('documents.type.offer'); } },
  { value: 'sow', get label() { return translate('x.sow'); } },
  { value: 'contract', get label() { return translate('x.contract'); } },
  { value: 'letterhead', get label() { return translate('x.letterhead'); } },
];

function parseDocModel(json: string): DocumentModel {
  try {
    const parsed = JSON.parse(json);
    return {
      id: parsed.id || 'doc-1',
      blocks: Array.isArray(parsed.blocks) ? parsed.blocks : [],
      pageSetup: parsed.pageSetup || { ...DEFAULT_PAGE_SETUP },
      header: Array.isArray(parsed.header) ? parsed.header : [],
      footer: Array.isArray(parsed.footer) ? parsed.footer : [],
    };
  } catch {
    return createDefaultDocument();
  }
}

export function TemplateEditorPage() {
  const { t } = useI18n();
  const { id } = useParams<{ id: string }>();
  const isNew = !id;
  const navigate = useNavigate();
  const { data, isLoading } = useTemplate(id);
  const createTemplate = useCreateTemplate();
  const updateTemplate = useUpdateTemplate();

  const [name, setName] = useState('');
  const [templateType, setTemplateType] = useState('invoice');
  const [isDefault, setIsDefault] = useState(false);
  const [doc, setDoc] = useState<DocumentModel>(createDefaultDocument());

  useEffect(() => {
    if (data) {
      setName(data.name);
      setTemplateType(data.template_type);
      setIsDefault(data.is_default);
      setDoc(parseDocModel(data.content_json));
    }
  }, [data]);

  const handleDocChange = useCallback((updated: DocumentModel) => {
    setDoc(updated);
  }, []);

  function handleSave() {
    const contentJson = JSON.stringify(doc);
    const headerJson = doc.header.length > 0 ? JSON.stringify(doc.header) : undefined;
    const footerJson = doc.footer.length > 0 ? JSON.stringify(doc.footer) : undefined;
    const pageSetupJson = JSON.stringify(doc.pageSetup);

    const payload = {
      name,
      template_type: templateType,
      content_json: contentJson,
      header_json: headerJson,
      footer_json: footerJson,
      page_setup_json: pageSetupJson,
      is_default: isDefault,
    };

    if (isNew) {
      createTemplate.mutate(payload, {
        onSuccess: (res) => {
          toast.success(t('x.template_created'));
          navigate(`/settings/templates/${res.data.id}`);
        },
        onError: (err) => toast.error(failureText(err, t('x.failed_to_create_template'))),
      });
    } else {
      updateTemplate.mutate(
        { id: id!, data: payload },
        {
          onSuccess: () => toast.success(t('x.template_saved')),
          onError: (err) => toast.error(failureText(err, t('x.failed_to_save_template'))),
        },
      );
    }
  }

  if (!isNew && isLoading) {
    return (
      <div className="space-y-4">
        <Skeleton className="h-8 w-48" />
        <Skeleton className="h-[600px] w-full" />
      </div>
    );
  }

  const isPending = createTemplate.isPending || updateTemplate.isPending;

  return (
    <div className="flex flex-col h-[calc(100vh-64px)]">
      {/* Top bar: metadata + save */}
      <div className="flex items-center gap-4 px-4 py-3 border-b bg-white shrink-0">
        <div className="flex items-center gap-3 flex-1">
          <div className="min-w-[200px]">
            <Label className="text-xs text-muted-foreground">{t('x.template_name')}</Label>
            <Input
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder={t('x.e_g_standard_invoice')}
              className="h-8"
            />
          </div>
          <div className="min-w-[140px]">
            <Label className="text-xs text-muted-foreground">{t('x.type')}</Label>
            <Select value={templateType} onValueChange={setTemplateType}>
              <SelectTrigger className="h-8"><SelectValue /></SelectTrigger>
              <SelectContent>
                {templateTypes.map((t) => (
                  <SelectItem key={t.value} value={t.value}>{t.label}</SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
          <div className="flex items-center gap-2 pt-4">
            <Checkbox
              checked={isDefault}
              onCheckedChange={(v) => setIsDefault(!!v)}
            />
            <Label className="text-xs">{t('x.default_2')}</Label>
          </div>
        </div>
        <Button size="sm" onClick={handleSave} disabled={isPending || !name}>
          <Save className="mr-1 h-3.5 w-3.5" />
          {isPending ? t('x.saving') : t('x.save')}
        </Button>
      </div>

      {/* Full-height editor with templateMode */}
      <div className="flex-1 overflow-hidden">
        <DocumentEditor
          value={doc}
          onChange={handleDocChange}
          templateMode
        />
      </div>
    </div>
  );
}
