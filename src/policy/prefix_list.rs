use ipnetwork::Ipv4Network;
use crate::config::types::{PrefixListEntry, PolicyAction};

/// Returns true if `candidate` matches the ge/le constraints and base network of `entry`.
pub fn entry_matches(entry: &PrefixListEntry, candidate: &Ipv4Network) -> bool {
    // candidate.network() must be within entry.prefix
    if !entry.prefix.contains(candidate.network()) {
        return false;
    }
    let plen = candidate.prefix();
    match (entry.ge, entry.le) {
        (None, None)         => plen == entry.prefix.prefix(),
        (Some(ge), None)     => plen >= ge,
        (None, Some(le))     => plen <= le,
        (Some(ge), Some(le)) => plen >= ge && plen <= le,
    }
}

/// Evaluate an ordered list of entries against a candidate prefix.
/// Entries are sorted by seq ascending before evaluation.
/// Returns Some(PolicyAction) for the first matching entry, or None for implicit deny.
pub fn evaluate_prefix_list(entries: &[PrefixListEntry], prefix: &Ipv4Network) -> Option<PolicyAction> {
    let mut sorted: Vec<&PrefixListEntry> = entries.iter().collect();
    sorted.sort_by_key(|e| e.seq);
    for entry in sorted {
        if entry_matches(entry, prefix) {
            return Some(entry.action.clone());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::types::PolicyAction;

    fn make_entry(seq: u32, action: PolicyAction, prefix_str: &str, ge: Option<u8>, le: Option<u8>) -> PrefixListEntry {
        PrefixListEntry {
            seq,
            action,
            prefix: prefix_str.parse().unwrap(),
            ge,
            le,
        }
    }

    // Test: entry with no ge/le, candidate has same prefix-length → matches (permit)
    #[test]
    fn exact_match_same_prefix_length() {
        let entry = make_entry(10, PolicyAction::Permit, "10.0.0.0/8", None, None);
        let candidate: Ipv4Network = "10.0.0.0/8".parse().unwrap();
        assert!(entry_matches(&entry, &candidate));
    }

    // Test: entry with no ge/le, candidate is a subnet (longer prefix-length) → does NOT match
    #[test]
    fn no_ge_le_subnet_does_not_match() {
        let entry = make_entry(10, PolicyAction::Permit, "10.0.0.0/8", None, None);
        let candidate: Ipv4Network = "10.1.0.0/16".parse().unwrap();
        assert!(!entry_matches(&entry, &candidate));
    }

    // Test: entry `10.0.0.0/8 ge 16 le 24`, candidate `10.1.0.0/24` → matches (len 24 in [16,24])
    #[test]
    fn ge_le_candidate_within_range_matches() {
        let entry = make_entry(10, PolicyAction::Permit, "10.0.0.0/8", Some(16), Some(24));
        let candidate: Ipv4Network = "10.1.0.0/24".parse().unwrap();
        assert!(entry_matches(&entry, &candidate));
    }

    // Test: entry `10.0.0.0/8 ge 16 le 24`, candidate `10.0.0.0/8` → does NOT match (len 8 < 16)
    #[test]
    fn ge_le_candidate_too_short_does_not_match() {
        let entry = make_entry(10, PolicyAction::Permit, "10.0.0.0/8", Some(16), Some(24));
        let candidate: Ipv4Network = "10.0.0.0/8".parse().unwrap();
        assert!(!entry_matches(&entry, &candidate));
    }

    // Test: entry `10.0.0.0/8 ge 16 le 24`, candidate `10.0.0.1/32` → does NOT match (len 32 > 24)
    #[test]
    fn ge_le_candidate_too_long_does_not_match() {
        let entry = make_entry(10, PolicyAction::Permit, "10.0.0.0/8", Some(16), Some(24));
        let candidate: Ipv4Network = "10.0.0.1/32".parse().unwrap();
        assert!(!entry_matches(&entry, &candidate));
    }

    // Test: entry `10.0.0.0/8 ge 16 le 24`, candidate `192.168.0.0/24` → does NOT match (not subnet of 10.0.0.0/8)
    #[test]
    fn ge_le_candidate_wrong_network_does_not_match() {
        let entry = make_entry(10, PolicyAction::Permit, "10.0.0.0/8", Some(16), Some(24));
        let candidate: Ipv4Network = "192.168.0.0/24".parse().unwrap();
        assert!(!entry_matches(&entry, &candidate));
    }

    // Test: entry `0.0.0.0/0 le 32` (match-any), candidate `10.1.2.0/24` → matches
    #[test]
    fn match_any_with_le32_matches_any_prefix() {
        let entry = make_entry(10, PolicyAction::Permit, "0.0.0.0/0", None, Some(32));
        let candidate: Ipv4Network = "10.1.2.0/24".parse().unwrap();
        assert!(entry_matches(&entry, &candidate));
    }

    // Test: evaluate_prefix_list: first deny entry before permit → route denied
    #[test]
    fn evaluate_first_deny_entry_before_permit_denies() {
        let entries = vec![
            make_entry(10, PolicyAction::Deny, "10.0.0.0/8", Some(16), Some(24)),
            make_entry(20, PolicyAction::Permit, "10.0.0.0/8", Some(16), Some(24)),
        ];
        let candidate: Ipv4Network = "10.1.0.0/24".parse().unwrap();
        assert_eq!(evaluate_prefix_list(&entries, &candidate), Some(PolicyAction::Deny));
    }

    // Test: evaluate_prefix_list: no matching entries → returns None (implicit deny)
    #[test]
    fn evaluate_no_matching_entries_returns_none() {
        let entries = vec![
            make_entry(10, PolicyAction::Permit, "10.0.0.0/8", Some(16), Some(24)),
        ];
        let candidate: Ipv4Network = "192.168.0.0/24".parse().unwrap();
        assert_eq!(evaluate_prefix_list(&entries, &candidate), None);
    }

    // Test: evaluate_prefix_list: entries evaluated in seq order (lower seq first), regardless of insertion order
    #[test]
    fn evaluate_entries_in_seq_order_regardless_of_insertion_order() {
        // Inserted in reverse order: seq=20 deny, seq=10 permit
        // Seq=10 permit should fire first → permit
        let entries = vec![
            make_entry(20, PolicyAction::Deny, "10.0.0.0/8", Some(16), Some(24)),
            make_entry(10, PolicyAction::Permit, "10.0.0.0/8", Some(16), Some(24)),
        ];
        let candidate: Ipv4Network = "10.1.0.0/24".parse().unwrap();
        assert_eq!(evaluate_prefix_list(&entries, &candidate), Some(PolicyAction::Permit));
    }
}
