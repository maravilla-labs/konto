//! Payroll and salary certificates follow Swiss rules. In German books the
//! server refuses them, whoever asks: screens, API keys and assistant tools all
//! arrive as requests to these routes.

use axum::extract::{MatchedPath, Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::Response;
use konto_api::state::AppState;
use konto_common::error::AppError;
use konto_core::services::books_service::german_company;

/// Everything under these, reading too.
const PAYROLL: &[&str] = &[
    "/api/v1/payroll-",
    "/api/v1/payout-entries",
    "/api/v1/thirteenth-accrual",
    "/api/v1/salary-certificates",
    "/api/v1/auth/me/payslips/",
];

/// Whether German books refuse this request. Leave only matters to payroll; its
/// list stays readable, and so does the own list of payslips, which is empty.
pub fn swiss_only(method: &Method, path: &str) -> bool {
    PAYROLL.iter().any(|start| path.starts_with(start))
        || (path.starts_with("/api/v1/employees/{id}/leaves") && method != Method::GET)
}

pub async fn refuse_in_german_books(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, AppError> {
    let path = request.extensions().get::<MatchedPath>().map_or("", MatchedPath::as_str);
    if swiss_only(request.method(), path) && german_company(&state.db).await?.is_some() {
        return Err(AppError::Refused {
            code: "swiss_only",
            message: "Payroll follows Swiss rules and is not available in German books.".into(),
        });
    }
    Ok(next.run(request).await)
}
