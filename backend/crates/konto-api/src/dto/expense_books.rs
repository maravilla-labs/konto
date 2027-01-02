use konto_core::services::books_records::{Choice, Planned};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct UnrecordedParams {
    pub year: Option<i32>,
    /// Only bookings on this expense account.
    pub account_id: Option<String>,
    /// Salaries are left out unless asked for.
    pub salaries: Option<bool>,
    /// Bank and interest charges are left out unless asked for.
    pub fees: Option<bool>,
    #[param(default = 1, minimum = 1)]
    pub page: Option<usize>,
    #[param(default = 50, minimum = 1, maximum = 200)]
    pub per_page: Option<usize>,
}

/// What the person confirmed for one booking. Amounts and VAT come from the books.
#[derive(Debug, Deserialize, ToSchema)]
pub struct BookingChoice {
    /// `entry_id` of the booking in the list.
    pub entry_id: String,
    /// The supplier, confirmed by the person; without one the record has none.
    pub contact_id: Option<String>,
    /// Without one, the category of the booked account.
    pub category_id: Option<String>,
    pub description: Option<String>,
    /// For a purchase booked as owed to the supplier: "paid" or "open".
    pub status: Option<String>,
    /// The booking that paid it, one of `payments` in the list.
    pub payment_entry_id: Option<String>,
    /// Record it although an expense without booking looks like the same.
    pub not_a_duplicate: Option<bool>,
}

impl From<&BookingChoice> for Choice {
    fn from(c: &BookingChoice) -> Self {
        let filled = |v: &Option<String>| v.clone().filter(|v| !v.is_empty());
        Self {
            entry_id: c.entry_id.clone(),
            contact_id: filled(&c.contact_id),
            category_id: filled(&c.category_id),
            description: filled(&c.description),
            status: filled(&c.status),
            payment_entry_id: filled(&c.payment_entry_id),
            not_a_duplicate: c.not_a_duplicate == Some(true),
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RecordBookingsPreview {
    pub items: Vec<BookingChoice>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RecordBookingsRequest {
    pub items: Vec<BookingChoice>,
    /// `total` of the preview: nothing is created if the books say otherwise.
    #[schema(value_type = String)]
    pub expected_total: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PlannedRecord {
    pub entry_id: String,
    pub date: String,
    pub description: String,
    pub contact_id: Option<String>,
    #[schema(value_type = String)]
    pub amount: Decimal,
    #[schema(value_type = String)]
    pub vat_amount: Decimal,
    #[schema(value_type = String)]
    pub total: Decimal,
    pub currency: String,
    /// paid or approved (still open)
    pub status: String,
    pub payment_entry_id: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RecordBookingsPlan {
    pub items: Vec<PlannedRecord>,
    pub count: usize,
    pub open_count: usize,
    #[schema(value_type = String)]
    pub total: Decimal,
}

impl From<Vec<Planned>> for RecordBookingsPlan {
    fn from(planned: Vec<Planned>) -> Self {
        let items: Vec<PlannedRecord> = planned
            .into_iter()
            .map(|p| PlannedRecord {
                entry_id: p.proposal.entry_id,
                date: p.proposal.date.to_string(),
                description: p.choice.description.unwrap_or(p.proposal.description),
                contact_id: p.choice.contact_id,
                amount: p.proposal.amount,
                vat_amount: p.proposal.vat_amount,
                total: p.proposal.total,
                currency: p.proposal.currency,
                status: p.status.to_string(),
                payment_entry_id: p.payment_entry_id,
            })
            .collect();
        Self {
            count: items.len(),
            open_count: items.iter().filter(|i| i.status == "approved").count(),
            total: items.iter().map(|i| i.total).sum(),
            items,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RecordedBookings {
    pub created: usize,
    pub expense_ids: Vec<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct LinkBookPaymentRequest {
    /// `entry_id` of one of the bookings from book-payments.
    pub entry_id: String,
}
