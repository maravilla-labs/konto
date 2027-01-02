//! A migrated in-memory database behind the real router, with one user per role.

use std::future::Future;
use std::sync::{Arc, Once};

use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use konto_api::state::AppState;
use konto_common::config::AppConfig;
use konto_common::enums::UserRole;
use konto_core::services::storage::local::LocalStorage;
use konto_db::entities::user;
use konto_server::startup::{build_app, build_state};
use sea_orm::{ActiveModelTrait, ConnectOptions, Database, DatabaseConnection, Set};
use serde_json::{json, Value};
use tower::ServiceExt;

pub const ADMIN: &str = "u-admin";
pub const ACCOUNTANT: &str = "u-accountant";
pub const AUDITOR: &str = "u-auditor";
pub const EMPLOYEE: &str = "u-employee";
pub const COLLEAGUE: &str = "u-colleague";

pub struct App {
    pub router: Router,
    pub state: AppState,
}

/// Run a test on a large stack; the router's types are deep in debug builds.
pub fn run<F: Future<Output = ()>>(test: impl FnOnce() -> F + Send + 'static) {
    static CWD: Once = Once::new();
    // Uploads are written relative to the working directory.
    CWD.call_once(|| {
        let dir = std::env::temp_dir().join(format!("konto-roles-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("uploads/avatars")).unwrap();
        std::fs::create_dir_all(dir.join("uploads/receipts")).unwrap();
        std::env::set_current_dir(dir).unwrap();
    });
    let thread = std::thread::Builder::new().stack_size(16 * 1024 * 1024).spawn(move || {
        tokio::runtime::Runtime::new().unwrap().block_on(test());
    });
    if let Err(panic) = thread.unwrap().join() {
        std::panic::resume_unwind(panic);
    }
}

pub async fn app() -> App {
    let mut opts = ConnectOptions::new("sqlite::memory:");
    opts.max_connections(1);
    app_on(Database::connect(opts).await.unwrap()).await
}

/// The same on a database of the caller.
pub async fn app_on(db: DatabaseConnection) -> App {
    // Shows what the server logs about an answer of 500.
    let _ = tracing_subscriber::fmt().with_max_level(tracing::Level::ERROR).with_test_writer().try_init();
    let config = AppConfig {
        database_url: String::new(),
        jwt_secret: "test".into(),
        jwt_access_expires_secs: 900,
        jwt_refresh_expires_secs: 3600,
        server_host: String::new(),
        server_port: 0,
        cors_origin: "http://localhost".into(),
    };
    let storage = Arc::new(LocalStorage::new("storage"));
    let state = build_state(&config, storage, db).await.unwrap();

    for (id, role) in [
        (ADMIN, "role-admin"),
        (ACCOUNTANT, "role-accountant"),
        (AUDITOR, "role-auditor"),
        (EMPLOYEE, "role-employee"),
        (COLLEAGUE, "role-employee"),
    ] {
        let now = chrono::Utc::now().naive_utc();
        user::ActiveModel {
            id: Set(id.into()),
            email: Set(format!("{id}@example.com")),
            password_hash: Set("-".into()),
            full_name: Set(id.into()),
            language: Set("en".into()),
            avatar_url: Set(None),
            employee_id: Set(None),
            role_id: Set(role.into()),
            is_active: Set(true),
            created_at: Set(now),
            updated_at: Set(now),
        }
        .insert(&state.db)
        .await
        .unwrap();
    }
    App { router: build_app(state.clone(), &config.cors_origin), state }
}

impl App {
    /// The token says "admin" for everybody: the server must use the role in
    /// the database instead.
    pub fn token(&self, user: &str) -> String {
        self.state.jwt.create_access_token(user, "", UserRole::Admin).unwrap()
    }

    pub async fn send(&self, request: Request<Body>) -> (StatusCode, Vec<u8>) {
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        (status, to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec())
    }

    pub async fn call(
        &self,
        user: &str,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut request = Request::builder().method(method).uri(format!("/api/v1{path}"));
        if !user.is_empty() {
            request = request.header(header::AUTHORIZATION, format!("Bearer {}", self.token(user)));
        }
        let body = match body {
            Some(json) => {
                request = request.header(header::CONTENT_TYPE, "application/json");
                Body::from(json.to_string())
            }
            None => Body::empty(),
        };
        let (status, bytes) = self.send(request.body(body).unwrap()).await;
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    pub async fn status(&self, user: &str, method: Method, path: &str) -> StatusCode {
        self.call(user, method, path, None).await.0
    }

    /// Create a record and return its id.
    pub async fn create(&self, user: &str, path: &str, body: Value) -> String {
        let (status, json) = self.call(user, Method::POST, path, Some(body)).await;
        assert!(status.is_success(), "POST {path} as {user}: {status} {json}");
        json["id"].as_str().unwrap().to_string()
    }

    /// An open fiscal year for the assistants' tasks.
    pub async fn create_year(&self) {
        let year = json!({ "name": "2031", "start_date": "2031-01-01", "end_date": "2031-12-31" });
        self.create(ADMIN, "/fiscal-years", year).await;
    }

    pub async fn upload(&self, user: &str, path: &str, file: &str) -> (StatusCode, Value) {
        self.upload_bytes(user, path, file, b"%PDF-1.4 receipt").await
    }

    pub async fn upload_text(&self, user: &str, path: &str, file: &str, text: &str) -> (StatusCode, Value) {
        self.upload_bytes(user, path, file, text.as_bytes()).await
    }

    pub async fn upload_bytes(&self, user: &str, path: &str, file: &str, data: &[u8]) -> (StatusCode, Value) {
        let head = format!(
            "--X\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{file}\"\r\n\
             Content-Type: application/pdf\r\n\r\n"
        );
        let body = [head.as_bytes(), data, b"\r\n--X--\r\n"].concat();
        let request = Request::post(format!("/api/v1{path}"))
            .header(header::AUTHORIZATION, format!("Bearer {}", self.token(user)))
            .header(header::CONTENT_TYPE, "multipart/form-data; boundary=X")
            .body(Body::from(body))
            .unwrap();
        let (status, bytes) = self.send(request).await;
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }
}

pub fn expense() -> Value {
    json!({ "description": "Train ticket", "amount": "42.00", "currency_id": "cur-chf",
            "expense_date": "2027-01-10" })
}

pub fn time_entry() -> Value {
    json!({ "date": "2027-01-10", "actual_minutes": 60, "description": "Work" })
}

pub fn timesheet() -> Value {
    json!({ "period_start": "2027-01-01", "period_end": "2027-01-31" })
}
