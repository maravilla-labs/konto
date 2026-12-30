//! The amounts of a payroll line, to compare and add them.

use konto_db::entities::payroll_run_line;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::payroll_calculation::PayrollLineCalc;
use super::payroll_details::number;

macro_rules! amounts {
    ($($field:ident),+) => {
        #[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, ToSchema)]
        pub struct Amounts {
            $(
                #[serde(with = "number")]
                #[schema(value_type = f64)]
                pub $field: Decimal,
            )+
        }

        impl Amounts {
            pub fn of_line(line: &payroll_run_line::Model) -> Self {
                Self { $($field: line.$field),+ }
            }

            pub fn of_calc(calc: &PayrollLineCalc) -> Self {
                Self { $($field: calc.$field),+ }
            }

            pub fn plus(self, other: Self) -> Self {
                Self { $($field: self.$field + other.$field),+ }
            }

            pub fn minus(self, other: Self) -> Self {
                Self { $($field: self.$field - other.$field),+ }
            }

            /// Put the amounts into a line, for its booking.
            pub fn write_to(self, line: &mut payroll_run_line::Model) {
                $(line.$field = self.$field;)+
            }
        }
    };
}

amounts!(
    gross_salary, ahv_employee, ahv_employer, alv_employee, alv_employer, bvg_employee,
    bvg_employer, nbu_employee, bu_employer, ktg_employee, ktg_employer, fak_employer,
    quellensteuer, child_allowance, net_salary, payout_amount, total_employer_cost
);

impl Amounts {
    pub fn is_zero(&self) -> bool {
        *self == Self::default()
    }

    /// What is taken off the employee's salary.
    pub fn deductions(&self) -> Decimal {
        self.gross_salary - self.net_salary
    }
}
