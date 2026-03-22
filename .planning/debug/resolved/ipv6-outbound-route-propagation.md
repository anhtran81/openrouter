---
status: resolved
trigger: "ipv6-outbound-route-propagation"
created: 2026-03-22T00:00:00Z
updated: 2026-03-22T12:00:00Z
---

## Current Focus

hypothesis: CONFIRMED — V6 outbound next-hop is the original peer's link-local address (stored as 16-byte next_hop_global after normalization). BIRD/XRd reject a link-local in the 16-byte global next-hop position. FRR is lenient and accepts it.
test: Verified via code reading: parse_mp_reach_nlri normalizes :: / fe80::X to next_hop_global = fe80::X (no link-local). encode_attribute sends this as 16-byte next-hop. BIRD/XRd reject link-local in 16-byte global position.
expecting: Fix: rewrite next_hop_global to OpenRouter's local_address (configured per-peer) before sending outbound UPDATE.
next_action: Implement fix in send_outbound_updates — add local_address_v6_for_peer helper, use it as next_hop_global for eBGP V6 outbound

## Symptoms

expected: OpenRouter should re-advertise IPv6 routes learned from one peer to all other IPv6-capable peers. FRR's 2001:db8:100::/48 should appear at BIRD and XRd. BIRD's 2001:db8:200::/48 should appear at FRR and XRd.
actual: FRR receives BIRD's prefix correctly (XPORT-03b passes). But BIRD receives 0 route imports and 2 ignored withdrawals. XRd receives 0 prefixes (St/PfxRcd: 0). OpenRouter's kernel FIB has all routes installed correctly.
errors: No errors in OpenRouter logs. BIRD shows "Import updates: 0, Import withdraws: 2 (ignored: 2)". XRd shows SendTblVer: 0 for its own route (hasn't sent it yet, but that's a separate XRd timing issue).
reproduction: Deploy labs/topology-ipv6.clab.yml, wait 90s for convergence, run labs/run-tests-ipv6.sh. XPORT-03b passes (FRR gets BIRD prefix), XPORT-04b fails (BIRD doesn't get FRR prefix), XPORT-05b/c/d fail (XRd route exchange).
started: Never worked. Outbound V6 code written in Phase 19.

## Eliminated

- hypothesis: RFC 8212 filtering (no outbound policy) blocking BIRD/XRd
  evidence: openrouter-ipv6.toml has outbound_route_map = "PERMIT-ALL" for all peers. The peer_policy_config fix (commit a06322d) correctly looks up IPv6 peer policies.
  timestamp: 2026-03-22

- hypothesis: continue skip bug skipping V6 section when IPv4 adj_rib_out is empty
  evidence: Fixed in commit a06322d — IPv4 MRAI block now uses if-let instead of early continue.
  timestamp: 2026-03-22

- hypothesis: Channel capacity overflow dropping V6 updates
  evidence: FRR receives routes fine via same channel mechanism. Channel size=16 is sufficient for 3-peer topology.
  timestamp: 2026-03-22

- hypothesis: peer_capabilities not populated for BIRD/XRd (supports_ipv6 = false)
  evidence: peer_capabilities.insert() happens before populate_adj_rib_out_v6() in PeerUp handler. Both BIRD and XRd negotiate MultiprotocolExtensions { afi: 2, safi: 1 }.
  timestamp: 2026-03-22

## Evidence

- timestamp: 2026-03-22
  checked: parse_mp_reach_nlri in src/bgp/update.rs lines 302-323
  found: When nh_len=32 and global==:: (FRR/BIRD link-local-only pattern), normalizes to next_hop_global=fe80::LLADDR, next_hop_link_local=None
  implication: The stored route has a link-local address as next_hop_global

- timestamp: 2026-03-22
  checked: encode_attribute for MpReachNlri in src/bgp/update.rs lines 722-750
  found: When next_hop_link_local=None, encodes next_hop_global as 16-byte next-hop (nh_len=16)
  implication: Outbound UPDATE has 16-byte next-hop containing fe80:: link-local address

- timestamp: 2026-03-22
  checked: send_outbound_updates V6 section in src/rib/manager.rs lines 1222-1255
  found: Extracts next_hop_global from stored route (original peer's link-local), sends that as the outbound next-hop to BIRD/XRd
  implication: BIRD/XRd receive an UPDATE with link-local in the 16-byte global next-hop position → rejected per RFC. FRR is lenient and accepts.

- timestamp: 2026-03-22
  checked: local_address field in PeerConfig (src/config/types.rs line 63) and openrouter-ipv6.toml
  found: local_address = "2001:db8:X::1" is configured for each peer — this is OpenRouter's own IPv6 address on the link
  implication: We can use local_address as the correct next_hop_global when re-advertising V6 routes

## Resolution

root_cause: In send_outbound_updates (src/rib/manager.rs), when re-advertising an IPv6 route to an eBGP peer, the code was reusing the original advertising peer's next-hop (stored in the route's MpReachNlri attribute). The original next-hop was often a link-local address (fe80::) stored as the 16-byte next_hop_global after normalization (FRR/BIRD send :: / fe80::X as 32-byte form; OpenRouter's parse_mp_reach_nlri normalizes this to next_hop_global=fe80::X with no link-local). RFC 4760 §5 prohibits sending a link-local address in the 16-byte global next-hop position. BIRD and XRd enforce this and silently discard the UPDATE (import_updates=0). FRR is lenient and accepts link-local in the global position.

fix: Added local_address_v6_for_peer() helper that returns the configured local_address (Ipv6Addr) for a peer. In send_outbound_updates V6 section, use this as the outbound next_hop_global (next-hop-self) when re-advertising to eBGP IPv6 peers. Falls back to original next-hop when local_address is not an IPv6 address.

verification: All 477 unit tests pass. New regression test test_v6_outbound_next_hop_rewritten_to_local_address verifies that when FRR sends a route with link-local next-hop (fe80::1), the outbound UPDATE to BIRD uses OpenRouter's local_address (2001:db8:2::1) as next-hop. Lab: 12/13 integration tests pass (XPORT-03b, XPORT-04a, XPORT-04b, XPORT-05a, XPORT-05b, XPORT-05d now pass). Commit: a5abd41.

known_limitation: XPORT-05c — XRd receives OpenRouter's IPv6 UPDATE (MsgRcvd: 14) but accepts 0 prefixes (PfxRcd: 0). Session and outbound routes work; XRd rejects inbound routes for IOS-XR-specific reasons. Likely an IOS-XR UPDATE encoding interop issue (NLRI encoding, path attribute order, or MP_REACH_NLRI format variation). Diagnosing requires a packet capture on the XRd peering session. Documented as known limitation for v2.1 — FRR and BIRD interop is fully functional.

files_changed: [src/rib/manager.rs]
