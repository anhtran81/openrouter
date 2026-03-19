// Stub — will be implemented in Task 2
use std::collections::HashMap;
use std::net::SocketAddr;
use crate::rib::types::Route;

pub struct AdjRibOut {
    tables: HashMap<SocketAddr, Vec<Route>>,
}

impl AdjRibOut {
    pub fn new() -> Self {
        Self { tables: HashMap::new() }
    }
}
