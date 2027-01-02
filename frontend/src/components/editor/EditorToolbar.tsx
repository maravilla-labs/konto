import type { Block, BlockType, ViewMode } from '../../lib/editor/types';
import { Trash2 } from 'lucide-react';
import { useI18n } from '@/i18n';
import { translate } from '@/i18n/translate';

interface EditorToolbarProps {
  viewMode: ViewMode;
  onViewModeChange: (mode: ViewMode) => void;
  zoom: number;
  onZoomChange: (zoom: number) => void;
  inspectorOpen: boolean;
  onToggleInspector: () => void;
  activeBlock: Block | null;
  onChangeBlockType: (type: BlockType) => void;
  onDeleteBlock?: () => void;
  templateMode?: boolean;
  onInsertVariable?: (variable: string) => void;
}

const VIEW_MODES: ViewMode[] = ['pages', 'spread', 'canvas'];

const BLOCK_TYPE_OPTIONS: { value: BlockType; label: string }[] = [
  { value: 'h1', get label() { return translate('x.heading_1'); } },
  { value: 'h2', get label() { return translate('x.heading_2'); } },
  { value: 'h3', get label() { return translate('x.heading_3'); } },
  { value: 'p', get label() { return translate('x.paragraph'); } },
  { value: 'blockquote', get label() { return translate('x.quote'); } },
  { value: 'table', get label() { return translate('x.table'); } },
  { value: 'contact_info', get label() { return translate('x.client_info'); } },
  { value: 'doc_meta', get label() { return translate('x.doc_info'); } },
  { value: 'image', get label() { return translate('x.image'); } },
  { value: 'divider', get label() { return translate('x.divider'); } },
  { value: 'signature', get label() { return translate('x.signature'); } },
  { value: 'spacer', get label() { return translate('x.spacer'); } },
  { value: 'placeholder', get label() { return translate('x.variable'); } },
];

const PLACEHOLDER_GROUPS = [
  {
    get label() { return translate('x.company'); },
    items: [
      { key: 'company_name', get label() { return translate('x.company_name'); } },
      { key: 'company_address', get label() { return translate('x.address'); } },
      { key: 'company_city', get label() { return translate('x.city'); } },
      { key: 'company_postal_code', get label() { return translate('x.postal_code'); } },
      { key: 'company_country', get label() { return translate('x.country'); } },
      { key: 'company_vat', get label() { return translate('x.vat_number'); } },
      { key: 'company_email', get label() { return translate('x.email'); } },
      { key: 'company_phone', get label() { return translate('x.phone'); } },
      { key: 'company_website', get label() { return translate('x.website'); } },
    ],
  },
  {
    get label() { return translate('x.client'); },
    items: [
      { key: 'client_name', get label() { return translate('x.client_name'); } },
      { key: 'client_contact', get label() { return translate('x.contact_person'); } },
      { key: 'client_address', get label() { return translate('x.address'); } },
      { key: 'client_city', get label() { return translate('x.city'); } },
      { key: 'client_postal_code', get label() { return translate('x.postal_code'); } },
      { key: 'client_country', get label() { return translate('x.country'); } },
      { key: 'client_email', get label() { return translate('x.email'); } },
    ],
  },
  {
    get label() { return translate('x.document'); },
    items: [
      { key: 'doc_number', get label() { return translate('x.document_number'); } },
      { key: 'doc_date', get label() { return translate('x.document_date'); } },
      { key: 'doc_title', get label() { return translate('x.title'); } },
      { key: 'valid_until', get label() { return translate('x.valid_until'); } },
      { key: 'subtotal', get label() { return translate('x.subtotal'); } },
      { key: 'vat_amount', get label() { return translate('x.vat_amount'); } },
      { key: 'total', get label() { return translate('x.total'); } },
    ],
  },
];

export function EditorToolbar({
  viewMode,
  onViewModeChange,
  zoom,
  onZoomChange,
  inspectorOpen,
  onToggleInspector,
  activeBlock,
  onChangeBlockType,
  onDeleteBlock,
  templateMode,
  onInsertVariable,
}: EditorToolbarProps) {
  const { t } = useI18n();
  return (
    <div className="flex items-center gap-4 px-4 py-2 bg-white border-b text-sm">
      <ViewModeToggle viewMode={viewMode} onChange={onViewModeChange} />

      <ZoomControls zoom={zoom} onChange={onZoomChange} />

      {activeBlock && (
        <BlockTypeSelector
          value={activeBlock.type}
          onChange={onChangeBlockType}
        />
      )}

      {activeBlock && onDeleteBlock && (
        <button
          onClick={onDeleteBlock}
          className="px-2 py-1 rounded text-xs text-red-500 hover:bg-red-50 hover:text-red-700"
          title={t('x.delete_block')}
        >
          <Trash2 className="h-3.5 w-3.5" />
        </button>
      )}

      {templateMode && onInsertVariable && (
        <VariableDropdown onInsert={onInsertVariable} />
      )}

      <div className="flex-1" />

      <button
        onClick={onToggleInspector}
        className={`px-3 py-1 rounded text-xs ${
          inspectorOpen ? 'bg-gray-200' : 'hover:bg-gray-100'
        }`}
      >
        {t('x.inspector')}
      </button>
    </div>
  );
}

function ViewModeToggle({
  viewMode,
  onChange,
}: {
  viewMode: ViewMode;
  onChange: (mode: ViewMode) => void;
}) {
  return (
    <div className="flex gap-1 bg-gray-100 rounded-lg p-0.5">
      {VIEW_MODES.map((mode) => (
        <button
          key={mode}
          onClick={() => onChange(mode)}
          className={`px-3 py-1 rounded-md text-xs capitalize ${
            viewMode === mode
              ? 'bg-white shadow text-gray-900'
              : 'text-gray-500 hover:text-gray-700'
          }`}
        >
          {translate(`x.view_${mode}`)}
        </button>
      ))}
    </div>
  );
}

function ZoomControls({
  zoom,
  onChange,
}: {
  zoom: number;
  onChange: (zoom: number) => void;
}) {
  return (
    <div className="flex items-center gap-2">
      <button
        onClick={() => onChange(Math.max(0.25, zoom - 0.1))}
        className="text-gray-500 hover:text-gray-700"
      >
        -
      </button>
      <span className="text-xs text-gray-600 w-12 text-center">
        {Math.round(zoom * 100)}%
      </span>
      <button
        onClick={() => onChange(Math.min(2, zoom + 0.1))}
        className="text-gray-500 hover:text-gray-700"
      >
        +
      </button>
    </div>
  );
}

function BlockTypeSelector({
  value,
  onChange,
}: {
  value: BlockType;
  onChange: (type: BlockType) => void;
}) {
  return (
    <select
      value={value}
      onChange={(e) => onChange(e.target.value as BlockType)}
      className="text-xs border rounded px-2 py-1 bg-white"
    >
      {BLOCK_TYPE_OPTIONS.map((opt) => (
        <option key={opt.value} value={opt.value}>
          {opt.label}
        </option>
      ))}
    </select>
  );
}

function VariableDropdown({ onInsert }: { onInsert: (variable: string) => void }) {
  return (
    <div className="relative group">
      <button className="px-2 py-1 rounded text-xs bg-amber-50 text-amber-700 hover:bg-amber-100 font-mono">
        {'{{}}'}
      </button>
      <div className="absolute top-full left-0 mt-1 w-48 bg-white border rounded-lg shadow-lg hidden group-hover:block z-50 max-h-64 overflow-y-auto">
        {PLACEHOLDER_GROUPS.map((group) => (
          <div key={group.label}>
            <div className="px-3 py-1 text-[10px] font-semibold text-gray-400 uppercase tracking-wider bg-gray-50">
              {group.label}
            </div>
            {group.items.map((item) => (
              <button
                key={item.key}
                className="w-full text-left px-3 py-1.5 text-xs hover:bg-blue-50 text-gray-700"
                onMouseDown={(e) => {
                  e.preventDefault();
                  onInsert(item.key);
                }}
              >
                {item.label}
              </button>
            ))}
          </div>
        ))}
      </div>
    </div>
  );
}
