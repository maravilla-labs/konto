import { Button } from '@/components/ui/button';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { translate } from '@/i18n/translate';

const placeholderGroups = [
  {
    get label() { return translate('x.company'); },
    items: [
      { key: '{{company_name}}', get label() { return translate('x.company_name'); } },
      { key: '{{company_address}}', get label() { return translate('x.address'); } },
      { key: '{{company_city}}', get label() { return translate('x.city'); } },
      { key: '{{company_postal_code}}', get label() { return translate('x.postal_code'); } },
      { key: '{{company_country}}', get label() { return translate('x.country'); } },
      { key: '{{company_vat}}', get label() { return translate('x.vat_number'); } },
      { key: '{{company_email}}', get label() { return translate('x.email'); } },
      { key: '{{company_phone}}', get label() { return translate('x.phone'); } },
      { key: '{{company_website}}', get label() { return translate('x.website'); } },
    ],
  },
  {
    get label() { return translate('x.client'); },
    items: [
      { key: '{{client_name}}', get label() { return translate('x.client_name'); } },
      { key: '{{client_contact}}', get label() { return translate('x.contact_person'); } },
      { key: '{{client_address}}', get label() { return translate('x.address'); } },
      { key: '{{client_city}}', get label() { return translate('x.city'); } },
      { key: '{{client_postal_code}}', get label() { return translate('x.postal_code'); } },
      { key: '{{client_country}}', get label() { return translate('x.country'); } },
      { key: '{{client_email}}', get label() { return translate('x.email'); } },
    ],
  },
  {
    get label() { return translate('x.document'); },
    items: [
      { key: '{{doc_number}}', get label() { return translate('x.document_number'); } },
      { key: '{{doc_date}}', get label() { return translate('x.document_date'); } },
      { key: '{{doc_title}}', get label() { return translate('x.title'); } },
      { key: '{{valid_until}}', get label() { return translate('x.valid_until'); } },
      { key: '{{subtotal}}', get label() { return translate('x.subtotal'); } },
      { key: '{{vat_amount}}', get label() { return translate('x.vat_amount'); } },
      { key: '{{total}}', get label() { return translate('x.total'); } },
    ],
  },
];

interface PlaceholderPickerProps {
  onInsert: (placeholder: string) => void;
}

export function PlaceholderPicker({ onInsert }: PlaceholderPickerProps) {
  return (
    <div className="space-y-3">
      {placeholderGroups.map((group) => (
        <Card key={group.label}>
          <CardHeader className="py-2 px-3">
            <CardTitle className="text-xs font-medium text-muted-foreground">
              {group.label}
            </CardTitle>
          </CardHeader>
          <CardContent className="px-3 pb-2">
            <div className="flex flex-wrap gap-1">
              {group.items.map((item) => (
                <Button
                  key={item.key}
                  variant="outline"
                  size="sm"
                  className="h-6 text-xs"
                  onClick={() => onInsert(item.key)}
                >
                  {item.label}
                </Button>
              ))}
            </div>
          </CardContent>
        </Card>
      ))}
    </div>
  );
}
