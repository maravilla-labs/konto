export interface PayrollRun {
  id: string;
  period_month: number;
  period_year: number;
  status: 'draft' | 'calculated' | 'approved' | 'paid';
  run_date: string;
  approved_by: string | null;
  approved_at: string | null;
  paid_at: string | null;
  journal_entry_id: string | null;
  payment_file_generated: boolean;
  total_gross: number;
  total_net: number;
  total_employer_cost: number;
  created_at: string;
  updated_at: string;
}

/** Salary that one insurance counts. */
export interface InsuredSalary {
  salary: number;
  days: number;
  limit: number;
  basis: number;
}

export interface PayrollNotice {
  code: string;
  months: number[];
  amount: number | null;
}

/** How the figures of a line came about. */
export interface PayrollLineDetails {
  monthly_salary: number;
  base_salary: number;
  paid_days: number;
  month_days: number;
  insured_days: number;
  thirteenth: {
    salaries: number;
    from_month: number;
    to_month: number;
    already_paid: number;
    calculated: number;
    amount: number;
    before_reference_age: number;
    fixed: boolean;
    /** Paid as the 13th salary of the year before. */
    previous_year: boolean;
  } | null;
  after_reference_age: { waived: boolean; salary: number; allowance: number } | null;
  ahv_basis: number;
  alv: InsuredSalary;
  uvg: InsuredSalary;
  ceilings_for_year: boolean;
  bvg_salary: number;
  bvg_rate: number;
  /** Zero without withholding tax. */
  withholding_basis: number;
  notices: PayrollNotice[];
  /** Taken off the pay for what the employee owed. */
  set_off?: number;
}

export interface PayrollRunLine {
  id: string;
  payroll_run_id: string;
  employee_id: string;
  employee_name?: string | null;
  gross_salary: number;
  ahv_employee: number;
  ahv_employer: number;
  alv_employee: number;
  alv_employer: number;
  bvg_employee: number;
  bvg_employer: number;
  nbu_employee: number;
  bu_employer: number;
  ktg_employee: number;
  ktg_employer: number;
  fak_employer: number;
  quellensteuer: number;
  child_allowance: number;
  net_salary: number;
  payout_amount: number;
  total_employer_cost: number;
  /** Missing for older runs. */
  details: PayrollLineDetails | null;
}

export interface PayrollRunDetail {
  run: PayrollRun;
  lines: PayrollRunLine[];
}

export interface CreatePayrollRun {
  month: number;
  year: number;
}

/** The 13th salary booked month by month, per employee and year. */
export interface ThirteenthAccrual {
  enabled: boolean;
  year: number | null;
  rows: { employee_id: string; employee_name: string; year: number; booked: number; expected: number }[];
  /** What the catch-up entry would book. Negative releases, zero means nothing. */
  catch_up: number;
}
