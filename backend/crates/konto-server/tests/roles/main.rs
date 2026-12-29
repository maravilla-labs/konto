//! Role enforcement, tested with real HTTP requests to the whole application.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod api_keys;
mod harness;
mod ownership;
mod payments;
mod invoices;
mod mcp;
mod routes;
mod session;
mod users;
