//! Who may call which route.
//!
//! Adding a route to `router.rs`: add its path to one of the areas in
//! [`ROUTES`]. `Area` (konto-core, `auth/rbac.rs`) says what each role may do
//! there. Employees may call only what [`EMPLOYEE_ROUTES`] lists; a handler
//! added to that list must check ownership with `Claims::require_own`.
//! A route that is not listed is refused to everybody but admins. Routes about
//! sign-ins also belong in [`crate::key_access::NOT_FOR_KEYS`].

use axum::extract::{MatchedPath, Request};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::Response;
use konto_api::middleware::auth::get_claims;
use konto_api::state::AppState;
use konto_common::enums::UserRole;
use konto_common::error::AppError;
use konto_core::auth::rbac::Area;
use konto_core::services::api_key_service::KeyAccess;
use konto_core::services::read_only;
use konto_db::connection;
use sea_orm::DbErr;

use crate::key_access::{key_allows, ASSISTANTS};

/// POSTs without a sign-in that change nothing; `setup/complete` does.
const SIGN_IN: &[&str] = &["/api/v1/auth/login", "/api/v1/auth/refresh"];

/// From now on nobody changes the books of this process, whatever their role:
/// changing requests are refused ([`refuse_changes`]) and the database takes no
/// writes. Call it after `build_state` (migrations write) and before
/// `build_app`, and do not start the schedulers. Revoking an API key stays.
pub async fn make_read_only(state: &mut AppState) -> Result<(), DbErr> {
    state.db = connection::read_only(&state.db).await?;
    read_only::turn_on();
    Ok(())
}

/// Assistants arrive with a POST; what they do then comes in as requests of
/// its own and is checked like any other.
fn while_read_only(method: &Method, path: &str) -> bool {
    is_read(method, path)
        || path == ASSISTANTS
        || (method == Method::POST && SIGN_IN.contains(&path))
        || (method == Method::DELETE && path == "/api/v1/api-keys/{id}")
}

/// Middleware over every route, with and without sign-in.
pub async fn refuse_changes(request: Request, next: Next) -> Result<Response, AppError> {
    let path = request.extensions().get::<MatchedPath>().map_or("", MatchedPath::as_str);
    if read_only::is_on() && !while_read_only(request.method(), path) {
        return Err(AppError::ReadOnly);
    }
    Ok(next.run(request).await)
}

pub const ROUTES: &[(Area, &[&str])] = &[
    (Area::Public, &[
        "/api/v1/auth/login",
        "/api/v1/auth/refresh",
        "/api/v1/setup/branding",
        "/api/v1/setup/complete",
        "/api/v1/setup/status",
    ]),
    (Area::Own, &[
        "/api/v1/api-keys",
        "/api/v1/api-keys/{id}",
        "/api/v1/auth/me",
        "/api/v1/auth/me/avatar",
        "/api/v1/auth/me/language",
        "/api/v1/auth/me/payslips",
        "/api/v1/auth/me/payslips/{run_id}/{employee_id}",
        "/api/v1/mcp",
    ]),
    (Area::Books, &[
        "/api/v1/accounts",
        "/api/v1/accounts/tree",
        "/api/v1/accounts/tree-with-balances",
        "/api/v1/accounts/{id}",
        "/api/v1/activity-types",
        "/api/v1/activity-types/{id}",
        "/api/v1/bank-accounts",
        "/api/v1/bank-accounts/{id}",
        "/api/v1/bank-transactions",
        "/api/v1/bank-transactions/auto-match/{bank_account_id}",
        "/api/v1/bank-transactions/import",
        "/api/v1/bank-transactions/import/{bank_account_id}",
        "/api/v1/bank-transactions/reconcile",
        "/api/v1/bank-transactions/open-items",
        "/api/v1/bank-transactions/status",
        "/api/v1/bank-transactions/suggestions",
        "/api/v1/bank-transactions/{id}/ignore",
        "/api/v1/bank-transactions/{id}/journal",
        "/api/v1/bank-transactions/{id}/match",
        "/api/v1/bank-transactions/{id}/suggestions",
        "/api/v1/bank-transactions/{id}/undo",
        "/api/v1/contact-relationships/{id}",
        "/api/v1/contact-tags",
        "/api/v1/contact-tags/{id}",
        "/api/v1/contacts",
        "/api/v1/contacts/{id}",
        "/api/v1/contacts/{id}/documents",
        "/api/v1/contacts/{id}/invoices",
        "/api/v1/contacts/{id}/persons",
        "/api/v1/contacts/{id}/persons-via-relationships",
        "/api/v1/contacts/{id}/persons/{person_id}",
        "/api/v1/contacts/{id}/relationships",
        "/api/v1/contacts/{id}/tags/{tag_id}",
        "/api/v1/contacts/{id}/time-entries",
        "/api/v1/contacts/{id}/vat-info",
        "/api/v1/credit-notes",
        "/api/v1/credit-notes/{id}",
        "/api/v1/credit-notes/{id}/apply",
        "/api/v1/credit-notes/{id}/cancel",
        "/api/v1/credit-notes/{id}/issue",
        "/api/v1/credit-notes/{id}/pdf",
        "/api/v1/credit-notes/{id}/xrechnung",
        "/api/v1/currencies",
        "/api/v1/currencies/{id}",
        "/api/v1/currency-exchanges",
        "/api/v1/dashboard",
        "/api/v1/dashboard/invoice-aging",
        "/api/v1/dashboard/monthly-expenses",
        "/api/v1/dashboard/monthly-revenue",
        "/api/v1/dashboard/overview",
        "/api/v1/dashboard/top-outstanding",
        "/api/v1/documents",
        "/api/v1/documents/{id}",
        "/api/v1/documents/{id}/accept",
        "/api/v1/documents/{id}/convert",
        "/api/v1/documents/{id}/pdf",
        "/api/v1/documents/{id}/reject",
        "/api/v1/documents/{id}/send",
        "/api/v1/dunning/automatic",
        "/api/v1/dunning/levels",
        "/api/v1/dunning/levels/{id}",
        "/api/v1/dunning/run",
        "/api/v1/dunning/pending",
        "/api/v1/dunning/old-fees",
        "/api/v1/dunning/old-fees/{entry_id}",
        "/api/v1/vat-returns",
        "/api/v1/vat-returns/{id}",
        "/api/v1/open-items/by-currency",
        "/api/v1/dunning/confirm",
        "/api/v1/invoices/{id}/balance",
        "/api/v1/invoices/{id}/waive-fees",
        "/api/v1/credit-notes/affected-invoices",
        "/api/v1/credit-notes/affected-invoices/{id}/settle",
        "/api/v1/exchange-rates",
        "/api/v1/exchange-rates/fetch-latest",
        "/api/v1/exchange-rates/for-date",
        "/api/v1/exchange-rates/latest",
        "/api/v1/exchange-rates/{id}",
        "/api/v1/expense-categories",
        "/api/v1/expense-categories/{id}",
        "/api/v1/expense-payments",
        "/api/v1/expense-payments/export",
        "/api/v1/expenses",
        "/api/v1/expenses/receipts/{id}",
        "/api/v1/expenses/receipts/{id}/download",
        "/api/v1/expenses/unrecorded",
        "/api/v1/expenses/unrecorded/preview",
        "/api/v1/expenses/{id}/book-payments",
        "/api/v1/expenses/{id}/book-payment",
        "/api/v1/expenses/{id}",
        "/api/v1/expenses/e-invoice",
        "/api/v1/expenses/{id}/e-invoice",
        "/api/v1/expenses/{id}/approve",
        "/api/v1/expenses/{id}/confirm-iban",
        "/api/v1/expenses/{id}/cancel",
        "/api/v1/expenses/{id}/correction",
        "/api/v1/expenses/{id}/correction/preview",
        "/api/v1/expenses/{id}/corrections",
        "/api/v1/expenses/vat-check",
        "/api/v1/expenses/{id}/vat-checked",
        "/api/v1/expenses/{id}/pay",
        "/api/v1/expenses/{id}/payment-details",
        "/api/v1/expenses/{id}/receipt",
        "/api/v1/expenses/{id}/receipts",
        "/api/v1/fiscal-years",
        "/api/v1/fiscal-years/{id}",
        "/api/v1/fiscal-years/{id}/annual-report",
        "/api/v1/fiscal-years/{id}/annual-report/finalize",
        "/api/v1/fiscal-years/{id}/annual-report/generate",
        "/api/v1/fiscal-years/{id}/annual-report/pdf",
        "/api/v1/fiscal-years/{id}/close",
        "/api/v1/fiscal-years/{id}/notes",
        "/api/v1/fiscal-years/{id}/notes/{section}",
        "/api/v1/fixed-assets",
        "/api/v1/fixed-assets/run-depreciation",
        "/api/v1/fixed-assets/{id}",
        "/api/v1/fixed-assets/{id}/schedule",
        "/api/v1/import/upload",
        "/api/v1/import/{id}/execute",
        "/api/v1/import/{id}/preview",
        "/api/v1/invoices",
        "/api/v1/invoices/from-time-entries",
        "/api/v1/invoices/{id}",
        "/api/v1/invoices/{id}/cancel",
        "/api/v1/invoices/{id}/dunning",
        "/api/v1/invoices/{id}/duplicate",
        "/api/v1/invoices/{id}/email",
        "/api/v1/invoices/{id}/pay",
        "/api/v1/invoices/{id}/payments",
        "/api/v1/invoices/{id}/pdf",
        "/api/v1/invoices/{id}/xrechnung",
        "/api/v1/invoices/{id}/preview",
        "/api/v1/invoices/{id}/send",
        "/api/v1/invoices/{id}/test-email",
        "/api/v1/journal",
        "/api/v1/journal/attachments/{id}",
        "/api/v1/journal/attachments/{id}/download",
        "/api/v1/journal/attachments/{id}/preview",
        "/api/v1/journal/bulk-post",
        "/api/v1/journal/reversed-twice",
        "/api/v1/journal/{id}",
        "/api/v1/journal/{id}/attachments",
        "/api/v1/journal/{id}/post",
        "/api/v1/journal/{id}/reverse",
        "/api/v1/project-files/{id}",
        "/api/v1/project-files/{id}/download",
        "/api/v1/project-items/{id}",
        "/api/v1/project-items/{id}/reorder",
        "/api/v1/project-milestones/{id}",
        "/api/v1/project-milestones/{id}/reach",
        "/api/v1/project-sub-statuses",
        "/api/v1/project-sub-statuses/{id}",
        "/api/v1/projects",
        "/api/v1/projects/{id}",
        "/api/v1/projects/{id}/activity-types",
        "/api/v1/projects/{id}/activity-types/{pat_id}",
        "/api/v1/projects/{id}/budget-analytics",
        "/api/v1/projects/{id}/files",
        "/api/v1/projects/{id}/items",
        "/api/v1/projects/{id}/members",
        "/api/v1/projects/{id}/members/{mid}",
        "/api/v1/projects/{id}/milestones",
        "/api/v1/projects/{id}/summary",
        "/api/v1/rate-functions",
        "/api/v1/rate-functions/{id}",
        "/api/v1/recurring-invoices",
        "/api/v1/recurring-invoices/trigger",
        "/api/v1/recurring-invoices/{id}",
        "/api/v1/reports/ap-aging",
        "/api/v1/reports/ar-aging",
        "/api/v1/reports/balance-sheet",
        "/api/v1/reports/cash-flow",
        "/api/v1/reports/cash-flow/monthly",
        "/api/v1/reports/ledger/{account_id}",
        "/api/v1/reports/notices",
        "/api/v1/reports/open-items",
        "/api/v1/reports/opening-bookings/{entry_id}",
        "/api/v1/reports/profit-loss",
        "/api/v1/reports/swiss-balance-sheet",
        "/api/v1/reports/swiss-income-statement",
        "/api/v1/reports/trial-balance",
        "/api/v1/reports/ustva",
        "/api/v1/reports/vat",
        "/api/v1/reports/vat/payment",
        "/api/v1/reports/vat/xml",
        "/api/v1/settings/books-lock",
        "/api/v1/settings/default-accounts",
        "/api/v1/shareholders",
        "/api/v1/shareholders/{id}",
        "/api/v1/templates",
        "/api/v1/templates/{id}",
        "/api/v1/templates/{id}/duplicate",
        "/api/v1/time-entries",
        "/api/v1/time-entries/{id}",
        "/api/v1/time-entries/{id}/transition",
        "/api/v1/timesheets",
        "/api/v1/timesheets/{id}",
        "/api/v1/timesheets/{id}/approve",
        "/api/v1/timesheets/{id}/reject",
        "/api/v1/timesheets/{id}/submit",
        "/api/v1/vat-rates",
        "/api/v1/vat-rates/{id}",
    ]),
    (Area::AdminManaged, &[
        "/api/v1/email-templates",
        "/api/v1/email-templates/{id}",
        "/api/v1/email-templates/{id}/preview",
        "/api/v1/payout-entries/{id}/mark-paid",
        "/api/v1/payroll-runs",
        "/api/v1/payroll-runs/{id}",
        "/api/v1/payroll-runs/{id}/approve",
        "/api/v1/payroll-runs/{id}/calculate",
        "/api/v1/payroll-runs/{id}/export-pain001",
        "/api/v1/payroll-runs/{id}/generate-payouts",
        "/api/v1/payroll-runs/{id}/mark-all-paid",
        "/api/v1/payroll-runs/{id}/pay",
        "/api/v1/payroll-runs/{id}/payout-entries",
        "/api/v1/payroll-runs/{id}/thirteenth/{employee_id}",
        "/api/v1/payroll-settings",
        "/api/v1/payroll-settings/{year}",
        "/api/v1/settings",
        "/api/v1/settings/logo",
        "/api/v1/payroll-debts",
        "/api/v1/payroll-debts/{employee_id}/repayments",
        "/api/v1/payroll-runs/{id}/set-off/{employee_id}",
        "/api/v1/payroll-corrections",
        "/api/v1/payroll-corrections/preview",
        "/api/v1/payroll-corrections/{correction_id}",
        "/api/v1/thirteenth-accrual",
        "/api/v1/thirteenth-accrual/catch-up",
    ]),
    (Area::Restricted, &[
        "/api/v1/audit-log",
        "/api/v1/employees",
        "/api/v1/employees/{id}",
        "/api/v1/employees/{id}/access",
        "/api/v1/employees/{id}/leaves",
        "/api/v1/employees/{id}/leaves/{leave_id}",
        "/api/v1/payroll-runs/{id}/payslip/{employee_id}",
        "/api/v1/payroll-runs/{id}/payslips",
        "/api/v1/salary-certificates/{year}",
        "/api/v1/salary-certificates/{year}/zip",
        "/api/v1/salary-certificates/{year}/{employee_id}/pdf",
    ]),
    (Area::AdminOnly, &[
        "/api/v1/roles",
        "/api/v1/settings/email",
        "/api/v1/settings/email/provided",
        "/api/v1/settings/email/test",
        "/api/v1/setup/company",
        "/api/v1/users",
        "/api/v1/users/{id}",
        "/api/v1/users/{id}/invitation",
        "/api/v1/users/{id}/password",
    ]),
];

/// Everything an employee may call besides `Area::Own`: lookups for the time
/// and expense forms, then their own time entries, timesheets and expenses.
pub const EMPLOYEE_ROUTES: &[(Method, &str)] = &[
    (Method::GET, "/api/v1/settings"),
    (Method::GET, "/api/v1/projects"),
    (Method::GET, "/api/v1/projects/{id}/activity-types"),
    (Method::GET, "/api/v1/projects/{id}/items"),
    (Method::GET, "/api/v1/activity-types"),
    (Method::GET, "/api/v1/expense-categories"),
    (Method::GET, "/api/v1/currencies"),
    (Method::GET, "/api/v1/vat-rates"),
    // Own records only, checked in the handlers
    (Method::GET, "/api/v1/time-entries"),
    (Method::POST, "/api/v1/time-entries"),
    (Method::GET, "/api/v1/time-entries/{id}"),
    (Method::PUT, "/api/v1/time-entries/{id}"),
    (Method::DELETE, "/api/v1/time-entries/{id}"),
    (Method::PUT, "/api/v1/time-entries/{id}/transition"),
    (Method::GET, "/api/v1/timesheets"),
    (Method::POST, "/api/v1/timesheets"),
    (Method::GET, "/api/v1/timesheets/{id}"),
    (Method::PUT, "/api/v1/timesheets/{id}"),
    (Method::DELETE, "/api/v1/timesheets/{id}"),
    (Method::POST, "/api/v1/timesheets/{id}/submit"),
    (Method::GET, "/api/v1/expenses"),
    (Method::POST, "/api/v1/expenses"),
    (Method::GET, "/api/v1/expenses/{id}"),
    (Method::PUT, "/api/v1/expenses/{id}"),
    (Method::DELETE, "/api/v1/expenses/{id}"),
    (Method::GET, "/api/v1/expenses/{id}/receipt"),
    (Method::POST, "/api/v1/expenses/{id}/receipt"),
    (Method::GET, "/api/v1/expenses/{id}/receipts"),
    (Method::POST, "/api/v1/expenses/{id}/receipts"),
    (Method::GET, "/api/v1/expenses/receipts/{id}/download"),
    (Method::DELETE, "/api/v1/expenses/receipts/{id}"),
];

/// POST routes that only read: an export and a preview.
pub const READ_ONLY_POSTS: &[&str] = &[
    "/api/v1/email-templates/{id}/preview",
    "/api/v1/reports/vat/xml",
];

pub(crate) fn is_read(method: &Method, path: &str) -> bool {
    method == Method::GET || method == Method::HEAD || READ_ONLY_POSTS.contains(&path)
}

pub fn area_of(path: &str) -> Option<Area> {
    ROUTES
        .iter()
        .find(|(_, paths)| paths.contains(&path))
        .map(|(area, _)| *area)
}

pub fn is_allowed(role: UserRole, method: &Method, path: &str) -> bool {
    if role == UserRole::Admin {
        return true;
    }
    let method = if method == Method::HEAD { &Method::GET } else { method };
    let read = is_read(method, path);
    area_of(path).is_some_and(|area| area.allows(role, read))
        || (role == UserRole::User
            && EMPLOYEE_ROUTES.iter().any(|(m, p)| m == method && *p == path))
}

/// Middleware: refuse what the caller's role may not do. Runs after
/// `auth_middleware`.
pub async fn enforce_access(request: Request, next: Next) -> Result<Response, AppError> {
    let claims = get_claims(&request)?;
    let path = request.extensions().get::<MatchedPath>().map_or("", MatchedPath::as_str);

    if let Some(key) = request.extensions().get::<KeyAccess>() {
        key_allows(*key, request.method(), path)?;
    }
    if !is_allowed(claims.role, request.method(), path) {
        return Err(AppError::Forbidden("Your role does not allow this".to_string()));
    }
    Ok(next.run(request).await)
}
