// RED phase: resolve_collision stub — tests will fail until implementation is added.
use std::net::Ipv4Addr;

#[derive(Debug, Clone, PartialEq)]
pub enum CollisionOutcome {
    KeepThis,
    DumpThis,
}

/// RFC 4271 §6.8 collision resolution — STUB (intentionally wrong for RED phase).
pub fn resolve_collision(
    _local_bgp_id: Ipv4Addr,
    _peer_bgp_id: Ipv4Addr,
    _is_outgoing: bool,
) -> CollisionOutcome {
    CollisionOutcome::DumpThis // always wrong — tests will fail
}

pub struct PeerManager;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_collision_local_higher_outgoing() {
        // local=10.0.0.2 > peer=10.0.0.1, outgoing=true → local wins → KeepThis
        let result = resolve_collision(
            "10.0.0.2".parse().unwrap(),
            "10.0.0.1".parse().unwrap(),
            true,
        );
        assert_eq!(result, CollisionOutcome::KeepThis);
    }

    #[test]
    fn test_collision_peer_higher_outgoing() {
        // local=10.0.0.1 < peer=10.0.0.2, outgoing=true → peer wins → DumpThis
        let result = resolve_collision(
            "10.0.0.1".parse().unwrap(),
            "10.0.0.2".parse().unwrap(),
            true,
        );
        assert_eq!(result, CollisionOutcome::DumpThis);
    }

    #[test]
    fn test_collision_local_higher_incoming() {
        // local=10.0.0.2 > peer=10.0.0.1, is_outgoing=false → local wins, dump passive → DumpThis
        let result = resolve_collision(
            "10.0.0.2".parse().unwrap(),
            "10.0.0.1".parse().unwrap(),
            false,
        );
        assert_eq!(result, CollisionOutcome::DumpThis);
    }

    #[test]
    fn test_collision_peer_higher_incoming() {
        // local=10.0.0.1 < peer=10.0.0.2, is_outgoing=false → peer wins, keep passive → KeepThis
        let result = resolve_collision(
            "10.0.0.1".parse().unwrap(),
            "10.0.0.2".parse().unwrap(),
            false,
        );
        assert_eq!(result, CollisionOutcome::KeepThis);
    }
}
