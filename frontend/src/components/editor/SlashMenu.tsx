import { useEffect, useState } from 'react';
import type { Block, BlockType } from '../../lib/editor/types';
import { createInvoiceTable } from '../../lib/editor/block-factory';
import { translate } from '@/i18n/translate';

interface SlashMenuProps {
  position: { top: number; left: number };
  onSelect: (type: BlockType, initialBlock?: Block) => void;
  onClose: () => void;
}

interface MenuItem {
  type: BlockType;
  label: string;
  icon: string;
  description: string;
  initialBlock?: () => Block;
}

const MENU_ITEMS: MenuItem[] = [
  { type: 'h1', get label() { return translate('x.heading_1'); }, icon: 'H1', get description() { return translate('x.large_heading'); } },
  { type: 'h2', get label() { return translate('x.heading_2'); }, icon: 'H2', get description() { return translate('x.medium_heading'); } },
  { type: 'h3', get label() { return translate('x.heading_3'); }, icon: 'H3', get description() { return translate('x.small_heading'); } },
  { type: 'p', get label() { return translate('x.paragraph'); }, icon: 'P', get description() { return translate('x.plain_text'); } },
  { type: 'blockquote', get label() { return translate('x.quote'); }, icon: '"', get description() { return translate('x.quote_block'); } },
  { type: 'table', get label() { return translate('x.table'); }, icon: '#', get description() { return translate('x.data_table'); } },
  {
    type: 'table',
    get label() { return translate('x.invoice_table'); },
    icon: '$',
    get description() { return translate('x.line_items_table'); },
    initialBlock: createInvoiceTable,
  },
  { type: 'contact_info', get label() { return translate('x.client_info'); }, icon: '@', get description() { return translate('x.client_address_block'); } },
  { type: 'doc_meta', get label() { return translate('x.document_info'); }, icon: 'i', get description() { return translate('x.dates_project'); } },
  { type: 'image', get label() { return translate('x.image'); }, icon: 'Img', get description() { return translate('x.upload_image'); } },
  { type: 'divider', get label() { return translate('x.divider'); }, icon: '--', get description() { return translate('x.horizontal_line'); } },
  { type: 'signature', get label() { return translate('x.signature'); }, icon: 'Sig', get description() { return translate('x.signature_block'); } },
  { type: 'spacer', get label() { return translate('x.spacer'); }, icon: '||', get description() { return translate('x.vertical_space'); } },
  { type: 'placeholder', get label() { return translate('x.variable'); }, icon: '{ }', get description() { return translate('x.template_variable'); } },
];

export function SlashMenu({ position, onSelect, onClose }: SlashMenuProps) {
  const [selected, setSelected] = useState(0);

  useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        setSelected((s) => (s + 1) % MENU_ITEMS.length);
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        setSelected(
          (s) => (s - 1 + MENU_ITEMS.length) % MENU_ITEMS.length,
        );
      } else if (e.key === 'Enter') {
        e.preventDefault();
        const item = MENU_ITEMS[selected];
        onSelect(item.type, item.initialBlock?.());
      } else if (e.key === 'Escape') {
        onClose();
      }
    }

    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
  }, [selected, onSelect, onClose]);

  return (
    <div
      className="fixed z-50 bg-white border rounded-lg shadow-xl w-64 max-h-72 overflow-y-auto"
      style={{ top: position.top, left: position.left }}
    >
      {MENU_ITEMS.map((item, i) => (
        <button
          key={`${item.type}-${item.label}`}
          className={`w-full flex items-center gap-3 px-3 py-2 text-left hover:bg-gray-100 ${
            i === selected ? 'bg-gray-100' : ''
          }`}
          onClick={() => onSelect(item.type, item.initialBlock?.())}
        >
          <span className="w-8 h-8 flex items-center justify-center bg-gray-100 rounded text-sm font-mono">
            {item.icon}
          </span>
          <div>
            <div className="text-sm font-medium">{item.label}</div>
            <div className="text-xs text-gray-500">{item.description}</div>
          </div>
        </button>
      ))}
    </div>
  );
}
