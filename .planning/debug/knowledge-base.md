# GSD Debug Knowledge Base

Resolved debug sessions. Used by `gsd-debugger` to surface known-pattern hypotheses at the start of new investigations.

---

## ipv6-outbound-route-propagation — IPv6 outbound routes rejected by BIRD/XRd due to link-local next-hop in global position
- **Date:** 2026-03-22
- **Error patterns:** import_updates 0, import withdraws ignored, PfxRcd 0, MpReachNlri, next_hop_global, fe80, link-local, IPv6 outbound, send_outbound_updates
- **Root cause:** send_outbound_updates was forwarding the original peer's link-local address (fe80::) as the 16-byte global next-hop in outbound MpReachNlri. RFC 4760 §5 prohibits link-local in the 16-byte global next-hop position. BIRD and XRd silently discard the UPDATE. FRR is lenient.
- **Fix:** Added local_address_v6_for_peer() helper in src/rib/manager.rs. In the V6 outbound loop, rewrite next_hop_global to the peer's configured local_address (next-hop-self). Falls back to original next-hop when local_address is not IPv6.
- **Files changed:** src/rib/manager.rs
---

