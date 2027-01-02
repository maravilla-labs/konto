//! Expense records for purchases that exist only as journal entries.
use axum::extract::{Extension, Path, Query, State};
use axum::Json;
use konto_common::error::AppError;
use konto_core::auth::jwt::Claims;
use konto_core::services::audit_service::AuditService;
use konto_core::services::books_proposals::{self, Filter, Page, PaymentOption};
use konto_core::services::books_records::{self, Choice};
use konto_core::services::books_state;
use konto_core::services::expense_service::ExpenseService;

use crate::dto::expense::ExpenseResponse;
use crate::dto::expense_books::*;
use crate::state::AppState;

fn choices(items: &[BookingChoice]) -> Vec<Choice> {
    items.iter().map(Choice::from).collect()
}

#[utoipa::path(
    get, path = "/api/v1/expenses/unrecorded",
    params(UnrecordedParams),
    responses((status = 200)),
    security(("bearer" = []))
)]
pub async fn list_unrecorded(
    State(state): State<AppState>,
    Query(params): Query<UnrecordedParams>,
) -> Result<Json<Page>, AppError> {
    let filter = Filter {
        year: params.year,
        account_id: params.account_id.filter(|a| !a.is_empty()),
        salaries: params.salaries == Some(true),
        fees: params.fees == Some(true),
    };
    let page = params.page.unwrap_or(1);
    Ok(Json(books_proposals::list(&state.db, &filter, page, params.per_page.unwrap_or(50)).await?))
}

#[utoipa::path(
    post, path = "/api/v1/expenses/unrecorded/preview",
    request_body = RecordBookingsPreview,
    responses((status = 200, body = RecordBookingsPlan)),
    security(("bearer" = []))
)]
pub async fn preview_records(
    State(state): State<AppState>,
    Json(body): Json<RecordBookingsPreview>,
) -> Result<Json<RecordBookingsPlan>, AppError> {
    Ok(Json(books_records::plan(&state.db, &choices(&body.items)).await?.into()))
}

#[utoipa::path(
    post, path = "/api/v1/expenses/unrecorded",
    request_body = RecordBookingsRequest,
    responses((status = 200, body = RecordedBookings)),
    security(("bearer" = []))
)]
pub async fn create_records(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<RecordBookingsRequest>,
) -> Result<Json<RecordedBookings>, AppError> {
    let made = books_records::create(&state.db, &choices(&body.items), body.expected_total, &claims.sub).await?;
    let mut expense_ids = Vec::with_capacity(made.len());
    for exp in made {
        let id = exp.id.clone();
        let values = serde_json::to_string(&ExpenseResponse::from(exp)).ok();
        AuditService::log(&state.db, Some(&claims.sub), "create", "expense", Some(&id), None, values.as_deref()).await?;
        expense_ids.push(id);
    }
    Ok(Json(RecordedBookings { created: expense_ids.len(), expense_ids }))
}

#[utoipa::path(
    get, path = "/api/v1/expenses/{id}/book-payments",
    responses((status = 200)),
    security(("bearer" = []))
)]
pub async fn book_payments(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<PaymentOption>>, AppError> {
    let exp = ExpenseService::get_expense_model(&state.db, &id).await?;
    Ok(Json(books_state::payment_options(&state.db, &exp).await?))
}

#[utoipa::path(
    post, path = "/api/v1/expenses/{id}/book-payment",
    request_body = LinkBookPaymentRequest,
    responses((status = 200, body = ExpenseResponse)),
    security(("bearer" = []))
)]
pub async fn link_book_payment(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
    Json(body): Json<LinkBookPaymentRequest>,
) -> Result<Json<ExpenseResponse>, AppError> {
    let exp = books_state::link_payment(&state.db, &id, &body.entry_id).await?;
    let resp = ExpenseResponse::from(exp);
    AuditService::log(
        &state.db, Some(&claims.sub), "link_payment", "expense", Some(&id), None,
        serde_json::to_string(&resp).ok().as_deref(),
    )
    .await?;
    Ok(Json(resp))
}
