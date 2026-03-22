---
status: resolved
trigger: "XRd receives OpenRouter's IPv6 UPDATEs at TCP level but shows St/PfxRcd: 0"
created: 2026-03-22T00:00:00Z
updated: 2026-03-22T00:00:00Z
---

## Current Focus

hypothesis: CONFIRMED — IPv6 outbound path was missing eBGP attribute transformations. AS_PATH not prepended caused IOS-XR enforce-first-as to silently discard routes.
test: Fix applied and self-verified with 486 tests (6 new). Release binary built.
expecting: XRd should now accept IPv6 routes (St/PfxRcd > 0) since AS_PATH=[65000, 65006] satisfies enforce-first-as
next_action: Human verification in Containerlab VM with XRd

## Symptoms

expected: XRd should accept IPv6 routes from OpenRouter and show them in `show bgp ipv6 unicast` with St/PfxRcd > 0
actual: XRd shows St/PfxRcd: 0, "0 accepted prefixes, Exact no. of prefixes denied: 0". Routes silently ignored. "An EoR was not received during read-only mode"
errors: No NOTIFICATION sent by XRd. No error messages. Just silent discard at BGP layer.
reproduction: Deploy labs/topology-ipv6.clab.yml in Containerlab VM, wait 120s, check show bgp ipv6 unicast summary on XRd
started: Never worked. First IPv6 lab testing.

## Eliminated

- hypothesis: MP_REACH_NLRI flags wrong (0x80 should be 0xC0)
  evidence: Changing to 0xC0 broke FRR (NOTIFICATION sent). RFC 4760 section 3 confirms 0x80 (Optional Non-Transitive) is correct.
  timestamp: 2026-03-22

- hypothesis: Wire format encoding error
  evidence: Packet capture confirms correct BGP UPDATE encoding. FRR and BIRD accept identical UPDATEs.
  timestamp: 2026-03-22

## Evidence

- timestamp: 2026-03-22
  checked: send_eor_to_all_peers() at line 1408 of src/rib/manager.rs
  found: Only sends IPv4 EoR (empty UPDATE with no attributes/NLRI). No IPv6 EoR (MP_UNREACH_NLRI {afi=2, safi=1, withdrawn=[]}) sent.
  implication: XRd never receives IPv6 EoR, stays in read-only mode, never installs routes.

- timestamp: 2026-03-22
  checked: PeerUp handler at line 381-420 of src/rib/manager.rs
  found: After sending routes via send_outbound_updates_deferral_aware(), NO EoR is sent at all (neither IPv4 nor IPv6).
  implication: On normal session establishment (non-GR), no EoR is ever sent. Only sent during GR deferral end and Route Refresh.

- timestamp: 2026-03-22
  checked: XRd neighbor detail output from prior investigation
  found: "An EoR was not received during read-only mode" — IOS-XR explicitly states it waited for EoR and never got one.
  implication: Confirms hypothesis directly.

- timestamp: 2026-03-22
  checked: RFC 4724 section 2 End-of-RIB definition
  found: IPv6 EoR = UPDATE with only MP_UNREACH_NLRI {AFI=2, SAFI=1, withdrawn=[]}. IPv4 EoR = empty UPDATE.
  implication: Two separate EoR markers needed for dual-stack peers.

- timestamp: 2026-03-22
  checked: populate_adj_rib_out_v6 vs populate_adj_rib_out (IPv4) code paths
  found: IPv4 path calls apply_ebgp_outbound_attrs (line 527) which prepends local AS to AS_PATH, rewrites NEXT_HOP, strips LOCAL_PREF, strips RR attrs. IPv6 path (line 567) only calls policy::apply_outbound_v6 (route-map filtering) — NO attribute transformations applied. Routes go into adj_rib_out_v6 with original AS_PATH from source peer.
  implication: Outbound IPv6 UPDATEs to XRd have AS_PATH=[65006] instead of [65000, 65006]. IOS-XR enforce-first-as silently discards these.

- timestamp: 2026-03-22
  checked: Outbound IPv6 route encoding in send_outbound_updates (lines 1260-1317)
  found: Code filters out MP attrs and adds new MpReachNlri with correct next-hop, but operates on the un-transformed route from adj_rib_out_v6. The attributes (ORIGIN, AS_PATH) pass through unchanged.
  implication: Even the send path has no AS_PATH prepend. The entire V6 eBGP outbound pipeline is missing attribute transformations.

- timestamp: 2026-03-22
  checked: XRd config and IOS-XR default behavior
  found: XRd has no "no bgp enforce-first-as disable" in config. IOS-XR enforces first-AS check by default. "0 accepted, 0 denied" matches enforce-first-as behavior (silent discard, not counted as denied by policy).
  implication: This explains the exact symptom — routes received (TCP level) but 0 accepted, 0 denied.

## Resolution

root_cause: |
  Two issues combined:
  1. (FIXED in prior session) OpenRouter never sent IPv6 End-of-RIB marker. IOS-XR requires EoR to exit read-only mode.
  2. (NEW) populate_adj_rib_out_v6 does NOT apply eBGP outbound attribute transformations. Unlike IPv4 path (which calls apply_ebgp_outbound_attrs to prepend AS, rewrite NEXT_HOP, strip LOCAL_PREF), the IPv6 path stores routes as-is from loc_rib_v6. This means outbound IPv6 UPDATEs have AS_PATH without local AS prepended. IOS-XR enforce-first-as (on by default) silently discards routes where first AS != peer AS.
fix: |
  1. Created apply_ebgp_outbound_attrs_v6() — mirrors apply_ebgp_outbound_attrs but for RouteV6:
     - Prepends local AS to AS_PATH (or creates AS_PATH if absent)
     - Strips LOCAL_PREF (MUST NOT be sent to eBGP peers per RFC 4271 §5.1.5)
     - Strips ORIGINATOR_ID and CLUSTER_LIST (MUST NOT cross AS boundary per RFC 4456)
     - Strips AS4_PATH/AS4_AGGREGATOR for 4-byte peers (RFC 6793)
     - Does NOT touch IPv4 NEXT_HOP (not relevant for V6; next-hop in MP_REACH_NLRI)
  2. Modified populate_adj_rib_out_v6() to call apply_ebgp_outbound_attrs_v6() for eBGP peers,
     mirroring the IPv4 path's call to apply_ebgp_outbound_attrs() in populate_adj_rib_out()
  3. Prior fix (EoR markers) remains in place
verification: |
  486 tests pass (480 existing + 6 new). New tests verify:
  (a) AS_PATH prepend on existing path [65001] -> [65000, 65001]
  (b) AS_PATH creation when absent -> [65000]
  (c) LOCAL_PREF stripped from V6 eBGP outbound
  (d) ORIGINATOR_ID and CLUSTER_LIST stripped from V6 eBGP outbound
  (e) No spurious IPv4 NEXT_HOP added to V6 routes
  (f) End-to-end: populate_adj_rib_out_v6 for eBGP peer produces correct AS_PATH [65000, 65006]
  Release binary builds cleanly.
files_changed: [src/rib/manager.rs]
