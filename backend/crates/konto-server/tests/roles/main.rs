//! Role enforcement, tested with real HTTP requests to the whole application.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod api_keys;
mod assistant_access;
mod assistant_money;
mod assistant_work;
mod bank;
mod bank_older;
mod bank_salary;
mod camt;
mod catalogue;
mod clearing;
mod harness;
mod ownership;
mod payments;
mod invoices;
mod correction;
mod correction_returns;
mod reversal;
mod vat_abroad;
mod expense_books;
mod journal_vat;
mod mcp;
mod open_items;
mod open_sums;
mod receipts;
mod reminders;
mod reversed_bookings;
mod routes;
mod schemas;
mod session;
mod settings;
mod swiss_only;
mod swiss_today;
mod users;
