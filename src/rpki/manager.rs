use crate::rib::manager::RibCommand;
use crate::rpki::codec::{RtrCodec, RtrPdu, FLAG_ANNOUNCE};
use crate::rpki::types::VrpTable;
use futures::SinkExt;
use futures::StreamExt;
use std::sync::Arc;
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot, RwLock};
use tokio_util::codec::Framed;

/// Commands that can be sent to the RpkiManager actor.
pub(crate) enum RpkiCommand {
    /// Query the current RPKI connection state for observability.
    GetState {
        reply_tx: oneshot::Sender<RpkiState>,
    },
}

/// Snapshot of the RpkiManager state for management queries.
#[derive(Debug, Clone)]
pub(crate) struct RpkiState {
    pub connection_state: String,
    pub vrp_count: u32,
    pub session_id: u16,
    pub last_serial: u32,
    pub stale: bool,
}

/// RTR client actor that connects to an RPKI cache, receives VRP data,
/// and maintains the shared VrpTable for origin validation.
///
/// Implements RFC 8210 state machine:
/// - Connect → Reset Query → CacheResponse → Prefix PDUs → EndOfData
/// - On disconnect: mark VrpTable stale (RFC 8210 §6), retry after interval
/// - On reconnect with same session_id: Serial Query for incremental update
/// - On reconnect with different session_id: Reset Query (fresh start)
pub(crate) struct RpkiManager {
    cache_addr: String,
    vrp_table: Arc<RwLock<VrpTable>>,
    rib_tx: mpsc::Sender<RibCommand>,
    rx: mpsc::Receiver<RpkiCommand>,
    /// Session ID from the last successful CacheResponse.
    known_session_id: Option<u16>,
    /// Serial from the last successful EndOfData.
    known_serial: Option<u32>,
    /// Retry interval after disconnect or connect failure (default 60s, configurable for tests).
    retry_interval: tokio::time::Duration,
}

impl RpkiManager {
    pub(crate) fn new(
        cache_addr: String,
        vrp_table: Arc<RwLock<VrpTable>>,
        rib_tx: mpsc::Sender<RibCommand>,
        rx: mpsc::Receiver<RpkiCommand>,
    ) -> Self {
        RpkiManager {
            cache_addr,
            vrp_table,
            rib_tx,
            rx,
            known_session_id: None,
            known_serial: None,
            retry_interval: tokio::time::Duration::from_secs(60),
        }
    }

    /// Override the retry interval — intended for tests only.
    #[allow(dead_code)]
    pub(crate) fn with_retry_interval(mut self, d: tokio::time::Duration) -> Self {
        self.retry_interval = d;
        self
    }

    pub(crate) async fn run(mut self) {
        let retry_interval = self.retry_interval;

        loop {
            // Attempt TCP connection to RTR cache.
            let stream = match TcpStream::connect(&self.cache_addr).await {
                Ok(s) => {
                    tracing::info!(addr = %self.cache_addr, "RTR TCP connection established");
                    s
                }
                Err(e) => {
                    tracing::warn!(addr = %self.cache_addr, error = %e, "RTR connect failed — retrying in 60s");
                    tokio::select! {
                        _ = tokio::time::sleep(retry_interval) => {}
                        cmd = self.rx.recv() => {
                            if let Some(RpkiCommand::GetState { reply_tx }) = cmd {
                                let state = self.build_state("connecting").await;
                                let _ = reply_tx.send(state);
                            }
                        }
                    }
                    continue;
                }
            };

            // Wrap TCP stream with RTR codec for framed PDU I/O.
            let mut framed = Framed::new(stream, RtrCodec::new(1));

            // Decide whether to send Reset Query or Serial Query based on session state.
            let send_result = if let (Some(session_id), Some(serial)) =
                (self.known_session_id, self.known_serial)
            {
                tracing::info!(
                    session_id = ?self.known_session_id,
                    serial = ?self.known_serial,
                    "RTR sending Serial Query"
                );
                framed
                    .send(RtrPdu::SerialQuery { session_id, serial })
                    .await
            } else {
                tracing::info!("RTR sending Reset Query");
                framed.send(RtrPdu::ResetQuery).await
            };

            if let Err(e) = send_result {
                tracing::warn!(error = %e, "RTR failed to send initial query");
                self.mark_stale().await;
                tokio::time::sleep(retry_interval).await;
                continue;
            }

            // Flag: are we in a Reset Query response (vs Serial Query)?
            // Determines whether to use pending buffer or apply directly.
            let mut in_reset_query = self.known_session_id.is_none();

            // Pending VRP buffer for Reset Query responses.
            // Accumulates entries between CacheResponse and EndOfData, then atomically
            // swaps into the shared VrpTable (avoids partial state visible to RibManager).
            let mut pending = VrpTable::new();

            // Session ID from the cache response in this connection.
            let mut current_session_id: Option<u16> = None;

            // Process incoming PDUs.
            loop {
                tokio::select! {
                    pdu_result = framed.next() => {
                        match pdu_result {
                            None => {
                                // Stream EOF — peer closed connection.
                                tracing::info!("RTR cache closed connection (EOF)");
                                self.mark_stale().await;
                                break;
                            }
                            Some(Err(e)) => {
                                tracing::warn!(error = %e, "RTR stream error");
                                self.mark_stale().await;
                                break;
                            }
                            Some(Ok(pdu)) => {
                                match pdu {
                                    RtrPdu::CacheResponse { session_id } => {
                                        tracing::debug!(session_id, "RTR CacheResponse received");
                                        current_session_id = Some(session_id);

                                        // If session_id differs from known: treat as fresh reset.
                                        if let Some(known) = self.known_session_id {
                                            if known != session_id {
                                                tracing::info!(
                                                    known_session_id = known,
                                                    new_session_id = session_id,
                                                    "RTR session_id changed — treating as Reset Query"
                                                );
                                                in_reset_query = true;
                                                pending = VrpTable::new();
                                                // Clear known session so next reconnect also does Reset Query
                                                self.known_session_id = None;
                                                self.known_serial = None;
                                            }
                                        }
                                    }

                                    RtrPdu::Ipv4Prefix { flags, prefix_len, max_len, prefix, asn } => {
                                        if flags == FLAG_ANNOUNCE {
                                            if in_reset_query {
                                                pending.insert_v4(prefix, prefix_len, max_len, asn);
                                            } else {
                                                // Serial Query: apply announce directly to shared table
                                                self.vrp_table.write().await.insert_v4(prefix, prefix_len, max_len, asn);
                                            }
                                        } else {
                                            // Withdrawal (flags=0): remove from shared table
                                            // (applies regardless of Reset vs Serial Query mode)
                                            self.vrp_table.write().await.remove_v4(prefix, prefix_len, max_len, asn);
                                        }
                                    }

                                    RtrPdu::Ipv6Prefix { flags, prefix_len, max_len, prefix, asn } => {
                                        if flags == FLAG_ANNOUNCE {
                                            if in_reset_query {
                                                pending.insert_v6(prefix, prefix_len, max_len, asn);
                                            } else {
                                                self.vrp_table.write().await.insert_v6(prefix, prefix_len, max_len, asn);
                                            }
                                        } else {
                                            self.vrp_table.write().await.remove_v6(prefix, prefix_len, max_len, asn);
                                        }
                                    }

                                    RtrPdu::EndOfData { session_id, serial, refresh_interval: _, retry_interval: _, expire_interval: _ } => {
                                        tracing::info!(session_id, serial, "RTR EndOfData received");

                                        // Atomically commit the VRP table.
                                        {
                                            let mut table = self.vrp_table.write().await;
                                            if in_reset_query {
                                                // Reset Query: replace entire table.
                                                *table = pending.clone();
                                            }
                                            // Both Reset and Serial: update serial + session_id.
                                            table.serial = serial;
                                            table.session_id = session_id;
                                            table.stale = false;

                                            let count = table.vrp_count();
                                            tracing::info!(
                                                vrp_count = count,
                                                serial,
                                                session_id,
                                                "RTR VRP table updated"
                                            );
                                        }

                                        // Update manager state.
                                        self.known_session_id = current_session_id.or(Some(session_id));
                                        self.known_serial = Some(serial);

                                        // Notify RibManager to re-validate routes.
                                        let _ = self.rib_tx.send(RibCommand::RpkiVrpUpdate).await;

                                        // Reset pending buffer for next session.
                                        pending = VrpTable::new();
                                        in_reset_query = false;
                                    }

                                    RtrPdu::CacheReset => {
                                        tracing::info!("RTR CacheReset received — clearing session state, sending Reset Query");
                                        // RFC 8210 §5.9: CacheReset means cache cannot serve incremental update.
                                        // We must send Reset Query.
                                        self.known_session_id = None;
                                        self.known_serial = None;
                                        in_reset_query = true;
                                        pending = VrpTable::new();

                                        if let Err(e) = framed.send(RtrPdu::ResetQuery).await {
                                            tracing::warn!(error = %e, "RTR failed to send Reset Query after CacheReset");
                                            self.mark_stale().await;
                                            break;
                                        }
                                    }

                                    RtrPdu::ErrorReport { error_code, pdu_data: _, message } => {
                                        tracing::warn!(
                                            error_code,
                                            message = %message,
                                            "RTR ErrorReport received"
                                        );
                                        // Error code 4 = Unsupported Protocol Version.
                                        // Log and continue; the connection may still be usable.
                                        if error_code == 4 {
                                            tracing::warn!("RTR protocol version not supported by cache; consider downgrading to v0");
                                        }
                                    }

                                    _ => {
                                        // ResetQuery / SerialQuery are client-to-server only; ignore if received.
                                    }
                                }
                            }
                        }
                    }

                    cmd = self.rx.recv() => {
                        match cmd {
                            Some(RpkiCommand::GetState { reply_tx }) => {
                                let state = self.build_state("connected").await;
                                let _ = reply_tx.send(state);
                            }
                            None => {
                                tracing::info!("RpkiManager command channel closed — shutting down");
                                return;
                            }
                        }
                    }
                }
            }

            // Disconnected. Sleep before retry.
            tokio::time::sleep(retry_interval).await;
        }
    }

    /// Mark the VRP table as stale on disconnect (RFC 8210 §6 stale retention).
    /// The table contents are RETAINED — only stale=true is set.
    async fn mark_stale(&self) {
        let mut table = self.vrp_table.write().await;
        table.stale = true;
        tracing::info!(
            vrp_count = table.vrp_count(),
            "RTR disconnected — VRP table marked stale (RFC 8210 §6 retention)"
        );
    }

    /// Build an RpkiState snapshot for GetState responses.
    async fn build_state(&self, connection_state: &str) -> RpkiState {
        let table = self.vrp_table.read().await;
        RpkiState {
            connection_state: connection_state.to_string(),
            vrp_count: table.vrp_count() as u32,
            session_id: table.session_id,
            last_serial: table.serial,
            stale: table.stale,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, SocketAddr};
    use std::time::Duration;
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpListener;
    use tokio::time::timeout;

    /// Build a CacheResponse PDU bytes: version, type=3, session_id, length=8
    fn cache_response(session_id: u16) -> Vec<u8> {
        let mut pdu = vec![1u8, 3];
        pdu.extend_from_slice(&session_id.to_be_bytes());
        pdu.extend_from_slice(&8u32.to_be_bytes());
        pdu
    }

    /// Build an IPv4Prefix PDU: type=4, announce flag, 20 bytes
    fn ipv4_prefix(flags: u8, prefix_len: u8, max_len: u8, prefix: [u8; 4], asn: u32) -> Vec<u8> {
        let mut pdu = vec![1u8, 4, 0, 0];
        pdu.extend_from_slice(&20u32.to_be_bytes());
        pdu.push(flags);
        pdu.push(prefix_len);
        pdu.push(max_len);
        pdu.push(0);
        pdu.extend_from_slice(&prefix);
        pdu.extend_from_slice(&asn.to_be_bytes());
        pdu
    }

    /// Build an EndOfData PDU v1: type=7, 24 bytes
    fn end_of_data(session_id: u16, serial: u32) -> Vec<u8> {
        let mut pdu = vec![1u8, 7];
        pdu.extend_from_slice(&session_id.to_be_bytes());
        pdu.extend_from_slice(&24u32.to_be_bytes());
        pdu.extend_from_slice(&serial.to_be_bytes());
        pdu.extend_from_slice(&3600u32.to_be_bytes()); // refresh
        pdu.extend_from_slice(&600u32.to_be_bytes()); // retry
        pdu.extend_from_slice(&7200u32.to_be_bytes()); // expire
        pdu
    }

    /// Build a SerialQuery check helper.
    /// Returns the raw bytes the client sent to the mock server after reading 12 bytes.
    async fn read_pdu_from_client(stream: &mut tokio::net::TcpStream) -> Vec<u8> {
        use tokio::io::AsyncReadExt;
        let mut header = [0u8; 8];
        stream.read_exact(&mut header).await.unwrap();
        let length = u32::from_be_bytes([header[4], header[5], header[6], header[7]]) as usize;
        let mut full = header.to_vec();
        if length > 8 {
            let mut rest = vec![0u8; length - 8];
            stream.read_exact(&mut rest).await.unwrap();
            full.extend_from_slice(&rest);
        }
        full
    }

    /// Spawn an RpkiManager connected to a mock server at `addr`.
    async fn spawn_manager(
        addr: SocketAddr,
        vrp_table: Arc<RwLock<VrpTable>>,
        rib_tx: mpsc::Sender<RibCommand>,
        rx: mpsc::Receiver<RpkiCommand>,
    ) {
        let mgr = RpkiManager::new(addr.to_string(), vrp_table, rib_tx, rx);
        tokio::spawn(mgr.run());
    }

    /// Spawn an RpkiManager with a fast retry interval for reconnect tests.
    async fn spawn_manager_fast_retry(
        addr: SocketAddr,
        vrp_table: Arc<RwLock<VrpTable>>,
        rib_tx: mpsc::Sender<RibCommand>,
        rx: mpsc::Receiver<RpkiCommand>,
    ) {
        let mgr = RpkiManager::new(addr.to_string(), vrp_table, rib_tx, rx)
            .with_retry_interval(tokio::time::Duration::from_millis(50));
        tokio::spawn(mgr.run());
    }

    #[tokio::test]
    async fn test_reset_query_flow_populates_vrp_table() {
        // Bind mock RTR server on a random port.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let vrp_table: Arc<RwLock<VrpTable>> = Arc::new(RwLock::new(VrpTable::new()));
        let vrp_table_clone = Arc::clone(&vrp_table);

        let (rib_tx, mut rib_rx) = mpsc::channel::<RibCommand>(4);
        let (_rpki_tx, rpki_rx) = mpsc::channel::<RpkiCommand>(4);

        // Spawn manager.
        spawn_manager(addr, Arc::clone(&vrp_table), rib_tx, rpki_rx).await;

        // Accept connection from manager.
        let (mut server_stream, _) = timeout(Duration::from_secs(5), listener.accept())
            .await
            .unwrap()
            .unwrap();

        // Read Reset Query from client.
        let client_pdu = read_pdu_from_client(&mut server_stream).await;
        assert_eq!(client_pdu[1], 2, "manager should send Reset Query (type=2)");

        // Send: CacheResponse + 2 IPv4Prefix announcements + EndOfData.
        let session_id = 7u16;
        server_stream
            .write_all(&cache_response(session_id))
            .await
            .unwrap();
        server_stream
            .write_all(&ipv4_prefix(FLAG_ANNOUNCE, 24, 24, [192, 168, 1, 0], 65001))
            .await
            .unwrap();
        server_stream
            .write_all(&ipv4_prefix(FLAG_ANNOUNCE, 16, 24, [10, 0, 0, 0], 65002))
            .await
            .unwrap();
        server_stream
            .write_all(&end_of_data(session_id, 100))
            .await
            .unwrap();
        server_stream.flush().await.unwrap();

        // Wait for RpkiVrpUpdate command.
        let cmd = timeout(Duration::from_secs(5), rib_rx.recv())
            .await
            .expect("timeout waiting for RpkiVrpUpdate")
            .expect("channel closed");
        assert!(
            matches!(cmd, RibCommand::RpkiVrpUpdate),
            "expected RpkiVrpUpdate"
        );

        // Verify VrpTable was populated.
        let table = vrp_table_clone.read().await;
        assert_eq!(table.vrp_count(), 2, "should have 2 VRPs");
        assert_eq!(table.serial, 100);
        assert_eq!(table.session_id, session_id);
        assert!(
            !table.stale,
            "table should not be stale after successful EndOfData"
        );

        // Verify specific VRP is present.
        let key = (Ipv4Addr::new(192, 168, 1, 0), 24u8);
        assert!(
            table.v4.contains_key(&key),
            "192.168.1.0/24 should be in VRP table"
        );
    }

    #[tokio::test]
    async fn test_stale_retention_on_disconnect() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let vrp_table: Arc<RwLock<VrpTable>> = Arc::new(RwLock::new(VrpTable::new()));
        let vrp_table_clone = Arc::clone(&vrp_table);

        let (rib_tx, mut rib_rx) = mpsc::channel::<RibCommand>(4);
        let (_rpki_tx, rpki_rx) = mpsc::channel::<RpkiCommand>(4);

        spawn_manager(addr, Arc::clone(&vrp_table), rib_tx, rpki_rx).await;

        let (mut server_stream, _) = timeout(Duration::from_secs(5), listener.accept())
            .await
            .unwrap()
            .unwrap();

        // Read Reset Query.
        let _ = read_pdu_from_client(&mut server_stream).await;

        // Send one VRP then EndOfData.
        let session_id = 3u16;
        server_stream
            .write_all(&cache_response(session_id))
            .await
            .unwrap();
        server_stream
            .write_all(&ipv4_prefix(FLAG_ANNOUNCE, 24, 24, [10, 1, 0, 0], 65010))
            .await
            .unwrap();
        server_stream
            .write_all(&end_of_data(session_id, 50))
            .await
            .unwrap();
        server_stream.flush().await.unwrap();

        // Wait for VRP update.
        let _ = timeout(Duration::from_secs(5), rib_rx.recv())
            .await
            .unwrap()
            .unwrap();

        // Drop server stream to simulate disconnect (EOF).
        drop(server_stream);

        // Give manager time to process EOF and set stale=true.
        tokio::time::sleep(Duration::from_millis(100)).await;

        // Verify stale=true AND vrp_count > 0 (table retained, not flushed).
        let table = vrp_table_clone.read().await;
        assert!(table.stale, "table should be stale after disconnect");
        assert!(
            table.vrp_count() > 0,
            "table should retain VRPs on disconnect (RFC 8210 §6)"
        );
    }

    #[tokio::test]
    async fn test_reconnect_with_same_session_id_sends_serial_query() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let vrp_table: Arc<RwLock<VrpTable>> = Arc::new(RwLock::new(VrpTable::new()));

        let (rib_tx, mut rib_rx) = mpsc::channel::<RibCommand>(4);
        let (_rpki_tx, rpki_rx) = mpsc::channel::<RpkiCommand>(4);

        // Use fast retry (50ms) so the test doesn't need to wait 60s.
        spawn_manager_fast_retry(addr, Arc::clone(&vrp_table), rib_tx, rpki_rx).await;

        // ── First connection: full Reset Query flow ──
        let (mut server_stream, _) = timeout(Duration::from_secs(5), listener.accept())
            .await
            .unwrap()
            .unwrap();

        let reset_query = read_pdu_from_client(&mut server_stream).await;
        assert_eq!(
            reset_query[1], 2,
            "first connection: expect Reset Query (type=2)"
        );

        let session_id = 42u16;
        server_stream
            .write_all(&cache_response(session_id))
            .await
            .unwrap();
        server_stream
            .write_all(&ipv4_prefix(FLAG_ANNOUNCE, 24, 24, [192, 168, 1, 0], 65001))
            .await
            .unwrap();
        server_stream
            .write_all(&end_of_data(session_id, 200))
            .await
            .unwrap();
        server_stream.flush().await.unwrap();

        // Wait for RpkiVrpUpdate.
        let _ = timeout(Duration::from_secs(5), rib_rx.recv())
            .await
            .unwrap()
            .unwrap();

        // Drop first connection (simulate disconnect).
        drop(server_stream);

        // ── Second connection: manager will reconnect after 50ms retry interval ──
        let (mut server_stream2, _) = timeout(Duration::from_secs(5), listener.accept())
            .await
            .unwrap()
            .unwrap();

        let second_pdu = read_pdu_from_client(&mut server_stream2).await;
        assert_eq!(
            second_pdu[1], 1,
            "second connection: expect Serial Query (type=1)"
        );

        // Verify session_id and serial in SerialQuery.
        let sent_session_id = u16::from_be_bytes([second_pdu[2], second_pdu[3]]);
        let sent_serial =
            u32::from_be_bytes([second_pdu[8], second_pdu[9], second_pdu[10], second_pdu[11]]);
        assert_eq!(
            sent_session_id, session_id,
            "Serial Query must carry last known session_id"
        );
        assert_eq!(
            sent_serial, 200,
            "Serial Query must carry last known serial"
        );
    }

    #[tokio::test]
    async fn test_withdrawal_removes_vrp_from_table() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let vrp_table: Arc<RwLock<VrpTable>> = Arc::new(RwLock::new(VrpTable::new()));
        let vrp_table_clone = Arc::clone(&vrp_table);

        let (rib_tx, mut rib_rx) = mpsc::channel::<RibCommand>(4);
        let (_rpki_tx, rpki_rx) = mpsc::channel::<RpkiCommand>(4);

        // Use fast retry (50ms) so the test doesn't need to wait 60s.
        spawn_manager_fast_retry(addr, Arc::clone(&vrp_table), rib_tx, rpki_rx).await;

        // ── First connection: populate table with Reset Query ──
        let (mut server_stream, _) = timeout(Duration::from_secs(5), listener.accept())
            .await
            .unwrap()
            .unwrap();

        let _ = read_pdu_from_client(&mut server_stream).await; // Read Reset Query

        let session_id = 9u16;
        server_stream
            .write_all(&cache_response(session_id))
            .await
            .unwrap();
        // Announce one VRP
        server_stream
            .write_all(&ipv4_prefix(FLAG_ANNOUNCE, 24, 24, [172, 16, 0, 0], 65100))
            .await
            .unwrap();
        server_stream
            .write_all(&end_of_data(session_id, 10))
            .await
            .unwrap();
        server_stream.flush().await.unwrap();

        // Wait for first VRP update.
        let _ = timeout(Duration::from_secs(5), rib_rx.recv())
            .await
            .unwrap()
            .unwrap();

        // Verify VRP is present.
        {
            let table = vrp_table_clone.read().await;
            assert_eq!(table.vrp_count(), 1, "should have 1 VRP after Reset Query");
        }

        // ── Second session: incremental update with withdrawal ──
        // Disconnect first connection — manager reconnects after 50ms.
        drop(server_stream);

        let (mut server_stream2, _) = timeout(Duration::from_secs(5), listener.accept())
            .await
            .unwrap()
            .unwrap();

        let second_pdu = read_pdu_from_client(&mut server_stream2).await;
        assert_eq!(
            second_pdu[1], 1,
            "second connection: expect Serial Query (type=1)"
        );

        // Send CacheResponse (same session_id) + Withdrawal + EndOfData.
        server_stream2
            .write_all(&cache_response(session_id))
            .await
            .unwrap();
        // Withdraw the VRP we just announced (flags=0 = withdraw)
        server_stream2
            .write_all(&ipv4_prefix(0u8, 24, 24, [172, 16, 0, 0], 65100))
            .await
            .unwrap();
        server_stream2
            .write_all(&end_of_data(session_id, 11))
            .await
            .unwrap();
        server_stream2.flush().await.unwrap();

        // Wait for second VRP update.
        let _ = timeout(Duration::from_secs(5), rib_rx.recv())
            .await
            .unwrap()
            .unwrap();

        // Verify VRP was removed.
        let table = vrp_table_clone.read().await;
        assert_eq!(
            table.vrp_count(),
            0,
            "VRP should be removed after withdrawal"
        );
    }
}
