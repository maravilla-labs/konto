export interface Employee {
  id: string;
  number: string | null;
  user_id: string | null;
  first_name: string;
  last_name: string;
  email: string | null;
  phone: string | null;
  ahv_number: string;
  date_of_birth: string;
  sex: string | null;
  /** Of the payslips. Null means the language of the company. */
  language: string | null;
  nationality: string;
  street: string;
  postal_code: string;
  city: string;
  country: string;
  iban: string;
  bic: string | null;
  bank_name: string | null;
  employment_start: string;
  employment_end: string | null;
  position: string | null;
  department: string | null;
  employment_percentage: number;
  gross_monthly_salary: number;
  annual_salary_13th: boolean;
  has_children: boolean;
  number_of_children: number;
  child_allowance_amount: number;
  education_allowance_amount: number;
  ahv_allowance_waived: boolean;
  /** Pension fund rate for somebody who stays insured after the reference age. */
  bvg_after_reference_rate: number | null;
  bvg_insured: boolean;
  uvg_insured: boolean;
  ktg_insured: boolean;
  is_quellensteuer: boolean;
  quellensteuer_tariff: string | null;
  quellensteuer_rate: number | null;
  marital_status: string;
  canton: string;
  status: string;
  notes: string | null;
  created_at: string;
  updated_at: string;
}

export interface CreateEmployee {
  first_name: string;
  last_name: string;
  email?: string;
  phone?: string;
  ahv_number: string;
  date_of_birth: string;
  sex?: string;
  language?: string;
  nationality?: string;
  street: string;
  postal_code: string;
  city: string;
  country?: string;
  iban: string;
  bic?: string;
  bank_name?: string;
  employment_start: string;
  employment_end?: string;
  position?: string;
  department?: string;
  employment_percentage?: number;
  gross_monthly_salary: number;
  annual_salary_13th?: boolean;
  has_children?: boolean;
  number_of_children?: number;
  child_allowance_amount?: number;
  education_allowance_amount?: number;
  bvg_after_reference_rate?: number;
  ahv_allowance_waived?: boolean;
  bvg_insured?: boolean;
  uvg_insured?: boolean;
  ktg_insured?: boolean;
  is_quellensteuer?: boolean;
  quellensteuer_tariff?: string;
  quellensteuer_rate?: number;
  marital_status?: string;
  canton?: string;
  user_id?: string;
  notes?: string;
  create_user?: boolean;
  user_role_id?: string;
}

export interface ProvisionedUser {
  user_id: string;
  /** Missing for somebody who could sign in before. */
  temp_password: string | null;
}

export interface CreateEmployeeResponse {
  employee: Employee;
  provisioned_user?: ProvisionedUser | null;
}

export interface UpdateEmployee {
  first_name: string;
  last_name: string;
  email?: string | null;
  phone?: string | null;
  ahv_number: string;
  date_of_birth: string;
  sex?: string;
  language?: string;
  nationality: string;
  street: string;
  postal_code: string;
  city: string;
  country: string;
  iban: string;
  bic?: string | null;
  bank_name?: string | null;
  employment_start: string;
  employment_end?: string | null;
  position?: string | null;
  department?: string | null;
  employment_percentage: number;
  gross_monthly_salary: number;
  annual_salary_13th: boolean;
  has_children: boolean;
  number_of_children: number;
  child_allowance_amount: number;
  education_allowance_amount: number;
  bvg_after_reference_rate?: number | null;
  ahv_allowance_waived?: boolean;
  bvg_insured: boolean;
  uvg_insured: boolean;
  ktg_insured: boolean;
  is_quellensteuer: boolean;
  quellensteuer_tariff?: string | null;
  quellensteuer_rate?: number | null;
  marital_status: string;
  canton: string;
  status: string;
  user_id?: string | null;
  notes?: string | null;
}
