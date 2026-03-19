// Stub — will be implemented in Task 2
use std::collections::HashMap;
use ipnetwork::Ipv4Network;
use crate::rib::types::Route;

pub struct LocRib {
    table: HashMap<Ipv4Network, Route>,
}

impl LocRib {
    pub fn new() -> Self {
        Self { table: HashMap::new() }
    }
}
