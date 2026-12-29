//! Sends with an API key of Resend or Brevo. The addresses are fixed here, so a
//! key never goes anywhere else.
//! <https://resend.com/docs/api-reference/emails/send-email>,
//! <https://developers.brevo.com/reference/send-transac-email>

use std::time::Duration;

use base64::{engine::general_purpose::STANDARD, Engine};
use konto_common::error::AppError;
use konto_db::entities::email_setting;
use lettre::message::Mailbox;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::{redirect::Policy, Client, Response, StatusCode};
use serde_json::{json, Value};

use super::mail_provider::{Email, Problem, Provider};
use super::{mail_smtp, mail_unclear};

/// Of the whole request, with the attachments in Base64.
const RESEND_MAX: usize = 40_000_000;
const BREVO_MAX: usize = 20_000_000;
/// Longest sender name Brevo takes.
const BREVO_NAME: usize = 70;

pub async fn send(settings: &email_setting::Model, provider: Provider, email: &Email<'_>) -> Result<(), AppError> {
    let from = mail_smtp::sender(settings)?;
    let to = mail_smtp::mailbox(email.to, "to address")?;
    let other = |address: &Option<String>, what| {
        address.as_deref().filter(|a| !a.is_empty()).map(|a| mail_smtp::mailbox(a, what)).transpose()
    };
    let reply_to = other(&settings.reply_to_email, "reply-to")?;
    let bcc = other(&settings.bcc_email, "BCC")?;

    let same = [provider.as_str(), &from.to_string(), &to.to_string(), email.subject, email.body].join("\n");
    let (id, again) = mail_unclear::id(&same);
    let mut headers = HeaderMap::new();
    let (path, body, limit) = match provider {
        Provider::Brevo => ("/smtp/email", brevo(&from, &to, reply_to, bcc, email, &id), BREVO_MAX),
        _ => {
            let id = HeaderValue::from_str(&id).map_err(|e| AppError::Internal(e.to_string()))?;
            headers.insert("Idempotency-Key", id);
            ("/emails", resend(&from, &to, reply_to, bcc, email), RESEND_MAX)
        }
    };
    let body = body.to_string();
    if body.len() > limit {
        return Err(Problem::TooLarge.into());
    }

    let client = client(provider, &settings.smtp_password)?;
    let url = format!("{}{path}", base(provider));
    let mut tries = 0;
    loop {
        tries += 1;
        let request = client.post(&url).headers(headers.clone());
        let request = request.header("Content-Type", "application/json").body(body.clone());
        let answer = match request.send().await {
            Ok(answer) => answer,
            Err(e) if e.is_connect() => return Err(Problem::Unreachable.into()),
            Err(_) => {
                mail_unclear::remember(same, id);
                return Err(Problem::Unclear.into());
            }
        };
        if answer.status().is_success() {
            mail_unclear::forget(&same);
            return Ok(());
        }
        let wait = seconds(&answer);
        match refusal(provider, answer).await {
            // The earlier attempt did arrive.
            None if again => {
                mail_unclear::forget(&same);
                return Ok(());
            }
            None => return Err(Problem::Unclear.into()),
            // Refused before anything was sent, so trying again is safe.
            Some(Problem::Busy) if tries < 3 => tokio::time::sleep(wait).await,
            Some(problem) => return Err(problem.into()),
        }
    }
}

/// Brevo accepts emails from unknown senders and drops them later. So this asks
/// first; if that is not possible, sending has to show it.
pub async fn check_sender(settings: &email_setting::Model) -> Result<(), AppError> {
    let client = client(Provider::Brevo, &settings.smtp_password)?;
    let read = async |path: &str| -> Option<Value> {
        let answer = client.get(format!("{}{path}", base(Provider::Brevo))).send().await.ok()?;
        answer.error_for_status().ok()?.json().await.ok()
    };
    let from = settings.from_email.trim().to_lowercase();
    let is = |value: &Value, expected: &str| value.as_str().is_some_and(|v| v.to_lowercase() == expected);
    let Some(senders) = read("/senders").await else { return Ok(()) };
    let Some(senders) = senders["senders"].as_array() else { return Ok(()) };
    if senders.iter().any(|s| s["active"] == true && is(&s["email"], &from)) {
        return Ok(());
    }
    let Some(found) = read("/senders/domains").await else { return Ok(()) };
    let Some(domains) = found["domains"].as_array() else { return Ok(()) };
    let domain = from.rsplit('@').next().unwrap_or_default();
    let known = domains.iter().any(|d| d["authenticated"] == true && is(&d["domain_name"], domain));
    let more = found["total_pages"].as_u64().is_some_and(|pages| pages > 1);
    if known || more { Ok(()) } else { Err(Problem::Sender.into()) }
}

fn resend(from: &Mailbox, to: &Mailbox, reply_to: Option<Mailbox>, bcc: Option<Mailbox>, email: &Email<'_>) -> Value {
    let mut body = json!({
        "from": from.to_string(), "to": [to.to_string()],
        "subject": one_line(email.subject), "text": email.body,
    });
    if let Some(reply_to) = reply_to {
        body["reply_to"] = json!(reply_to.to_string());
    }
    if let Some(bcc) = bcc {
        body["bcc"] = json!([bcc.to_string()]);
    }
    if !email.attachments.is_empty() {
        body["attachments"] = files(email, "filename");
    }
    body
}

fn brevo(from: &Mailbox, to: &Mailbox, reply_to: Option<Mailbox>, bcc: Option<Mailbox>, email: &Email<'_>, id: &str) -> Value {
    let person = |m: &Mailbox| match m.name.as_deref().map(one_line).filter(|n| !n.is_empty()) {
        Some(name) => json!({ "email": m.email.to_string(), "name": name.chars().take(BREVO_NAME).collect::<String>() }),
        None => json!({ "email": m.email.to_string() }),
    };
    let mut body = json!({
        "sender": person(from), "to": [person(to)],
        "subject": one_line(email.subject), "textContent": email.body,
        // Brevo's documentation requires this one.
        "htmlContent": html(email.body),
        "headers": { "idempotencyKey": id },
    });
    if let Some(reply_to) = reply_to {
        body["replyTo"] = person(&reply_to);
    }
    if let Some(bcc) = bcc {
        body["bcc"] = json!([person(&bcc)]);
    }
    if !email.attachments.is_empty() {
        body["attachment"] = files(email, "name");
    }
    body
}

fn files(email: &Email<'_>, name: &str) -> Value {
    email.attachments.iter().map(|(file, data)| json!({ name: file, "content": STANDARD.encode(data) })).collect()
}

fn html(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let lines: Vec<_> = text.lines().collect();
    format!("<!DOCTYPE html><html><body><p>{}</p></body></html>", lines.join("<br>\n"))
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn client(provider: Provider, key: &str) -> Result<Client, AppError> {
    let (name, value) = match provider {
        Provider::Brevo => ("api-key", key.to_string()),
        _ => ("authorization", format!("Bearer {key}")),
    };
    let mut value = HeaderValue::from_str(&value).map_err(|_| Problem::Key)?;
    value.set_sensitive(true);
    let mut headers = HeaderMap::new();
    headers.insert(HeaderName::from_static(name), value);
    Client::builder()
        .default_headers(headers)
        .user_agent("maravilla-konto")
        .https_only(!cfg!(test))
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(90))
        .build()
        .map_err(|_| AppError::Internal("Could not prepare the connection to the email provider".into()))
}

fn seconds(answer: &Response) -> Duration {
    let wait = answer.headers().get("retry-after").and_then(|v| v.to_str().ok()?.parse().ok());
    Duration::from_secs(wait.unwrap_or(1).clamp(1, 5))
}

/// `None`: it already has an email with this id.
async fn refusal(provider: Provider, answer: Response) -> Option<Problem> {
    let status = answer.status();
    let body: Value = answer.json().await.unwrap_or_default();
    let code = body[if provider == Provider::Brevo { "code" } else { "name" }].as_str().unwrap_or_default();
    let text = body["message"].as_str().unwrap_or_default().to_lowercase();
    let problem = match (status.as_u16(), code) {
        (_, "invalid_idempotent_request") => None,
        (_, "duplicate_parameter" | "duplicate_request") if provider == Provider::Brevo => None,
        (_, "concurrent_idempotent_requests") | (500.., _) => Some(Problem::Unclear),
        (_, "daily_quota_exceeded" | "monthly_quota_exceeded" | "not_enough_credits") | (402, _) => Some(Problem::Quota),
        (429, _) => Some(Problem::Busy),
        (413, _) => Some(Problem::TooLarge),
        (401, _) if text.contains("ip address") => Some(Problem::Address),
        (401, _) | (_, "restricted_api_key" | "suspended_api_key" | "invalid_permission") => Some(Problem::Key),
        (400, _) if text.contains("api key") => Some(Problem::Key),
        (_, "account_under_validation" | "permission_denied") => Some(Problem::Account),
        (403, _) if provider == Provider::Resend => Some(Problem::Sender),
        (403, _) => Some(Problem::Account),
        (400, _) if text.contains("sender") => Some(Problem::Sender),
        _ => Some(Problem::Refused),
    };
    // The message may repeat the key, the code cannot.
    let known = code.len() < 40 && code.chars().all(|c| c.is_ascii_lowercase() || c == '_');
    log(provider, status, if known { code } else { "" });
    problem
}

fn log(provider: Provider, status: StatusCode, code: &str) {
    tracing::warn!("{} did not take an email: {} {code}", provider.as_str(), status.as_u16());
}

#[cfg(not(test))]
fn base(provider: Provider) -> &'static str {
    match provider {
        Provider::Brevo => "https://api.brevo.com/v3",
        _ => "https://api.resend.com",
    }
}

#[cfg(test)]
use super::mail_fakes::base;
