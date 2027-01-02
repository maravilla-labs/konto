import type { Block, SpacerData, PlaceholderData } from '../../lib/editor/types';
import { InspectorCommon, Field } from './InspectorCommon';
import { useI18n } from '@/i18n';

interface InspectorSimplePanelProps {
  block: Block;
  onChange: (block: Block) => void;
  templateMode?: boolean;
}

export function InspectorSimplePanel({
  block,
  onChange,
  templateMode,
}: InspectorSimplePanelProps) {
  const { t } = useI18n();
  return (
    <div className="space-y-4">
      <Field label={t('x.type')}>
        <span className="text-sm font-mono capitalize">{block.type}</span>
      </Field>

      {block.type === 'spacer' && (
        <SpacerControls block={block} onChange={onChange} />
      )}

      {block.type === 'placeholder' && (
        <PlaceholderControls block={block} onChange={onChange} />
      )}

      {block.type === 'divider' && (
        <p className="text-xs text-gray-500">{t('x.horizontal_divider_line')}</p>
      )}

      <InspectorCommon block={block} onChange={onChange} templateMode={templateMode} />
    </div>
  );
}

function SpacerControls({
  block,
  onChange,
}: {
  block: Block;
  onChange: (block: Block) => void;
}) {
  const { t } = useI18n();
  const data = block.data as SpacerData;

  return (
    <Field label={t('x.height_px')}>
      <input
        type="number"
        value={data.height}
        min={1}
        onChange={(e) =>
          onChange({
            ...block,
            data: { ...data, height: Number(e.target.value) } as SpacerData,
          })
        }
        className="w-full border rounded px-2 py-1 text-sm"
      />
    </Field>
  );
}

function PlaceholderControls({
  block,
  onChange,
}: {
  block: Block;
  onChange: (block: Block) => void;
}) {
  const { t } = useI18n();
  const data = block.data as PlaceholderData;

  return (
    <Field label={t('x.variable_name')}>
      <input
        type="text"
        value={data.variable}
        onChange={(e) =>
          onChange({
            ...block,
            data: { ...data, variable: e.target.value } as PlaceholderData,
          })
        }
        placeholder="variable_name"
        className="w-full border rounded px-2 py-1 text-sm font-mono"
      />
    </Field>
  );
}
