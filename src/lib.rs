// Protocol implementation items are used by the binary (src/main.rs) which includes
// these modules directly. The library crate has no entry point that exercises all items,
// so dead_code would fire incorrectly on protocol-complete implementations.
#![allow(dead_code)]

pub(crate) mod bfd;
pub mod bgp;
pub(crate) mod config;
pub(crate) mod decision;
pub(crate) mod fib;
pub(crate) mod gr_state;
pub(crate) mod gtsm;
pub mod management;
pub(crate) mod peer_manager;
pub(crate) mod policy;
pub(crate) mod rib;
pub(crate) mod router;
pub(crate) mod rpki;
pub(crate) mod session;
pub(crate) mod tcp_md5;
