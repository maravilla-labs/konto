import { showAmount } from '@/lib/format';
import { Link } from 'react-router-dom';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Badge } from '@/components/ui/badge';
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from '@/components/ui/dialog';
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table';
import { Plus, X } from 'lucide-react';
import type { ContactPerson } from '@/types/contacts';
import type { PaginatedResponse } from '@/types/common';
import type { DocumentSummary } from '@/types/contacts';
import type { TimeEntry } from '@/types/projects';
import { useI18n } from '@/i18n';
import { translate } from '@/i18n/translate';

interface PersonsTabProps {
  persons: ContactPerson[] | undefined;
  personOpen: boolean;
  setPersonOpen: (v: boolean) => void;
  personForm: {
    first_name: string;
    last_name: string;
    email: string;
    phone: string;
    department: string;
    position: string;
  };
  setPersonForm: (v: PersonsTabProps['personForm']) => void;
  handleCreatePerson: () => void;
  createPersonPending: boolean;
  onDeletePerson: (id: string) => void;
}

export function ContactPersonsTab({
  persons,
  personOpen,
  setPersonOpen,
  personForm,
  setPersonForm,
  handleCreatePerson,
  createPersonPending,
  onDeletePerson,
}: PersonsTabProps) {
  const { t } = useI18n();
  return (
    <Card>
      <CardHeader className="flex flex-row items-center justify-between">
        <CardTitle className="text-sm">{t('x.contact_persons')}</CardTitle>
        <Dialog open={personOpen} onOpenChange={setPersonOpen}>
          <DialogTrigger asChild>
            <Button size="sm"><Plus className="mr-1 h-4 w-4" /> {t('x.add_person')}</Button>
          </DialogTrigger>
          <DialogContent>
            <DialogHeader><DialogTitle>{t('x.add_contact_person')}</DialogTitle></DialogHeader>
            <div className="space-y-3">
              <div className="grid grid-cols-2 gap-3">
                <div><Label>{t('x.first_name')}</Label><Input value={personForm.first_name} onChange={(e) => setPersonForm({ ...personForm, first_name: e.target.value })} /></div>
                <div><Label>{t('x.last_name')}</Label><Input value={personForm.last_name} onChange={(e) => setPersonForm({ ...personForm, last_name: e.target.value })} /></div>
              </div>
              <div><Label>{t('x.email')}</Label><Input value={personForm.email} onChange={(e) => setPersonForm({ ...personForm, email: e.target.value })} /></div>
              <div><Label>{t('x.phone')}</Label><Input value={personForm.phone} onChange={(e) => setPersonForm({ ...personForm, phone: e.target.value })} /></div>
              <div className="grid grid-cols-2 gap-3">
                <div><Label>{t('x.department')}</Label><Input value={personForm.department} onChange={(e) => setPersonForm({ ...personForm, department: e.target.value })} /></div>
                <div><Label>{t('x.position')}</Label><Input value={personForm.position} onChange={(e) => setPersonForm({ ...personForm, position: e.target.value })} /></div>
              </div>
              <Button onClick={handleCreatePerson} className="w-full" disabled={createPersonPending}>{t('x.add_person')}</Button>
            </div>
          </DialogContent>
        </Dialog>
      </CardHeader>
      <CardContent className="p-0">
        {persons && persons.length > 0 ? (
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>{t('x.name')}</TableHead>
                <TableHead>{t('x.email')}</TableHead>
                <TableHead className="hidden md:table-cell">{t('x.phone')}</TableHead>
                <TableHead className="hidden lg:table-cell">{t('x.position')}</TableHead>
                <TableHead className="w-16" />
              </TableRow>
            </TableHeader>
            <TableBody>
              {persons.map((p) => (
                <TableRow key={p.id}>
                  <TableCell className="font-medium">{p.first_name} {p.last_name}</TableCell>
                  <TableCell>{p.email ?? '\u2014'}</TableCell>
                  <TableCell className="hidden md:table-cell">{p.phone ?? '\u2014'}</TableCell>
                  <TableCell className="hidden lg:table-cell">{p.position ?? '\u2014'}</TableCell>
                  <TableCell>
                    <Button variant="ghost" size="icon" onClick={() => onDeletePerson(p.id)}>
                      <X className="h-3.5 w-3.5" />
                    </Button>
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        ) : (
          <p className="py-6 text-center text-sm text-muted-foreground">{t('x.no_contact_persons_yet')}</p>
        )}
      </CardContent>
    </Card>
  );
}

export function ContactInvoicesTab({ data }: { data: PaginatedResponse<unknown> | undefined }) {
  const { t } = useI18n();
  return (
    <Card>
      <CardContent className="p-0">
        {data && data.data.length > 0 ? (
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>{t('x.number')}</TableHead>
                <TableHead>{t('x.status')}</TableHead>
                <TableHead className="text-right">{t('x.total')}</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {(data.data as Array<{ id: string; invoice_number?: string; status: string; total: string }>).map((inv) => (
                <TableRow key={inv.id}>
                  <TableCell>
                    <Link to={`/invoices/${inv.id}`} className="text-primary hover:underline font-medium">
                      {inv.invoice_number ?? t('x.draft')}
                    </Link>
                  </TableCell>
                  <TableCell><Badge variant="secondary">{translate(`status.${inv.status}`)}</Badge></TableCell>
                  <TableCell className="text-right font-mono">{showAmount(Number(inv.total))}</TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        ) : (
          <p className="py-6 text-center text-sm text-muted-foreground">{t('x.no_invoices_for_this_contact')}</p>
        )}
      </CardContent>
    </Card>
  );
}

export function ContactDocumentsTab({ data }: { data: PaginatedResponse<DocumentSummary> | undefined }) {
  const { t } = useI18n();
  return (
    <Card>
      <CardContent className="p-0">
        {data && data.data.length > 0 ? (
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>{t('x.number')}</TableHead>
                <TableHead>{t('x.title')}</TableHead>
                <TableHead>{t('x.type')}</TableHead>
                <TableHead>{t('x.status')}</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {data.data.map((doc) => (
                <TableRow key={doc.id}>
                  <TableCell className="font-mono">{doc.doc_number ?? '\u2014'}</TableCell>
                  <TableCell>
                    <Link to={`/documents/${doc.id}`} className="text-primary hover:underline">
                      {doc.title}
                    </Link>
                  </TableCell>
                  <TableCell><Badge variant="outline">{translate(`documents.type.${doc.doc_type}`)}</Badge></TableCell>
                  <TableCell><Badge variant="secondary">{translate(`status.${doc.status}`)}</Badge></TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        ) : (
          <p className="py-6 text-center text-sm text-muted-foreground">{t('x.no_documents_for_this_contact')}</p>
        )}
      </CardContent>
    </Card>
  );
}

export function ContactTimeEntriesTab({ data }: { data: PaginatedResponse<TimeEntry> | undefined }) {
  const { t } = useI18n();
  return (
    <Card>
      <CardContent className="p-0">
        {data && data.data.length > 0 ? (
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>{t('x.date')}</TableHead>
                <TableHead>{t('x.hours')}</TableHead>
                <TableHead>{t('x.description')}</TableHead>
                <TableHead>{t('x.billed')}</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {data.data.map((te) => (
                <TableRow key={te.id}>
                  <TableCell className="font-mono">{te.date}</TableCell>
                  <TableCell className="font-mono">{(te.actual_minutes / 60).toFixed(1)}h</TableCell>
                  <TableCell className="max-w-xs truncate">{te.description ?? '\u2014'}</TableCell>
                  <TableCell>{te.billed ? <Badge>{t('x.billed')}</Badge> : <Badge variant="outline">{t('x.unbilled')}</Badge>}</TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        ) : (
          <p className="py-6 text-center text-sm text-muted-foreground">{t('x.no_time_entries_for_this_contact')}</p>
        )}
      </CardContent>
    </Card>
  );
}
