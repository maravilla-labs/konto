use crate::dto::document_rate::WithRate;
use super::booked_rate;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::header;
use axum::response::IntoResponse;
use axum::{Extension, Json};
use konto_common::enums::ExpenseStatus;
use konto_common::error::AppError;
use konto_common::pagination::ALL_ROWS;
use konto_core::auth::jwt::Claims;
use konto_core::services::expense_payee;
use konto_core::services::audit_service::AuditService;
use konto_core::services::vat_received;
use konto_core::services::expense_payment_service::ExpensePaymentService;
use konto_core::services::expense_receipt_service::ExpenseReceiptService;
use konto_core::services::expense_service::ExpenseService;
use konto_core::services::export_service::ExportService;

use crate::dto::expense::{
    ApproveExpenseRequest, CreateExpenseRequest, ExpenseDetailResponse, ExpenseListParams,
    ExpenseResponse, PayExpenseRequest, UpdateExpenseRequest,
};
use crate::files::{disposition, uploaded};
use crate::state::AppState;

/// Employees reach only expenses they recorded; with `pending`, only before
/// approval, because afterwards the expense is part of the books.
pub(crate) async fn check_own_expense(
    state: &AppState,
    claims: &Claims,
    id: &str,
    pending: bool,
) -> Result<(), AppError> {
    if claims.own_records_only().is_none() {
        return Ok(());
    }
    let exp = ExpenseService::get_expense_model(&state.db, id).await?;
    claims.require_own(exp.created_by.as_deref(), "Expense")?;
    if pending && exp.status != ExpenseStatus::Pending.as_str() {
        return Err(AppError::Forbidden("Only pending expenses can be changed".to_string()));
    }
    Ok(())
}

#[utoipa::path(
    get, path = "/api/v1/expenses",
    params(ExpenseListParams),
    responses((status = 200, body = Vec<ExpenseResponse>)),
    security(("bearer" = []))
)]
pub async fn list_expenses(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Query(params): Query<ExpenseListParams>,
) -> Result<impl IntoResponse, AppError> {
    if params.format.as_deref() == Some("csv") {
        let (expenses, _) = ExpenseService::list(
            &state.db, 1, ALL_ROWS,
            params.status.as_deref(),
            params.category_id.as_deref(),
            params.contact_id.as_deref(),
            params.date_from.as_deref(),
            params.date_to.as_deref(),
            params.search.as_deref(),
            claims.own_records_only(),
        ).await?;
        let data: Vec<ExpenseResponse> = expenses.into_iter().map(ExpenseResponse::from).collect();
        let csv_bytes = ExportService::to_csv(&data)?;
        return Ok((
            [(header::CONTENT_TYPE, "text/csv".to_string()),
             (header::CONTENT_DISPOSITION, "attachment; filename=\"expenses.csv\"".to_string())],
            csv_bytes,
        ).into_response());
    }

    let (expenses, total) = ExpenseService::list(
        &state.db,
        params.page(),
        params.per_page(),
        params.status.as_deref(),
        params.category_id.as_deref(),
        params.contact_id.as_deref(),
        params.date_from.as_deref(),
        params.date_to.as_deref(),
        params.search.as_deref(),
        claims.own_records_only(),
    ).await?;

    let data = expenses.into_iter().map(ExpenseResponse::from).collect();
    Ok(Json(konto_common::pagination::PaginatedResponse::new(
        data,
        total,
        params.page(),
        params.per_page(),
    )).into_response())
}

#[utoipa::path(
    get, path = "/api/v1/expenses/{id}",
    responses((status = 200, body = ExpenseDetailResponse)),
    security(("bearer" = []))
)]
pub async fn get_expense(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
) -> Result<Json<WithRate<ExpenseDetailResponse>>, AppError> {
    check_own_expense(&state, &claims, &id, false).await?;
    let detail = ExpenseService::get_by_id(&state.db, &id).await?;
    let pay_to_iban = match claims.own_records_only() {
        Some(_) => None,
        None => ExpensePaymentService::pay_to(&state.db, &detail.expense).await?,
    };
    let rate = booked_rate(&state.db, detail.expense.journal_entry_id.as_deref()).await?;
    let doubt = expense_payee::iban_doubt(&state.db, &detail.expense).await?;
    let mut expense = ExpenseResponse::from(detail.expense);
    expense.iban_check = doubt;
    Ok(Json(WithRate::booked(ExpenseDetailResponse {
        pay_to_iban,
        expense,
        contact_name: detail.contact_name,
        category_name: detail.category_name,
        project_name: detail.project_name,
    }, rate)))
}

#[utoipa::path(
    post, path = "/api/v1/expenses",
    request_body = CreateExpenseRequest,
    responses((status = 201, body = ExpenseResponse)),
    security(("bearer" = []))
)]
pub async fn create_expense(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<CreateExpenseRequest>,
) -> Result<Json<ExpenseResponse>, AppError> {
    let amount = body.expense_amount();
    let expense_date = parse_date(&body.expense_date)?;
    let due_date = body.due_date.as_deref().map(parse_date).transpose()?;
    let received = body.bill_received_on.as_deref().filter(|d| !d.is_empty()).map(parse_date).transpose()?;

    // Employees have no access to contacts, so they cannot name one.
    let contact_id = body.contact_id.filter(|_| claims.own_records_only().is_none());
    let (iban, reference) = (body.payee_iban, body.payment_reference);
    ExpensePaymentService::check_details(
        &state.db, contact_id.as_deref(), iban.as_deref(), reference.as_deref(),
    ).await?;

    let exp = ExpenseService::create(
        &state.db,
        contact_id,
        body.category_id,
        &body.description,
        amount,
        &body.currency_id,
        body.vat_rate_id,
        expense_date,
        due_date,
        body.project_id,
        Some(claims.sub.clone()),
    ).await?;
    let exp = ExpensePaymentService::set_details(
        &state.db, &exp.id, iban.as_deref(), reference.as_deref(),
    ).await?;
    let exp = vat_received::set(&state.db, &exp.id, received).await?;

    let resp = ExpenseResponse::from(exp.clone());
    let new_vals = serde_json::to_string(&resp).ok();
    AuditService::log(
        &state.db, Some(&claims.sub), "create", "expense",
        Some(&exp.id), None, new_vals.as_deref(),
    ).await?;

    Ok(Json(resp))
}

#[utoipa::path(
    put, path = "/api/v1/expenses/{id}",
    request_body = UpdateExpenseRequest,
    responses((status = 200, body = ExpenseResponse)),
    security(("bearer" = []))
)]
pub async fn update_expense(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
    Json(body): Json<UpdateExpenseRequest>,
) -> Result<Json<ExpenseResponse>, AppError> {
    let amount = body.expense_amount();
    let expense_date = parse_date(&body.expense_date)?;
    let due_date = body.due_date.as_deref().map(parse_date).transpose()?;
    let received = body.bill_received_on.as_deref().filter(|d| !d.is_empty()).map(parse_date).transpose()?;

    check_own_expense(&state, &claims, &id, true).await?;
    let old = ExpenseService::get_expense_model(&state.db, &id).await?;
    let contact_id = match claims.own_records_only() {
        Some(_) => old.contact_id.clone(),
        None => body.contact_id,
    };
    let (iban, reference) = (body.payee_iban, body.payment_reference);
    ExpensePaymentService::check_details(
        &state.db, contact_id.as_deref(), iban.as_deref(), reference.as_deref(),
    ).await?;

    let exp = ExpenseService::update(
        &state.db, &id,
        contact_id,
        body.category_id,
        &body.description,
        amount,
        &body.currency_id,
        body.vat_rate_id,
        expense_date,
        due_date,
        body.project_id,
    ).await?;
    let exp = ExpensePaymentService::set_details(
        &state.db, &exp.id, iban.as_deref(), reference.as_deref(),
    ).await?;
    let exp = vat_received::set(&state.db, &exp.id, received).await?;

    let resp = ExpenseResponse::from(exp.clone());
    let old_vals = serde_json::to_string(&ExpenseResponse::from(old)).ok();
    let new_vals = serde_json::to_string(&resp).ok();
    AuditService::log(
        &state.db, Some(&claims.sub), "update", "expense",
        Some(&id), old_vals.as_deref(), new_vals.as_deref(),
    ).await?;

    Ok(Json(resp))
}

#[utoipa::path(
    delete, path = "/api/v1/expenses/{id}",
    responses((status = 204)),
    security(("bearer" = []))
)]
pub async fn delete_expense(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
) -> Result<(), AppError> {
    check_own_expense(&state, &claims, &id, true).await?;
    // A record from booked entries leaves its receipts with the booking.
    let receipts = match ExpenseService::get_expense_model(&state.db, &id).await?.from_books {
        true => Vec::new(),
        false => ExpenseReceiptService::list_by_expense(&state.db, &id).await?,
    };
    ExpenseService::delete(&state.db, &id).await?;
    for receipt in receipts {
        // The rows went with the expense; a file left over does no harm.
        let _ = state.storage.delete(&receipt.storage_key).await;
    }

    AuditService::log(
        &state.db, Some(&claims.sub), "delete", "expense",
        Some(&id), None, None,
    ).await?;

    Ok(())
}

#[utoipa::path(
    post, path = "/api/v1/expenses/{id}/approve",
    request_body = ApproveExpenseRequest,
    responses((status = 200, body = ExpenseResponse)),
    security(("bearer" = []))
)]
pub async fn approve_expense(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
    body: Option<Json<ApproveExpenseRequest>>,
) -> Result<Json<WithRate<ExpenseResponse>>, AppError> {
    let body = body.map(|Json(b)| b).unwrap_or_default();
    let (exp, rate) = ExpenseService::approve_at(
        &state.db, &id, body.pay_to_iban.as_deref(), body.exchange_rate, &claims.sub,
    ).await?;

    let resp = WithRate::new(ExpenseResponse::from(exp.clone()), rate);
    // Not in the response: employees see it, but not the bank details of suppliers.
    let mut new_vals = serde_json::to_value(&resp).unwrap_or_default();
    new_vals["approved_iban"] = exp.approved_iban.into();
    AuditService::log(
        &state.db, Some(&claims.sub), "approve", "expense",
        Some(&id), None, Some(&new_vals.to_string()),
    ).await?;

    Ok(Json(resp))
}

#[utoipa::path(
    post, path = "/api/v1/expenses/{id}/pay",
    request_body = PayExpenseRequest,
    responses((status = 200, body = ExpenseResponse)),
    security(("bearer" = []))
)]
pub async fn pay_expense(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
    Json(body): Json<PayExpenseRequest>,
) -> Result<Json<ExpenseResponse>, AppError> {
    let payment_date = match body.payment_date.as_deref() {
        Some(d) => chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d")
            .map_err(|_| AppError::Validation("Invalid payment_date".to_string()))?,
        None => chrono::Local::now().date_naive(),
    };
    let exp = ExpenseService::pay(
        &state.db, &id, &body.payment_account_id, payment_date, body.actual_base_amount, &claims.sub,
    ).await?;

    let resp = ExpenseResponse::from(exp.clone());
    AuditService::log(
        &state.db, Some(&claims.sub), "pay", "expense",
        Some(&id), None, serde_json::to_string(&resp).ok().as_deref(),
    ).await?;

    Ok(Json(resp))
}

#[utoipa::path(
    post, path = "/api/v1/expenses/{id}/cancel",
    responses((status = 200, body = ExpenseResponse)),
    security(("bearer" = []))
)]
pub async fn cancel_expense(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
) -> Result<Json<ExpenseResponse>, AppError> {
    let exp = ExpenseService::cancel(&state.db, &id, &claims.sub).await?;

    let resp = ExpenseResponse::from(exp.clone());
    AuditService::log(
        &state.db, Some(&claims.sub), "cancel", "expense",
        Some(&id), None, serde_json::to_string(&resp).ok().as_deref(),
    ).await?;

    Ok(Json(resp))
}

/// Adds a receipt like `/receipts`, but answers with the expense.
#[utoipa::path(
    post, path = "/api/v1/expenses/{id}/receipt",
    responses((status = 200, body = ExpenseResponse)),
    security(("bearer" = []))
)]
pub async fn upload_receipt(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> Result<Json<ExpenseResponse>, AppError> {
    check_own_expense(&state, &claims, &id, true).await?;
    let file = uploaded(&mut multipart).await?;
    let receipt = ExpenseReceiptService::upload(
        &state.db, state.storage.as_ref(), &id, &file.name, &file.data, file.mime,
    ).await?;
    AuditService::log(
        &state.db, Some(&claims.sub), "create", "expense_receipt", Some(&receipt.id), None, None,
    ).await?;
    Ok(Json(ExpenseResponse::from(ExpenseService::get_expense_model(&state.db, &id).await?)))
}

/// The newest receipt of an expense. Always sent as a download, so an uploaded
/// file cannot run as a page of this application.
#[utoipa::path(
    get, path = "/api/v1/expenses/{id}/receipt",
    responses((status = 200, description = "Receipt file"), (status = 404)),
    security(("bearer" = []))
)]
pub async fn get_receipt(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    check_own_expense(&state, &claims, &id, false).await?;
    let newest = ExpenseReceiptService::list_by_expense(&state.db, &id).await?.pop()
        .ok_or_else(|| AppError::NotFound("Receipt not found".to_string()))?;
    let (receipt, data) = ExpenseReceiptService::download(&state.db, state.storage.as_ref(), &newest.id).await?;
    Ok((
        [
            (header::CONTENT_TYPE, receipt.mime_type),
            (header::CONTENT_DISPOSITION, disposition("attachment", &receipt.file_name)),
        ],
        data,
    ))
}

fn parse_date(s: &str) -> Result<chrono::NaiveDate, AppError> {
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .map_err(|_| AppError::Validation(format!("Invalid date format: {s}")))
}
