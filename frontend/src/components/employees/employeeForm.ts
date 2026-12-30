export const emptyForm = {
  first_name: '', last_name: '', email: '', phone: '',
  ahv_number: '', date_of_birth: '', sex: '', language: '', nationality: 'CH',
  street: '', postal_code: '', city: '', country: 'CH',
  iban: '', bic: '', bank_name: '',
  employment_start: '', employment_end: '', position: '', department: '',
  employment_percentage: 100, gross_monthly_salary: 0, annual_salary_13th: false,
  has_children: false, number_of_children: 0,
  child_allowance_amount: 215, education_allowance_amount: 268,
  ahv_allowance_waived: false,
  bvg_after_reference_rate: 0,
  bvg_insured: true, uvg_insured: true, ktg_insured: true,
  is_quellensteuer: false, quellensteuer_tariff: '', quellensteuer_rate: 0,
  marital_status: 'single', canton: 'BS', status: 'active', notes: '',
};

export type EmployeeForm = typeof emptyForm;
