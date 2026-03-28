pub(crate) mod task;

pub(crate) mod netlink;

use async_trait::async_trait;

/// FibSink abstracts the kernel FIB (forwarding table) so that
/// reconcile logic can be tested without Netlink syscalls.
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub(crate) trait FibSink: Send + 'static {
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

/// FibSinkV6 abstracts the IPv6 kernel FIB so that reconcile logic can be
/// tested without Netlink syscalls. The `oif` parameter carries the output
/// interface index required for link-local next-hops (fe80::/10).
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub(crate) trait FibSinkV6: Send + 'static {
    async fn add_route_v6(
        &mut self,
        prefix: ipnetwork::Ipv6Network,
        gateway: std::net::Ipv6Addr,
        oif: Option<u32>,
    ) -> anyhow::Result<()>;

    async fn del_route_v6(
        &mut self,
        prefix: ipnetwork::Ipv6Network,
        gateway: std::net::Ipv6Addr,
    ) -> anyhow::Result<()>;
}

pub(crate) use task::{FibCommand, FibCommandV6, FibSyncTask, FibSyncTaskV6};
