import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Switch } from '@/components/ui/switch';
import {
  Select, SelectContent, SelectItem, SelectTrigger, SelectValue,
} from '@/components/ui/select';
import { SUPPORTED_LANGUAGES } from '@/lib/language';
import type { EmployeeForm } from './employeeForm';

export function EmployeeFormFields({ form, setForm, t, showStatus }: {
  form: EmployeeForm;
  setForm: (f: EmployeeForm) => void;
  t: (k: string, fallback?: string) => string;
  showStatus?: boolean;
}) {
  return (
    <div className="space-y-6">
      {/* Personal */}
      <div>
        <h3 className="text-sm font-medium mb-3">{t('employees.section_personal')}</h3>
        <div className="grid gap-4 sm:grid-cols-2">
          <div><Label>{t('employees.first_name')}</Label><Input value={form.first_name} onChange={(e) => setForm({ ...form, first_name: e.target.value })} /></div>
          <div><Label>{t('employees.last_name')}</Label><Input value={form.last_name} onChange={(e) => setForm({ ...form, last_name: e.target.value })} /></div>
          <div><Label>{t('employees.email')}</Label><Input type="email" value={form.email} onChange={(e) => setForm({ ...form, email: e.target.value })} /></div>
          <div><Label>{t('employees.phone')}</Label><Input value={form.phone} onChange={(e) => setForm({ ...form, phone: e.target.value })} /></div>
          <div><Label>{t('employees.date_of_birth')}</Label><Input type="date" value={form.date_of_birth} onChange={(e) => setForm({ ...form, date_of_birth: e.target.value })} /></div>
          <div><Label>{t('employees.ahv_number')}</Label><Input value={form.ahv_number} onChange={(e) => setForm({ ...form, ahv_number: e.target.value })} placeholder="756.XXXX.XXXX.XX" /></div>
          <div>
            <Label>{t('employees.sex')}</Label>
            <Select value={form.sex || 'none'} onValueChange={(v) => setForm({ ...form, sex: v === 'none' ? '' : v })}>
              <SelectTrigger><SelectValue /></SelectTrigger>
              <SelectContent>
                <SelectItem value="none">{t('employees.sex_none')}</SelectItem>
                <SelectItem value="female">{t('employees.sex_female')}</SelectItem>
                <SelectItem value="male">{t('employees.sex_male')}</SelectItem>
              </SelectContent>
            </Select>
            <p className="mt-1 text-xs text-muted-foreground">{t('employees.sex_hint')}</p>
          </div>
          <div>
            <Label>{t('employees.language')}</Label>
            <Select value={form.language || 'company'} onValueChange={(v) => setForm({ ...form, language: v === 'company' ? '' : v })}>
              <SelectTrigger><SelectValue /></SelectTrigger>
              <SelectContent>
                <SelectItem value="company">{t('employees.language_company')}</SelectItem>
                {SUPPORTED_LANGUAGES.map((lang) => (
                  <SelectItem key={lang.code} value={lang.code}>{lang.label}</SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
          <div><Label>{t('employees.nationality')}</Label><Input value={form.nationality} onChange={(e) => setForm({ ...form, nationality: e.target.value })} /></div>
          <div><Label>{t('employees.canton')}</Label><Input value={form.canton} onChange={(e) => setForm({ ...form, canton: e.target.value })} placeholder={t('x.e_g_bs')} /></div>
          <div>
            <Label>{t('employees.marital_status')}</Label>
            <Select value={form.marital_status} onValueChange={(v) => setForm({ ...form, marital_status: v })}>
              <SelectTrigger><SelectValue /></SelectTrigger>
              <SelectContent>
                <SelectItem value="single">{t('employees.ms_single')}</SelectItem>
                <SelectItem value="married">{t('employees.ms_married')}</SelectItem>
                <SelectItem value="divorced">{t('employees.ms_divorced')}</SelectItem>
                <SelectItem value="widowed">{t('employees.ms_widowed')}</SelectItem>
              </SelectContent>
            </Select>
          </div>
        </div>
      </div>

      {/* Address */}
      <div>
        <h3 className="text-sm font-medium mb-3">{t('employees.section_address', 'Address')}</h3>
        <div className="grid gap-4 sm:grid-cols-2">
          <div className="sm:col-span-2"><Label>{t('employees.street', 'Street')}</Label><Input value={form.street} onChange={(e) => setForm({ ...form, street: e.target.value })} /></div>
          <div><Label>{t('employees.postal_code', 'Postal Code')}</Label><Input value={form.postal_code} onChange={(e) => setForm({ ...form, postal_code: e.target.value })} /></div>
          <div><Label>{t('employees.city', 'City')}</Label><Input value={form.city} onChange={(e) => setForm({ ...form, city: e.target.value })} /></div>
          <div><Label>{t('employees.country', 'Country')}</Label><Input value={form.country} onChange={(e) => setForm({ ...form, country: e.target.value })} /></div>
        </div>
      </div>

      {/* Employment */}
      <div>
        <h3 className="text-sm font-medium mb-3">{t('employees.section_employment')}</h3>
        <div className="grid gap-4 sm:grid-cols-2">
          <div><Label>{t('employees.employment_start')}</Label><Input type="date" value={form.employment_start} onChange={(e) => setForm({ ...form, employment_start: e.target.value })} /></div>
          <div>
            <Label>{t('employees.employment_end')}</Label>
            <Input type="date" value={form.employment_end} onChange={(e) => setForm({ ...form, employment_end: e.target.value })} />
            <p className="mt-1 text-xs text-muted-foreground">{t('employees.employment_end_hint')}</p>
          </div>
          <div><Label>{t('employees.position')}</Label><Input value={form.position} onChange={(e) => setForm({ ...form, position: e.target.value })} /></div>
          <div><Label>{t('employees.department')}</Label><Input value={form.department} onChange={(e) => setForm({ ...form, department: e.target.value })} /></div>
          <div><Label>{t('employees.employment_percentage', 'Employment %')}</Label><Input type="number" min={0} max={100} value={form.employment_percentage} onChange={(e) => setForm({ ...form, employment_percentage: parseInt(e.target.value) || 0 })} /></div>
        </div>
      </div>

      {/* Salary & Banking */}
      <div>
        <h3 className="text-sm font-medium mb-3">{t('employees.section_salary')}</h3>
        <div className="grid gap-4 sm:grid-cols-2">
          <div><Label>{t('employees.gross_monthly_salary')}</Label><Input type="number" step="0.01" value={form.gross_monthly_salary} onChange={(e) => setForm({ ...form, gross_monthly_salary: parseFloat(e.target.value) || 0 })} /></div>
          <div className="flex items-center gap-2 pt-6">
            <Switch checked={form.annual_salary_13th} onCheckedChange={(v) => setForm({ ...form, annual_salary_13th: v })} />
            <div>
              <Label>{t('employees.annual_salary_13th')}</Label>
              <p className="mt-1 text-xs text-muted-foreground">{t('employees.thirteenth_hint')}</p>
            </div>
          </div>
          <div><Label>{t('employees.iban')}</Label><Input value={form.iban} onChange={(e) => setForm({ ...form, iban: e.target.value })} placeholder="CH..." /></div>
          <div><Label>{t('employees.bank_name')}</Label><Input value={form.bank_name} onChange={(e) => setForm({ ...form, bank_name: e.target.value })} /></div>
          <div><Label>{t('employees.bic', 'BIC')}</Label><Input value={form.bic} onChange={(e) => setForm({ ...form, bic: e.target.value })} /></div>
        </div>
      </div>

      {/* Children & Allowances */}
      <div>
        <h3 className="text-sm font-medium mb-3">{t('employees.section_children', 'Children & Allowances')}</h3>
        <div className="grid gap-4 sm:grid-cols-2">
          <div className="flex items-center gap-2">
            <Switch checked={form.has_children} onCheckedChange={(v) => setForm({ ...form, has_children: v })} />
            <Label>{t('employees.has_children', 'Has Children')}</Label>
          </div>
          {form.has_children && (
            <>
              <div><Label>{t('employees.number_of_children', 'Number of Children')}</Label><Input type="number" min={0} value={form.number_of_children} onChange={(e) => setForm({ ...form, number_of_children: parseInt(e.target.value) || 0 })} /></div>
              <div><Label>{t('employees.child_allowance', 'Child Allowance (CHF)')}</Label><Input type="number" step="0.01" value={form.child_allowance_amount} onChange={(e) => setForm({ ...form, child_allowance_amount: parseFloat(e.target.value) || 0 })} /></div>
              <div><Label>{t('employees.education_allowance', 'Education Allowance (CHF)')}</Label><Input type="number" step="0.01" value={form.education_allowance_amount} onChange={(e) => setForm({ ...form, education_allowance_amount: parseFloat(e.target.value) || 0 })} /></div>
            </>
          )}
        </div>
      </div>

      {/* Insurance */}
      <div>
        <h3 className="text-sm font-medium mb-3">{t('employees.section_insurance')}</h3>
        <div className="grid gap-4 sm:grid-cols-2">
          <div className="flex items-center gap-2">
            <Switch checked={form.bvg_insured} onCheckedChange={(v) => setForm({ ...form, bvg_insured: v })} />
            <Label>{t('employees.bvg_insured')}</Label>
          </div>
          <div className="flex items-center gap-2">
            <Switch checked={form.uvg_insured} onCheckedChange={(v) => setForm({ ...form, uvg_insured: v })} />
            <Label>{t('employees.uvg_insured')}</Label>
          </div>
          <div className="flex items-center gap-2">
            <Switch checked={form.ktg_insured} onCheckedChange={(v) => setForm({ ...form, ktg_insured: v })} />
            <Label>{t('employees.ktg_insured')}</Label>
          </div>
          <div className="flex items-center gap-2 sm:col-span-2">
            <Switch checked={form.ahv_allowance_waived} onCheckedChange={(v) => setForm({ ...form, ahv_allowance_waived: v })} />
            <div>
              <Label>{t('employees.ahv_allowance_waived')}</Label>
              <p className="mt-1 text-xs text-muted-foreground">{t('employees.ahv_allowance_waived_hint')}</p>
            </div>
          </div>
          {form.bvg_insured && (
            <div className="sm:col-span-2">
              <Label>{t('employees.bvg_after_reference_rate')}</Label>
              <Input
                type="number" step="0.01" min={0} max={100} value={form.bvg_after_reference_rate || ''}
                onChange={(e) => setForm({ ...form, bvg_after_reference_rate: parseFloat(e.target.value) || 0 })}
              />
              <p className="mt-1 text-xs text-muted-foreground">{t('employees.bvg_after_reference_hint')}</p>
            </div>
          )}
        </div>
      </div>

      {/* Withholding Tax */}
      <div>
        <h3 className="text-sm font-medium mb-3">{t('employees.section_tax', 'Withholding Tax')}</h3>
        <div className="grid gap-4 sm:grid-cols-2">
          <div className="flex items-center gap-2">
            <Switch checked={form.is_quellensteuer} onCheckedChange={(v) => setForm({ ...form, is_quellensteuer: v })} />
            <Label>{t('employees.quellensteuer')}</Label>
          </div>
          {form.is_quellensteuer && (
            <>
              <div><Label>{t('employees.quellensteuer_tariff', 'Tariff Code')}</Label><Input value={form.quellensteuer_tariff} onChange={(e) => setForm({ ...form, quellensteuer_tariff: e.target.value })} /></div>
              <div><Label>{t('employees.quellensteuer_rate', 'Rate %')}</Label><Input type="number" step="0.01" value={form.quellensteuer_rate} onChange={(e) => setForm({ ...form, quellensteuer_rate: parseFloat(e.target.value) || 0 })} /></div>
            </>
          )}
        </div>
      </div>

      {/* Notes */}
      <div>
        <Label>{t('employees.notes')}</Label>
        <Input value={form.notes} onChange={(e) => setForm({ ...form, notes: e.target.value })} />
      </div>

      {/* Status */}
      {showStatus && (
        <div>
          <Label>{t('common.status')}</Label>
          <Select value={form.status} onValueChange={(v) => setForm({ ...form, status: v })}>
            <SelectTrigger><SelectValue /></SelectTrigger>
            <SelectContent>
              <SelectItem value="active">{t('employees.status_active')}</SelectItem>
              <SelectItem value="terminated">{t('employees.status_terminated', 'Terminated')}</SelectItem>
            </SelectContent>
          </Select>
        </div>
      )}
    </div>
  );
}
