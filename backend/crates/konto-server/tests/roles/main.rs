//! Role enforcement, tested with real HTTP requests to the whole application.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod api_keys;
mod assistant_access;
mod assistant_money;
mod assistant_work;
mod catalogue;
mod harness;
mod ownership;
mod payments;
mod invoices;
mod mcp;
mod routes;
mod schemas;
mod session;
mod settings;
mod swiss_today;
mod users;
