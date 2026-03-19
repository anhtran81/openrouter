use async_trait::async_trait;
use netlink_packet_route::route::RouteProtocol;
use rtnetlink::{new_connection, Handle, RouteMessageBuilder};
use std::net::Ipv4Addr;
use ipnetwork::Ipv4Network;
use crate::fib::FibSink;

/// Production FibSink that installs/removes routes via Linux Netlink (rtnetlink 0.20).
/// Must be constructed inside a Tokio async context (e.g., inside Router::run()).
pub struct NetlinkFib {
    handle: Handle,
}

impl NetlinkFib {
    /// Create a new NetlinkFib. Spawns the Netlink connection task on the current Tokio runtime.
    /// Must be called inside an async context.
    pub fn new() -> anyhow::Result<Self> {
        let (connection, handle, _) = new_connection()?;
        tokio::spawn(connection);
        Ok(Self { handle })
    }
}

#[async_trait]
impl FibSink for NetlinkFib {
    async fn add_route(&mut self, prefix: Ipv4Network, gateway: Ipv4Addr) -> anyhow::Result<()> {
        let route = RouteMessageBuilder::<Ipv4Addr>::new()
            .destination_prefix(prefix.ip(), prefix.prefix())
            .gateway(gateway)
            .protocol(RouteProtocol::Bgp)
            .build();
        self.handle
            .route()
            .add(route)
            .execute()
            .await
            .map_err(|e| anyhow::anyhow!(
                "RTM_NEWROUTE failed for {}/{}: {}",
                prefix.ip(), prefix.prefix(), e
            ))
    }

    async fn del_route(&mut self, prefix: Ipv4Network, gateway: Ipv4Addr) -> anyhow::Result<()> {
        let route = RouteMessageBuilder::<Ipv4Addr>::new()
            .destination_prefix(prefix.ip(), prefix.prefix())
            .gateway(gateway)
            .protocol(RouteProtocol::Bgp)
            .build();
        self.handle
            .route()
            .del(route)
            .execute()
            .await
            .map_err(|e| anyhow::anyhow!(
                "RTM_DELROUTE failed for {}/{}: {}",
                prefix.ip(), prefix.prefix(), e
            ))
    }
}
