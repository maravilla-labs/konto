use axum::extract::{Multipart, Path, Query, State};
use axum::http::header;
use axum::response::IntoResponse;
use axum::{Extension, Json};
use konto_common::enums::ExpenseStatus;
use konto_common::error::AppError;
use konto_common::pagination::ALL_ROWS;
use konto_core::auth::jwt::Claims;
use konto_core::services::public_files;
use konto_core::services::audit_service::AuditService;
use konto_core::services::expense_payment_service::ExpensePaymentService;
use konto_core::services::expense_service::ExpenseService;
use konto_core::services::export_service::ExportService;
use std::path::Path as StdPath;
use uuid::Uuid;

use crate::dto::expense::{
    ApproveExpenseRequest, CreateExpenseRequest, ExpenseDetailResponse, ExpenseListParams,
    ExpenseResponse, PayExpenseRequest, UpdateExpenseRequest,
};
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
) -> Result<Json<ExpenseDetailResponse>, AppError> {
    check_own_expense(&state, &claims, &id, false).await?;
    let detail = ExpenseService::get_by_id(&state.db, &id).await?;
    let pay_to_iban = match claims.own_records_only() {
        Some(_) => None,
        None => ExpensePaymentService::pay_to(&state.db, &detail.expense).await?,
    };
    Ok(Json(ExpenseDetailResponse {
        pay_to_iban,
        expense: ExpenseResponse::from(detail.expense),
        contact_name: detail.contact_name,
        category_name: detail.category_name,
        project_name: detail.project_name,
    }))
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
    ExpenseService::delete(&state.db, &id).await?;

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
) -> Result<Json<ExpenseResponse>, AppError> {
    let seen = body.and_then(|Json(b)| b.pay_to_iban);
    let exp = ExpenseService::approve(&state.db, &id, seen.as_deref(), &claims.sub).await?;

    let resp = ExpenseResponse::from(exp.clone());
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
    let field = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Failed to read multipart: {e}")))?
        .ok_or_else(|| AppError::BadRequest("No file uploaded".into()))?;

    let file_name = field
        .file_name()
        .map(|s| s.to_string())
        .unwrap_or_else(|| "receipt.pdf".to_string());

    let data = field
        .bytes()
        .await
        .map_err(|e| AppError::BadRequest(format!("Failed to read file data: {e}")))?;

    let ext = extension(&file_name);
    if content_type(&ext).is_none() {
        return Err(AppError::Validation("Receipts can be PDF or image files".into()));
    }
    let stored_name = format!("{}.{ext}", Uuid::new_v4());
    state.storage.upload(&format!("receipts/{stored_name}"), &data, "").await?;

    let receipt_url = format!("/uploads/receipts/{stored_name}");
    let exp = ExpenseService::upload_receipt(&state.db, &id, &receipt_url).await?;

    let resp = ExpenseResponse::from(exp.clone());
    AuditService::log(
        &state.db, Some(&claims.sub), "upload_receipt", "expense",
        Some(&id), None, Some(&format!("{{\"receipt_url\":\"{receipt_url}\"}}")),
    ).await?;

    Ok(Json(resp))
}

/// The receipt file of an expense. Always sent as a download, so an uploaded
/// HTML file cannot run as a page of this application.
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
    let missing = || AppError::NotFound("Receipt not found".to_string());

    let url = ExpenseService::get_expense_model(&state.db, &id).await?.receipt_url;
    let url = url.ok_or_else(missing)?;
    let name = StdPath::new(&url).file_name().and_then(|n| n.to_str()).ok_or_else(missing)?;
    // Receipts from before they were kept in the (encrypted) storage.
    let data = match state.storage.download(&format!("receipts/{name}")).await {
        Ok(data) => data,
        Err(_) => public_files::read(&StdPath::new(public_files::DIR).join("receipts").join(name))
            .map_err(|_| missing())?,
    };

    let content_type = content_type(&extension(name)).unwrap_or("application/octet-stream");
    Ok((
        [
            (header::CONTENT_TYPE, content_type),
            (header::CONTENT_DISPOSITION, "attachment"),
        ],
        data,
    ))
}

fn extension(file_name: &str) -> String {
    file_name.rsplit_once('.').map(|(_, ext)| ext.to_lowercase()).unwrap_or_default()
}

/// The types accepted as receipts.
fn content_type(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        _ => return None,
    })
}

fn parse_date(s: &str) -> Result<chrono::NaiveDate, AppError> {
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .map_err(|_| AppError::Validation(format!("Invalid date format: {s}")))
}
