use crate::config::types::RouterConfig;
use crate::peer_manager::PeerManager;
use crate::session::PeerEvent;
use tokio::sync::mpsc;

pub struct Router {
    config: RouterConfig,
}

impl Router {
    pub fn new(config: RouterConfig) -> Self {
        Self { config }
    }

    pub async fn run(self) {
        let (peer_tx, mut peer_rx) = mpsc::channel::<PeerEvent>(64);
        let peer_manager = PeerManager::new(self.config.clone(), peer_tx);

        tokio::spawn(peer_manager.run());

        // Process peer events (placeholder for Phase 2 RIB integration)
        while let Some(event) = peer_rx.recv().await {
            match event {
                PeerEvent::SessionEstablished { peer_addr, .. } => {
                    tracing::info!(?peer_addr, "session established (Router coordinator)");
                }
                PeerEvent::SessionDown { peer_addr, reason } => {
                    tracing::info!(?peer_addr, ?reason, "session down (Router coordinator)");
                }
                PeerEvent::UpdateReceived { peer_addr, update } => {
                    // TODO Phase 3: forward parsed update to RibManager
                    tracing::debug!(?peer_addr, nlri_count = update.nlri.len(), "UPDATE received");
                }
            }
        }
    }
}
