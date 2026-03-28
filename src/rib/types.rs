use crate::bgp::attributes::{AsPath, AsPathSegment, Origin, PathAttribute};
use crate::rpki::types::ValidationState;
use ipnetwork::{Ipv4Network, Ipv6Network};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Instant;

/// Whether this route was received via eBGP or iBGP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RouteSource {
    Ebgp { remote_as: u32 },
    Ibgp { remote_as: u32, peer_addr: Ipv4Addr },
}

impl RouteSource {
    pub(crate) fn is_ebgp(&self) -> bool {
        matches!(self, RouteSource::Ebgp { .. })
    }
}

/// Information about the peer that advertised a route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PeerInfo {
    pub peer_addr: SocketAddr,
    pub bgp_id: Ipv4Addr,
    pub remote_as: u32,
    /// Whether the peer advertised FourOctetAsn capability in OPEN.
    pub peer_is_4byte: bool,
    /// Whether the peer advertised Route Refresh capability (code 2) in its OPEN.
    pub peer_supports_route_refresh: bool,
    /// Whether the peer advertised Graceful Restart capability (code 64) in its OPEN.
    pub peer_supports_gr: bool,
    /// Whether the peer advertised Enhanced Route Refresh capability (code 70) in its OPEN.
    pub peer_supports_enhanced_route_refresh: bool,
    /// Whether the peer advertised MultiprotocolExtensions (AFI=2, SAFI=1) in its OPEN.
    pub peer_supports_ipv6_unicast: bool,
    /// RFC 9234: BGP Role the peer advertised in its OPEN (None if not advertised).
    pub peer_bgp_role: Option<crate::config::types::BgpRole>,
    /// RFC 7911: negotiated — we send Add-Path NLRI to this peer (IPv4 unicast).
    pub peer_add_path_send_ipv4: bool,
    /// RFC 7911: negotiated — we receive Add-Path NLRI from this peer (IPv4 unicast).
    pub peer_add_path_recv_ipv4: bool,
    /// RFC 7911: negotiated — we send Add-Path NLRI to this peer (IPv6 unicast).
    pub peer_add_path_send_ipv6: bool,
    /// RFC 7911: negotiated — we receive Add-Path NLRI from this peer (IPv6 unicast).
    pub peer_add_path_recv_ipv6: bool,
}

/// A BGP route stored in one of the RIB tables.
#[derive(Debug, Clone)]
pub(crate) struct Route {
    pub prefix: Ipv4Network,
    pub attributes: Vec<PathAttribute>,
    pub source: RouteSource,
    pub peer_info: PeerInfo,
    pub received_at: Instant,
    /// True when this route has been retained from a GR peer that is currently restarting.
    /// Stale routes are replaced or removed when the peer re-advertises or EoR is received.
    pub is_stale: bool,
    /// RFC 6811: RPKI Route Origin Validation state. Defaults to NotFound until VRP lookup.
    pub rpki_validity: ValidationState,
}

#[allow(dead_code)]
impl Route {
    /// Returns the LOCAL_PREF value for this route.
    /// - For eBGP routes: always returns 100 (LOCAL_PREF is not meaningful for eBGP).
    /// - For iBGP routes: returns the LOCAL_PREF attribute value, defaulting to 100 if absent.
    pub(crate) fn local_pref(&self) -> u32 {
        if self.source.is_ebgp() {
            return 100;
        }
        // iBGP: use LOCAL_PREF attribute if present
        for attr in &self.attributes {
            if let PathAttribute::LocalPref(lp) = attr {
                return *lp;
            }
        }
        100
    }

    /// Returns the MED (MULTI_EXIT_DISC) attribute value if present.
    pub(crate) fn med(&self) -> Option<u32> {
        for attr in &self.attributes {
            if let PathAttribute::Med(med) = attr {
                return Some(*med);
            }
        }
        None
    }

    /// Returns the NEXT_HOP attribute value if present.
    pub(crate) fn next_hop(&self) -> Option<Ipv4Addr> {
        for attr in &self.attributes {
            if let PathAttribute::NextHop(nh) = attr {
                return Some(*nh);
            }
        }
        None
    }

    /// Returns the ORIGIN attribute value if present.
    pub(crate) fn origin(&self) -> Option<Origin> {
        for attr in &self.attributes {
            if let PathAttribute::Origin(o) = attr {
                return Some(*o);
            }
        }
        None
    }

    /// Borrows the AS_PATH attribute if present.
    pub(crate) fn as_path(&self) -> Option<&AsPath> {
        for attr in &self.attributes {
            if let PathAttribute::AsPath(path) = attr {
                return Some(path);
            }
        }
        None
    }

    /// Returns the first ASN from the first AS_SEQUENCE segment in the AS_PATH.
    /// Returns None if AS_PATH is absent or begins with AS_SET.
    pub(crate) fn neighboring_as(&self) -> Option<u32> {
        let path = self.as_path()?;
        if let Some(segment) = path.0.first() {
            match segment {
                AsPathSegment::Sequence(asns) => {
                    return asns.first().copied();
                }
                AsPathSegment::Set(_) => {
                    // Starts with a SET — cannot determine neighboring AS
                    return None;
                }
            }
        }
        None
    }

    /// Returns the origin ASN: the last AS in the last AS_SEQUENCE segment.
    /// RFC 6811 §2 — distinct from neighboring_as() which returns the leftmost AS.
    pub(crate) fn origin_as(&self) -> Option<u32> {
        crate::rpki::types::origin_as(&self.attributes)
    }
}

/// An IPv6 BGP route stored in the V6 RIB tables.
/// Mirrors `Route` exactly but with `Ipv6Network` prefix.
/// (Project decision: additive parallel V6 structs, not generics.)
#[derive(Debug, Clone)]
pub(crate) struct RouteV6 {
    pub prefix: Ipv6Network,
    pub attributes: Vec<PathAttribute>,
    pub source: RouteSource,
    pub peer_info: PeerInfo,
    pub received_at: Instant,
    pub is_stale: bool,
    /// RFC 6811: RPKI Route Origin Validation state. Defaults to NotFound until VRP lookup.
    pub rpki_validity: ValidationState,
}

#[allow(dead_code)]
impl RouteV6 {
    /// Returns the LOCAL_PREF value for this route.
    /// - For eBGP routes: always returns 100 (LOCAL_PREF is not meaningful for eBGP).
    /// - For iBGP routes: returns the LOCAL_PREF attribute value, defaulting to 100 if absent.
    pub(crate) fn local_pref(&self) -> u32 {
        if self.source.is_ebgp() {
            return 100;
        }
        for attr in &self.attributes {
            if let PathAttribute::LocalPref(lp) = attr {
                return *lp;
            }
        }
        100
    }

    /// Returns the MED (MULTI_EXIT_DISC) attribute value if present.
    pub(crate) fn med(&self) -> Option<u32> {
        for attr in &self.attributes {
            if let PathAttribute::Med(med) = attr {
                return Some(*med);
            }
        }
        None
    }

    /// Returns the global IPv6 next-hop from MpReachNlri if present.
    pub(crate) fn next_hop_v6(&self) -> Option<Ipv6Addr> {
        for attr in &self.attributes {
            if let PathAttribute::MpReachNlri {
                next_hop_global, ..
            } = attr
            {
                return Some(*next_hop_global);
            }
        }
        None
    }

    /// Returns the ORIGIN attribute value if present.
    pub(crate) fn origin(&self) -> Option<Origin> {
        for attr in &self.attributes {
            if let PathAttribute::Origin(o) = attr {
                return Some(*o);
            }
        }
        None
    }

    /// Borrows the AS_PATH attribute if present.
    pub(crate) fn as_path(&self) -> Option<&AsPath> {
        for attr in &self.attributes {
            if let PathAttribute::AsPath(path) = attr {
                return Some(path);
            }
        }
        None
    }

    /// Returns the first ASN from the first AS_SEQUENCE segment in the AS_PATH.
    /// Returns None if AS_PATH is absent or begins with AS_SET.
    pub(crate) fn neighboring_as(&self) -> Option<u32> {
        let path = self.as_path()?;
        if let Some(segment) = path.0.first() {
            match segment {
                AsPathSegment::Sequence(asns) => {
                    return asns.first().copied();
                }
                AsPathSegment::Set(_) => {
                    return None;
                }
            }
        }
        None
    }

    /// Returns the origin ASN: the last AS in the last AS_SEQUENCE segment.
    /// RFC 6811 §2 — distinct from neighboring_as() which returns the leftmost AS.
    pub(crate) fn origin_as(&self) -> Option<u32> {
        crate::rpki::types::origin_as(&self.attributes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bgp::attributes::{AsPath, AsPathSegment, Origin};
    use std::net::{Ipv4Addr, SocketAddr};
    use std::str::FromStr;

    fn make_peer_info() -> PeerInfo {
        PeerInfo {
            peer_addr: SocketAddr::from_str("10.0.0.1:179").unwrap(),
            bgp_id: Ipv4Addr::new(10, 0, 0, 1),
            remote_as: 65001,
            peer_is_4byte: true,
            peer_supports_route_refresh: true,
            peer_supports_gr: false,
            peer_supports_enhanced_route_refresh: false,
            peer_supports_ipv6_unicast: false,
            peer_bgp_role: None,
            peer_add_path_send_ipv4: false,
            peer_add_path_recv_ipv4: false,
            peer_add_path_send_ipv6: false,
            peer_add_path_recv_ipv6: false,
        }
    }

    fn make_prefix() -> Ipv4Network {
        Ipv4Network::new(Ipv4Addr::new(192, 168, 0, 0), 24).unwrap()
    }

    fn make_ebgp_route(attrs: Vec<PathAttribute>) -> Route {
        Route {
            prefix: make_prefix(),
            attributes: attrs,
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: make_peer_info(),
            received_at: Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        }
    }

    fn ibgp_source() -> RouteSource {
        RouteSource::Ibgp {
            remote_as: 65000,
            peer_addr: Ipv4Addr::UNSPECIFIED,
        }
    }

    fn make_ibgp_route(attrs: Vec<PathAttribute>) -> Route {
        Route {
            prefix: make_prefix(),
            attributes: attrs,
            source: ibgp_source(),
            peer_info: make_peer_info(),
            received_at: Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        }
    }

    #[test]
    fn local_pref_ebgp_ignores_attribute() {
        // eBGP route with LOCAL_PREF 200 should still return 100
        let route = make_ebgp_route(vec![PathAttribute::LocalPref(200)]);
        assert_eq!(route.local_pref(), 100);
    }

    #[test]
    fn local_pref_ibgp_uses_attribute() {
        // iBGP route with LOCAL_PREF 200 should return 200
        let route = make_ibgp_route(vec![PathAttribute::LocalPref(200)]);
        assert_eq!(route.local_pref(), 200);
    }

    #[test]
    fn local_pref_ibgp_defaults_to_100_when_absent() {
        let route = make_ibgp_route(vec![]);
        assert_eq!(route.local_pref(), 100);
    }

    #[test]
    fn neighboring_as_returns_first_sequence_entry() {
        let route = make_ebgp_route(vec![PathAttribute::AsPath(AsPath(vec![
            AsPathSegment::Sequence(vec![65001, 65002]),
        ]))]);
        assert_eq!(route.neighboring_as(), Some(65001));
    }

    #[test]
    fn neighboring_as_none_when_starts_with_set() {
        let route = make_ebgp_route(vec![PathAttribute::AsPath(AsPath(vec![
            AsPathSegment::Set(vec![65001, 65002]),
        ]))]);
        assert_eq!(route.neighboring_as(), None);
    }

    #[test]
    fn neighboring_as_none_when_no_as_path() {
        let route = make_ebgp_route(vec![]);
        assert_eq!(route.neighboring_as(), None);
    }

    #[test]
    fn route_source_is_ebgp() {
        assert!(RouteSource::Ebgp { remote_as: 65001 }.is_ebgp());
        assert!(!RouteSource::Ibgp {
            remote_as: 65000,
            peer_addr: Ipv4Addr::UNSPECIFIED
        }
        .is_ebgp());
    }

    #[test]
    fn med_returns_attribute_value() {
        let route = make_ebgp_route(vec![PathAttribute::Med(150)]);
        assert_eq!(route.med(), Some(150));
    }

    #[test]
    fn med_returns_none_when_absent() {
        let route = make_ebgp_route(vec![]);
        assert_eq!(route.med(), None);
    }

    #[test]
    fn next_hop_returns_attribute_value() {
        let nh = Ipv4Addr::new(10, 0, 0, 1);
        let route = make_ebgp_route(vec![PathAttribute::NextHop(nh)]);
        assert_eq!(route.next_hop(), Some(nh));
    }

    #[test]
    fn origin_returns_attribute_value() {
        let route = make_ebgp_route(vec![PathAttribute::Origin(Origin::Igp)]);
        assert_eq!(route.origin(), Some(Origin::Igp));
    }

    // ── RouteV6 tests ─────────────────────────────────────────────────────────

    fn make_v6_prefix() -> Ipv6Network {
        Ipv6Network::new(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 0), 32).unwrap()
    }

    fn make_v6_peer_info() -> PeerInfo {
        PeerInfo {
            peer_addr: SocketAddr::from_str("[2001:db8::1]:179").unwrap(),
            bgp_id: Ipv4Addr::new(10, 0, 0, 1),
            remote_as: 65001,
            peer_is_4byte: true,
            peer_supports_route_refresh: true,
            peer_supports_gr: false,
            peer_supports_enhanced_route_refresh: false,
            peer_supports_ipv6_unicast: true,
            peer_bgp_role: None,
            peer_add_path_send_ipv4: false,
            peer_add_path_recv_ipv4: false,
            peer_add_path_send_ipv6: false,
            peer_add_path_recv_ipv6: false,
        }
    }

    fn make_ebgp_route_v6(attrs: Vec<PathAttribute>) -> RouteV6 {
        RouteV6 {
            prefix: make_v6_prefix(),
            attributes: attrs,
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: make_v6_peer_info(),
            received_at: Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        }
    }

    fn make_ibgp_route_v6(attrs: Vec<PathAttribute>) -> RouteV6 {
        RouteV6 {
            prefix: make_v6_prefix(),
            attributes: attrs,
            source: RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
            peer_info: make_v6_peer_info(),
            received_at: Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        }
    }

    #[test]
    fn v6_local_pref_ebgp_returns_100() {
        let route = make_ebgp_route_v6(vec![PathAttribute::LocalPref(200)]);
        assert_eq!(route.local_pref(), 100);
    }

    #[test]
    fn v6_local_pref_ibgp_uses_attribute() {
        let route = make_ibgp_route_v6(vec![PathAttribute::LocalPref(200)]);
        assert_eq!(route.local_pref(), 200);
    }

    #[test]
    fn v6_local_pref_ibgp_defaults_to_100() {
        let route = make_ibgp_route_v6(vec![]);
        assert_eq!(route.local_pref(), 100);
    }

    #[test]
    fn v6_med_returns_attribute_value() {
        let route = make_ebgp_route_v6(vec![PathAttribute::Med(150)]);
        assert_eq!(route.med(), Some(150));
    }

    #[test]
    fn v6_med_returns_none_when_absent() {
        let route = make_ebgp_route_v6(vec![]);
        assert_eq!(route.med(), None);
    }

    #[test]
    fn v6_next_hop_v6_returns_from_mp_reach() {
        use std::net::Ipv6Addr;
        let nh = Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1);
        let route = make_ebgp_route_v6(vec![PathAttribute::MpReachNlri {
            afi: 2,
            safi: 1,
            next_hop_global: nh,
            next_hop_link_local: None,
            nlri: vec![],
        }]);
        assert_eq!(route.next_hop_v6(), Some(nh));
    }

    #[test]
    fn v6_next_hop_v6_returns_none_when_absent() {
        let route = make_ebgp_route_v6(vec![]);
        assert_eq!(route.next_hop_v6(), None);
    }

    #[test]
    fn v6_origin_returns_attribute_value() {
        let route = make_ebgp_route_v6(vec![PathAttribute::Origin(Origin::Igp)]);
        assert_eq!(route.origin(), Some(Origin::Igp));
    }

    #[test]
    fn v6_neighboring_as_returns_first_sequence_entry() {
        let route = make_ebgp_route_v6(vec![PathAttribute::AsPath(AsPath(vec![
            AsPathSegment::Sequence(vec![65001, 65002]),
        ]))]);
        assert_eq!(route.neighboring_as(), Some(65001));
    }

    #[test]
    fn v6_is_stale_defaults_false() {
        let route = make_ebgp_route_v6(vec![]);
        assert!(!route.is_stale);
    }
}
