import type { Block, ImageBlockData } from '../../lib/editor/types';
import { InspectorCommon, Field } from './InspectorCommon';
import { useI18n } from '@/i18n';

interface InspectorImagePanelProps {
  block: Block;
  onChange: (block: Block) => void;
  templateMode?: boolean;
}

export function InspectorImagePanel({
  block,
  onChange,
  templateMode,
}: InspectorImagePanelProps) {
  const { t } = useI18n();
  const data = block.data as ImageBlockData;

  function updateData(updates: Partial<ImageBlockData>) {
    onChange({
      ...block,
      data: { ...data, ...updates } as ImageBlockData,
    });
  }

  return (
    <div className="space-y-4">
      <Field label={t('x.type')}>
        <span className="text-sm font-mono">image</span>
      </Field>

      {data.src && (
        <Field label={t('x.preview')}>
          <div className="rounded border bg-gray-50 p-1">
            <img
              src={data.src}
              alt={data.alt || t('x.preview')}
              className="max-h-32 w-full object-contain"
            />
          </div>
        </Field>
      )}

      {!data.src && (
        <p className="text-xs text-gray-400">{t('x.no_image_source_set')}</p>
      )}

      <Field label={t('x.width_px')}>
        <input
          type="number"
          value={data.width || ''}
          onChange={(e) => updateData({ width: Number(e.target.value) })}
          className="w-full border rounded px-2 py-1 text-sm"
        />
      </Field>

      <Field label={t('x.height_px')}>
        <input
          type="number"
          value={data.height || ''}
          onChange={(e) => updateData({ height: Number(e.target.value) })}
          className="w-full border rounded px-2 py-1 text-sm"
        />
      </Field>

      <Field label={t('x.alt_text_2')}>
        <input
          type="text"
          value={data.alt || ''}
          onChange={(e) => updateData({ alt: e.target.value })}
          className="w-full border rounded px-2 py-1 text-sm"
        />
      </Field>

      <InspectorCommon block={block} onChange={onChange} templateMode={templateMode} />
    </div>
  );
}
