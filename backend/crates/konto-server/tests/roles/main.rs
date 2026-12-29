//! Role enforcement, tested with real HTTP requests to the whole application.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod harness;
mod ownership;
mod payments;
mod preview;
mod routes;
mod session;
mod users;
