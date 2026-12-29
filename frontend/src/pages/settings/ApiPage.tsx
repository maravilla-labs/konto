import { useState } from 'react';
import { ExternalLink, Plus } from 'lucide-react';
import { CopyField } from '@/components/api-keys/CopyField';
import { CreateKeyDialog } from '@/components/api-keys/CreateKeyDialog';
import { KeyList } from '@/components/api-keys/KeyList';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { useAccess } from '@/hooks/useAccess';
import { useI18n } from '@/i18n';
import { apiAddress, apiReference, assistantAddress } from '@/lib/api-address';
import { hostedKonto } from '@/lib/cloud';
import { isTauri } from '@/lib/platform';

/** Not offered for the books on this computer, see `canOpen`. */
export function ApiPage() {
  const { t } = useI18n();
  const { role } = useAccess();
  const [creating, setCreating] = useState(false);

  return (
    <div className="space-y-6">
      <div>
        <h2 className="text-lg font-semibold">{t('api.title')}</h2>
        <p className="text-sm text-muted-foreground">{t('api.subtitle')}</p>
      </div>
      <Card>
        <CardHeader><CardTitle className="text-base">{t('api.address')}</CardTitle></CardHeader>
        <CardContent className="space-y-4">
          <CopyField text={apiAddress()} label={t('api.address')} />
          <div className="space-y-2">
            <p className="text-sm text-muted-foreground">
              {t('api.reference_text')}{isTauri() && ` ${t('api.reference_sign_in')}`}
            </p>
            <Button asChild variant="outline" size="sm">
              <a href={apiReference()} target="_blank" rel="noopener noreferrer">
                <ExternalLink className="mr-1 h-4 w-4" /> {t('api.reference')}
              </a>
            </Button>
          </div>
          <div className="space-y-2">
            <p className="text-sm font-medium">{t('api.mcp')}</p>
            <CopyField text={assistantAddress()} label={t('api.mcp')} />
            <p className="text-sm text-muted-foreground">{t(hostedKonto() ? 'api.mcp_hosted' : 'api.mcp_key')}</p>
          </div>
        </CardContent>
      </Card>
      <Card>
        <CardHeader className="flex flex-row flex-wrap items-center justify-between gap-3">
          <CardTitle className="text-base">{t('api.keys')}</CardTitle>
          <Button size="sm" onClick={() => setCreating(true)}>
            <Plus className="mr-1 h-4 w-4" /> {t('api.create')}
          </Button>
        </CardHeader>
        <CardContent className="space-y-4">
          <div className="space-y-2 text-sm text-muted-foreground">
            <p>{t('api.keys_text')}{role === 'admin' && ` ${t('api.keys_all')}`}</p>
            {hostedKonto() && <p>{t('api.members_rest')}</p>}
          </div>
          <KeyList />
        </CardContent>
      </Card>
      {creating && <CreateKeyDialog onClose={() => setCreating(false)} />}
    </div>
  );
}
