// Stub — will be implemented in Task 2
use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr};
use ipnetwork::Ipv4Network;
use crate::rib::types::Route;

pub struct AdjRibIn {
    tables: HashMap<SocketAddr, HashMap<(Ipv4Addr, u8), Route>>,
}

impl AdjRibIn {
    pub fn new() -> Self {
        Self { tables: HashMap::new() }
    }
}
