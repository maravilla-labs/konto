use std::collections::BTreeSet;

use axum::http::{Method, StatusCode};
use konto_core::auth::rbac::Area;
use konto_server::access::{area_of, EMPLOYEE_ROUTES, READ_ONLY_POSTS, ROUTES};

use crate::harness::*;

const METHODS: [Method; 5] =
    [Method::GET, Method::POST, Method::PUT, Method::DELETE, Method::PATCH];

/// Every path literal in router.rs, however the call is wrapped.
fn declared_paths() -> BTreeSet<&'static str> {
    let calls: Vec<&str> =
        include_str!("../../src/router.rs").split(".route(").skip(1).collect();
    calls
        .iter()
        .map(|call| {
            let call = call.trim_start();
            assert!(call.starts_with('"'), "write the path as a literal: {call:.60}");
            call[1..].split('"').next().unwrap()
        })
        .collect()
}

fn request_path(route: &str) -> String {
    let filled: Vec<&str> =
        route.split('/').map(|s| if s.starts_with('{') { "none" } else { s }).collect();
    filled.join("/").replace("/api/v1", "")
}

/// Fails when a route is added without saying who may call it.
#[test]
fn every_route_declares_its_access() {
    let declared = declared_paths();
    let listed: Vec<&str> = ROUTES.iter().flat_map(|(_, p)| p.iter().copied()).collect();
    let unique: BTreeSet<&str> = listed.iter().copied().collect();

    let missing: Vec<_> = declared.difference(&unique).collect();
    assert!(missing.is_empty(), "add these routes to ROUTES in access.rs: {missing:?}");
    let stale: Vec<_> = unique.difference(&declared).collect();
    assert!(stale.is_empty(), "in access.rs but not in router.rs: {stale:?}");
    assert_eq!(listed.len(), unique.len(), "a path is listed twice in access.rs");

    let public: Vec<_> = declared.iter().filter(|p| area_of(p) == Some(Area::Public)).collect();
    assert_eq!(public.len(), 5, "think twice before opening a route to the world: {public:?}");

    let extra = EMPLOYEE_ROUTES.iter().map(|(_, p)| p).chain(READ_ONLY_POSTS);
    for path in extra {
        assert!(declared.contains(path), "{path} is not in router.rs");
    }
    // Routes may only be added in router.rs, where this test sees them.
    let router = include_str!("../../src/router.rs");
    for other in [".nest(", ".nest_service(", ".route_service(", ".fallback"] {
        assert!(!router.contains(other), "{other} is not covered by the access table");
    }
}

#[test]
fn nothing_but_public_routes_works_without_login() {
    run(|| async {
        let app = app().await;
        for path in declared_paths() {
            if matches!(area_of(path), Some(Area::Public)) {
                continue;
            }
            for method in METHODS {
                let status = app.status("", method.clone(), &request_path(path)).await;
                assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {path}");
            }
        }
    });
}

/// Nothing outside the short employee list is reachable, whatever the method.
#[test]
fn employee_reaches_only_listed_routes() {
    run(|| async {
        let app = app().await;
        for path in declared_paths() {
            if matches!(area_of(path), Some(Area::Public | Area::Own)) {
                continue;
            }
            for method in METHODS {
                let listed = EMPLOYEE_ROUTES.contains(&(method.clone(), path));
                let status = app.status(EMPLOYEE, method.clone(), &request_path(path)).await;
                assert_eq!(status != StatusCode::FORBIDDEN, listed, "{method} {path}: {status}");
            }
        }
    });
}

#[test]
fn auditor_reads_everything_but_admin_routes_and_writes_nothing() {
    run(|| async {
        let app = app().await;
        for path in declared_paths() {
            let area = area_of(path).unwrap();
            if matches!(area, Area::Public | Area::Own) {
                continue;
            }
            for method in METHODS {
                if method != Method::GET && READ_ONLY_POSTS.contains(&path) {
                    continue; // in the table below
                }
                let status = app.status(AUDITOR, method.clone(), &request_path(path)).await;
                let expected = method == Method::GET && area != Area::AdminOnly;
                assert_eq!(status != StatusCode::FORBIDDEN, expected, "{method} {path}: {status}");
            }
        }
    });
}

/// Expectations written out by hand, independent of the access table.
#[test]
fn representative_routes_per_role() {
    const G: Method = Method::GET;
    const P: Method = Method::POST;
    const U: Method = Method::PUT;
    const D: Method = Method::DELETE;
    // method, path, accountant, auditor, employee
    let table: &[(Method, &str, bool, bool, bool)] = &[
        (G, "/auth/me", true, true, true),
        (G, "/auth/me/payslips", true, true, true),
        (G, "/accounts", true, true, false),
        (P, "/accounts", true, false, false),
        (P, "/journal", true, false, false),
        (P, "/journal/none/post", true, false, false),
        (P, "/journal/none/reverse", true, false, false),
        (G, "/invoices", true, true, false),
        (P, "/invoices/none/pay", true, false, false),
        (G, "/invoices/none/pdf", true, true, false),
        (G, "/contacts", true, true, false),
        (D, "/contacts/none", true, false, false),
        (G, "/projects", true, true, true),
        (G, "/projects/none", true, true, false),
        (D, "/projects/none", true, false, false),
        (G, "/dashboard", true, true, false),
        (G, "/reports/trial-balance", true, true, false),
        (P, "/reports/vat/payment", true, false, false),
        (P, "/reports/vat/xml", true, true, false),
        (P, "/fiscal-years/none/close", true, false, false),
        (P, "/import/upload", true, false, false),
        (P, "/expenses/none/approve", true, false, false),
        (P, "/expenses/none/pay", true, false, false),
        (P, "/timesheets/none/approve", true, false, false),
        (P, "/timesheets/none/reject", true, false, false),
        (G, "/payroll-runs", true, true, false),
        (G, "/payroll-runs/none", true, true, false),
        (P, "/payroll-runs/none/approve", false, false, false),
        (G, "/payroll-runs/none/payslips", false, true, false),
        (G, "/payroll-runs/none/payslip/none", false, true, false),
        (G, "/salary-certificates/2027", false, true, false),
        (G, "/employees", false, true, false),
        (P, "/employees", false, false, false),
        (P, "/employees/none/access", false, false, false),
        (G, "/audit-log", false, true, false),
        (G, "/settings", true, true, true),
        (U, "/settings", false, false, false),
        (P, "/settings/logo", false, false, false),
        (G, "/settings/email", false, false, false),
        (G, "/settings/email/provided", false, false, false),
        (U, "/setup/company", false, false, false),
        (U, "/settings/email", false, false, false),
        (G, "/users", false, false, false),
        (P, "/users", false, false, false),
        (U, "/users/u-admin/password", false, false, false),
        (G, "/users/u-admin/invitation", false, false, false),
        (G, "/roles", false, false, false),
        (P, "/email-templates/none/preview", true, true, false),
        (U, "/email-templates/none", false, false, false),
    ];
    run(move || async move {
        let app = app().await;
        for (method, path, accountant, auditor, employee) in table {
            for (user, allowed) in [
                (ADMIN, true),
                (ACCOUNTANT, *accountant),
                (AUDITOR, *auditor),
                (EMPLOYEE, *employee),
            ] {
                let status = app.status(user, method.clone(), path).await;
                assert_eq!(status != StatusCode::FORBIDDEN, allowed, "{user} {method} {path}: {status}");
            }
        }
    });
}

#[test]
fn head_requests_follow_the_rules_for_get() {
    run(|| async {
        let app = app().await;
        assert_eq!(app.status(EMPLOYEE, Method::HEAD, "/employees").await, StatusCode::FORBIDDEN);
        assert_eq!(app.status(EMPLOYEE, Method::HEAD, "/projects").await, StatusCode::OK);
    });
}
