use async_trait::async_trait;
use netlink_packet_route::route::RouteProtocol;
use rtnetlink::{new_connection, Handle, RouteMessageBuilder};
use std::net::{Ipv4Addr, Ipv6Addr};
use ipnetwork::{Ipv4Network, Ipv6Network};
use crate::fib::{FibSink, FibSinkV6};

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

/// Production FibSinkV6 that installs/removes IPv6 routes via Linux Netlink.
/// Link-local next-hops (fe80::/10) require an output interface index (oif).
pub struct NetlinkFibV6 {
    handle: Handle,
}

impl NetlinkFibV6 {
    /// Create a new NetlinkFibV6. Spawns the Netlink connection task on the current Tokio runtime.
    /// Must be called inside an async context.
    pub fn new() -> anyhow::Result<Self> {
        let (connection, handle, _) = new_connection()?;
        tokio::spawn(connection);
        Ok(Self { handle })
    }
}

#[async_trait]
impl FibSinkV6 for NetlinkFibV6 {
    async fn add_route_v6(
        &mut self,
        prefix: Ipv6Network,
        gateway: Ipv6Addr,
        oif: Option<u32>,
    ) -> anyhow::Result<()> {
        let builder = RouteMessageBuilder::<Ipv6Addr>::new()
            .destination_prefix(prefix.ip(), prefix.prefix())
            .gateway(gateway)
            .protocol(RouteProtocol::Bgp);
        let builder = if let Some(idx) = oif {
            builder.output_interface(idx)
        } else {
            builder
        };
        let route = builder.build();
        self.handle
            .route()
            .add(route)
            .execute()
            .await
            .map_err(|e| anyhow::anyhow!(
                "RTM_NEWROUTE (v6) failed for {}/{}: {}",
                prefix.ip(), prefix.prefix(), e
            ))
    }

    async fn del_route_v6(
        &mut self,
        prefix: Ipv6Network,
        gateway: Ipv6Addr,
    ) -> anyhow::Result<()> {
        let route = RouteMessageBuilder::<Ipv6Addr>::new()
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
                "RTM_DELROUTE (v6) failed for {}/{}: {}",
                prefix.ip(), prefix.prefix(), e
            ))
    }
}
