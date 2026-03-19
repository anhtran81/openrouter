pub mod task;

// netlink.rs will be created in Plan 02 — declare module but defer implementation
// pub mod netlink;

use async_trait::async_trait;

/// FibSink abstracts the kernel FIB (forwarding table) so that
/// reconcile logic can be tested without Netlink syscalls.
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait FibSink: Send + 'static {
    async fn add_route(
        &mut self,
        prefix: ipnetwork::Ipv4Network,
        gateway: std::net::Ipv4Addr,
    ) -> anyhow::Result<()>;

    async fn del_route(
        &mut self,
        prefix: ipnetwork::Ipv4Network,
        gateway: std::net::Ipv4Addr,
    ) -> anyhow::Result<()>;
}

pub use task::{FibCommand, FibSyncTask};
