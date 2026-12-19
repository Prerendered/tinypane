// The one integration-test binary of this crate; every test file under tests/ is a module of it.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod constants;
mod engine;
mod features;
mod flows;
mod main_test;
mod platform;
mod smoke_test;
mod tools;
mod types;
