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

## xrd-ipv6-route-acceptance — XRd accepts IPv6 TCP updates but shows PfxRcd 0 due to missing eBGP outbound attribute transformations
- **Date:** 2026-03-22
- **Error patterns:** PfxRcd 0, St 0, enforce-first-as, EoR not received, read-only mode, IPv6 unicast, AS_PATH, LOCAL_PREF, IOS-XR silent discard, 0 accepted 0 denied
- **Root cause:** Two issues combined: (1) OpenRouter never sent IPv6 End-of-RIB marker so IOS-XR stayed in read-only mode. (2) populate_adj_rib_out_v6 did not apply eBGP outbound attribute transformations — AS_PATH was not prepended with local AS, LOCAL_PREF was not stripped, RR attrs not removed. IOS-XR enforce-first-as (on by default) silently discards routes where first AS != peer's AS.
- **Fix:** Created apply_ebgp_outbound_attrs_v6() mirroring the IPv4 apply_ebgp_outbound_attrs() — prepends local AS to AS_PATH, strips LOCAL_PREF, ORIGINATOR_ID, CLUSTER_LIST, AS4_PATH, AS4_AGGREGATOR. Called from populate_adj_rib_out_v6() for eBGP peers. IPv6 EoR fix (MP_UNREACH_NLRI with AFI=2 SAFI=1 empty withdrawn) was applied in a prior session.
- **Files changed:** src/rib/manager.rs
---

