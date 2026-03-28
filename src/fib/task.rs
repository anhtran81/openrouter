use crate::fib::{FibSink, FibSinkV6};
use ipnetwork::{Ipv4Network, Ipv6Network};
use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr};
use tokio::sync::mpsc;

/// Commands accepted by FibSyncTask.
pub(crate) enum FibCommand {
    /// Full snapshot of the desired FIB state: prefix → gateway.
    Sync(HashMap<Ipv4Network, Ipv4Addr>),
}

/// A Tokio actor that reconciles Loc-RIB snapshots into kernel FIB operations.
///
/// It maintains `last_pushed` to compute a minimal diff and calls `FibSink`
/// methods for each add/delete. Errors are logged via `tracing::warn` and do
/// not abort the reconcile loop.
pub(crate) struct FibSyncTask<F: FibSink> {
    rx: mpsc::Receiver<FibCommand>,
    fib: F,
    last_pushed: HashMap<Ipv4Network, Ipv4Addr>,
}

impl<F: FibSink> FibSyncTask<F> {
    pub(crate) fn new(rx: mpsc::Receiver<FibCommand>, fib: F) -> Self {
        Self {
            rx,
            fib,
            last_pushed: HashMap::new(),
        }
    }

    /// Run the actor loop. Returns when the sender side is dropped.
    pub(crate) async fn run(mut self) {
        while let Some(cmd) = self.rx.recv().await {
            match cmd {
                FibCommand::Sync(snapshot) => {
                    self.reconcile(snapshot).await;
                }
            }
        }
    }

    /// Diff `new` against `last_pushed` and issue minimal FIB operations.
    async fn reconcile(&mut self, new: HashMap<Ipv4Network, Ipv4Addr>) {
        // ADD: entries that are new or whose gateway has changed
        for (&prefix, &gateway) in &new {
            if self.last_pushed.get(&prefix) != Some(&gateway) {
                if let Err(e) = self.fib.add_route(prefix, gateway).await {
                    tracing::warn!(%prefix, %gateway, error=%e, "FIB add failed");
                }
            }
        }

        // DELETE: entries that are in last_pushed but not in new
        let to_delete: Vec<(Ipv4Network, Ipv4Addr)> = self
            .last_pushed
            .iter()
            .filter(|(prefix, _)| !new.contains_key(prefix))
            .map(|(&prefix, &gateway)| (prefix, gateway))
            .collect();

        for (prefix, gateway) in to_delete {
            if let Err(e) = self.fib.del_route(prefix, gateway).await {
                tracing::warn!(%prefix, %gateway, error=%e, "FIB del failed");
            }
        }

        self.last_pushed = new;
    }
}

// ── IPv6 FIB actor ────────────────────────────────────────────────────────────

/// Commands accepted by FibSyncTaskV6.
pub(crate) enum FibCommandV6 {
    /// Full snapshot of the desired IPv6 FIB state: prefix → (gateway, oif).
    Sync(HashMap<Ipv6Network, (Ipv6Addr, Option<u32>)>),
}

/// A Tokio actor that reconciles IPv6 Loc-RIB snapshots into kernel FIB operations.
///
/// It maintains `last_pushed` to compute a minimal diff and calls `FibSinkV6`
/// methods for each add/delete. Errors are logged via `tracing::warn` and do
/// not abort the reconcile loop.
pub(crate) struct FibSyncTaskV6<F: FibSinkV6> {
    rx: mpsc::Receiver<FibCommandV6>,
    fib: F,
    last_pushed: HashMap<Ipv6Network, (Ipv6Addr, Option<u32>)>,
}

impl<F: FibSinkV6> FibSyncTaskV6<F> {
    pub(crate) fn new(rx: mpsc::Receiver<FibCommandV6>, fib: F) -> Self {
        Self {
            rx,
            fib,
            last_pushed: HashMap::new(),
        }
    }

    /// Run the actor loop. Returns when the sender side is dropped.
    pub(crate) async fn run(mut self) {
        while let Some(cmd) = self.rx.recv().await {
            match cmd {
                FibCommandV6::Sync(snapshot) => {
                    self.reconcile_v6(snapshot).await;
                }
            }
        }
    }

    /// Diff `new` against `last_pushed` and issue minimal IPv6 FIB operations.
    pub(crate) async fn reconcile_v6(
        &mut self,
        new: HashMap<Ipv6Network, (Ipv6Addr, Option<u32>)>,
    ) {
        // ADD: entries that are new or whose gateway/oif has changed
        for (&prefix, &(gateway, oif)) in &new {
            if self.last_pushed.get(&prefix) != Some(&(gateway, oif)) {
                if let Err(e) = self.fib.add_route_v6(prefix, gateway, oif).await {
                    tracing::warn!(%prefix, %gateway, error=%e, "FIB V6 add failed");
                }
            }
        }

        // DELETE: entries that are in last_pushed but not in new
        let to_delete: Vec<(Ipv6Network, Ipv6Addr)> = self
            .last_pushed
            .iter()
            .filter(|(prefix, _)| !new.contains_key(prefix))
            .map(|(&prefix, &(gateway, _))| (prefix, gateway))
            .collect();

        for (prefix, gateway) in to_delete {
            if let Err(e) = self.fib.del_route_v6(prefix, gateway).await {
                tracing::warn!(%prefix, %gateway, error=%e, "FIB V6 del failed");
            }
        }

        self.last_pushed = new;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fib::MockFibSink;
    use std::str::FromStr;
    use tokio::time::Duration;

    fn net(s: &str) -> Ipv4Network {
        Ipv4Network::from_str(s).unwrap()
    }

    fn gw(s: &str) -> Ipv4Addr {
        s.parse().unwrap()
    }

    fn snapshot(entries: &[(&str, &str)]) -> HashMap<Ipv4Network, Ipv4Addr> {
        entries.iter().map(|(p, g)| (net(p), gw(g))).collect()
    }

    #[tokio::test]
    async fn reconcile_adds_new_route() {
        let mut mock = MockFibSink::new();
        mock.expect_add_route()
            .once()
            .withf(|p, g| {
                *p == Ipv4Network::from_str("10.0.0.0/24").unwrap()
                    && *g == "192.168.1.1".parse::<Ipv4Addr>().unwrap()
            })
            .returning(|_, _| Ok(()));
        mock.expect_del_route().never();

        let (_tx, rx) = mpsc::channel(8);
        let mut task = FibSyncTask::new(rx, mock);
        task.reconcile(snapshot(&[("10.0.0.0/24", "192.168.1.1")]))
            .await;
    }

    #[tokio::test]
    async fn reconcile_deletes_removed_route() {
        let mut mock = MockFibSink::new();
        mock.expect_del_route().once().returning(|_, _| Ok(()));
        mock.expect_add_route().never();

        let (_tx, rx) = mpsc::channel(8);
        let mut task = FibSyncTask::new(rx, mock);
        // Pre-seed last_pushed
        task.last_pushed = snapshot(&[("10.0.0.0/24", "192.168.1.1")]);
        // Send empty snapshot
        task.reconcile(HashMap::new()).await;
    }

    #[tokio::test]
    async fn reconcile_updates_gateway_on_change() {
        let mut mock = MockFibSink::new();
        mock.expect_add_route()
            .once()
            .withf(|p, g| {
                *p == Ipv4Network::from_str("10.0.0.0/24").unwrap()
                    && *g == "192.168.1.2".parse::<Ipv4Addr>().unwrap()
            })
            .returning(|_, _| Ok(()));
        mock.expect_del_route().never();

        let (_tx, rx) = mpsc::channel(8);
        let mut task = FibSyncTask::new(rx, mock);
        task.last_pushed = snapshot(&[("10.0.0.0/24", "192.168.1.1")]);
        // Same prefix, different gateway
        task.reconcile(snapshot(&[("10.0.0.0/24", "192.168.1.2")]))
            .await;
    }

    #[tokio::test]
    async fn reconcile_no_op_when_unchanged() {
        let mut mock = MockFibSink::new();
        mock.expect_add_route().never();
        mock.expect_del_route().never();

        let (_tx, rx) = mpsc::channel(8);
        let mut task = FibSyncTask::new(rx, mock);
        task.last_pushed = snapshot(&[("10.0.0.0/24", "192.168.1.1")]);
        task.reconcile(snapshot(&[("10.0.0.0/24", "192.168.1.1")]))
            .await;
    }

    #[tokio::test]
    async fn reconcile_continues_on_add_failure() {
        let mut mock = MockFibSink::new();
        // Two prefixes; first returns Err, second returns Ok — both must be called
        let mut call_count = 0usize;
        mock.expect_add_route().times(2).returning(move |_, _| {
            call_count += 1;
            if call_count == 1 {
                Err(anyhow::anyhow!("simulated failure"))
            } else {
                Ok(())
            }
        });
        mock.expect_del_route().never();

        let (_tx, rx) = mpsc::channel(8);
        let mut task = FibSyncTask::new(rx, mock);
        task.reconcile(snapshot(&[
            ("10.0.0.0/24", "192.168.1.1"),
            ("10.1.0.0/24", "192.168.1.1"),
        ]))
        .await;
    }

    #[tokio::test]
    async fn reconcile_continues_on_del_failure() {
        let mut mock = MockFibSink::new();
        mock.expect_del_route()
            .once()
            .returning(|_, _| Err(anyhow::anyhow!("simulated del failure")));
        mock.expect_add_route().never();

        let (_tx, rx) = mpsc::channel(8);
        let mut task = FibSyncTask::new(rx, mock);
        task.last_pushed = snapshot(&[("10.0.0.0/24", "192.168.1.1")]);
        task.reconcile(HashMap::new()).await;
    }

    #[tokio::test]
    async fn fib_sync_task_processes_sync_command() {
        let mut mock = MockFibSink::new();
        mock.expect_add_route()
            .once()
            .withf(|p, g| {
                *p == Ipv4Network::from_str("10.0.0.0/24").unwrap()
                    && *g == "192.168.1.1".parse::<Ipv4Addr>().unwrap()
            })
            .returning(|_, _| Ok(()));
        mock.expect_del_route().never();

        let (tx, rx) = mpsc::channel(8);
        let task = FibSyncTask::new(rx, mock);
        tokio::spawn(task.run());

        let mut snap = HashMap::new();
        snap.insert(net("10.0.0.0/24"), gw("192.168.1.1"));
        tx.send(FibCommand::Sync(snap)).await.unwrap();

        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[cfg(test)]
mod tests_v6 {
    use super::*;
    use crate::fib::MockFibSinkV6;
    use std::str::FromStr;
    use tokio::time::Duration;

    fn net_v6(s: &str) -> Ipv6Network {
        Ipv6Network::from_str(s).unwrap()
    }

    fn gw_v6(s: &str) -> Ipv6Addr {
        s.parse().unwrap()
    }

    fn snapshot_v6(
        entries: &[(&str, &str, Option<u32>)],
    ) -> HashMap<Ipv6Network, (Ipv6Addr, Option<u32>)> {
        entries
            .iter()
            .map(|(p, g, oif)| (net_v6(p), (gw_v6(g), *oif)))
            .collect()
    }

    #[tokio::test]
    async fn reconcile_v6_adds_new_route() {
        let mut mock = MockFibSinkV6::new();
        mock.expect_add_route_v6()
            .once()
            .withf(|p, g, oif| {
                *p == Ipv6Network::from_str("2001:db8::/32").unwrap()
                    && *g == "2001:db8::1".parse::<Ipv6Addr>().unwrap()
                    && oif.is_none()
            })
            .returning(|_, _, _| Ok(()));
        mock.expect_del_route_v6().never();

        let (_tx, rx) = mpsc::channel(8);
        let mut task = FibSyncTaskV6::new(rx, mock);
        task.reconcile_v6(snapshot_v6(&[("2001:db8::/32", "2001:db8::1", None)]))
            .await;
    }

    #[tokio::test]
    async fn reconcile_v6_deletes_removed_route() {
        let mut mock = MockFibSinkV6::new();
        mock.expect_del_route_v6().once().returning(|_, _| Ok(()));
        mock.expect_add_route_v6().never();

        let (_tx, rx) = mpsc::channel(8);
        let mut task = FibSyncTaskV6::new(rx, mock);
        task.last_pushed = snapshot_v6(&[("2001:db8::/32", "2001:db8::1", None)]);
        task.reconcile_v6(HashMap::new()).await;
    }

    #[tokio::test]
    async fn reconcile_v6_updates_gateway_on_change() {
        let mut mock = MockFibSinkV6::new();
        mock.expect_add_route_v6()
            .once()
            .withf(|p, g, _oif| {
                *p == Ipv6Network::from_str("2001:db8::/32").unwrap()
                    && *g == "2001:db8::2".parse::<Ipv6Addr>().unwrap()
            })
            .returning(|_, _, _| Ok(()));
        mock.expect_del_route_v6().never();

        let (_tx, rx) = mpsc::channel(8);
        let mut task = FibSyncTaskV6::new(rx, mock);
        task.last_pushed = snapshot_v6(&[("2001:db8::/32", "2001:db8::1", None)]);
        task.reconcile_v6(snapshot_v6(&[("2001:db8::/32", "2001:db8::2", None)]))
            .await;
    }

    #[tokio::test]
    async fn reconcile_v6_no_op_when_unchanged() {
        let mut mock = MockFibSinkV6::new();
        mock.expect_add_route_v6().never();
        mock.expect_del_route_v6().never();

        let (_tx, rx) = mpsc::channel(8);
        let mut task = FibSyncTaskV6::new(rx, mock);
        task.last_pushed = snapshot_v6(&[("2001:db8::/32", "2001:db8::1", None)]);
        task.reconcile_v6(snapshot_v6(&[("2001:db8::/32", "2001:db8::1", None)]))
            .await;
    }

    #[tokio::test]
    async fn reconcile_v6_continues_on_add_failure() {
        let mut mock = MockFibSinkV6::new();
        let mut call_count = 0usize;
        mock.expect_add_route_v6()
            .times(2)
            .returning(move |_, _, _| {
                call_count += 1;
                if call_count == 1 {
                    Err(anyhow::anyhow!("simulated failure"))
                } else {
                    Ok(())
                }
            });
        mock.expect_del_route_v6().never();

        let (_tx, rx) = mpsc::channel(8);
        let mut task = FibSyncTaskV6::new(rx, mock);
        task.reconcile_v6(snapshot_v6(&[
            ("2001:db8::/32", "2001:db8::1", None),
            ("2001:db8:1::/48", "2001:db8::1", None),
        ]))
        .await;
    }

    #[tokio::test]
    async fn reconcile_v6_continues_on_del_failure() {
        let mut mock = MockFibSinkV6::new();
        mock.expect_del_route_v6()
            .once()
            .returning(|_, _| Err(anyhow::anyhow!("simulated del failure")));
        mock.expect_add_route_v6().never();

        let (_tx, rx) = mpsc::channel(8);
        let mut task = FibSyncTaskV6::new(rx, mock);
        task.last_pushed = snapshot_v6(&[("2001:db8::/32", "2001:db8::1", None)]);
        task.reconcile_v6(HashMap::new()).await;
    }

    #[tokio::test]
    async fn fib_sync_task_v6_processes_sync_command() {
        let mut mock = MockFibSinkV6::new();
        mock.expect_add_route_v6()
            .once()
            .withf(|p, g, oif| {
                *p == Ipv6Network::from_str("2001:db8::/32").unwrap()
                    && *g == "2001:db8::1".parse::<Ipv6Addr>().unwrap()
                    && oif.is_none()
            })
            .returning(|_, _, _| Ok(()));
        mock.expect_del_route_v6().never();

        let (tx, rx) = mpsc::channel(8);
        let task = FibSyncTaskV6::new(rx, mock);
        tokio::spawn(task.run());

        let mut snap = HashMap::new();
        snap.insert(net_v6("2001:db8::/32"), (gw_v6("2001:db8::1"), None));
        tx.send(FibCommandV6::Sync(snap)).await.unwrap();

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    #[tokio::test]
    async fn reconcile_v6_link_local_gateway_passes_oif() {
        let mut mock = MockFibSinkV6::new();
        mock.expect_add_route_v6()
            .once()
            .withf(|p, g, oif| {
                *p == Ipv6Network::from_str("2001:db8::/32").unwrap()
                    && *g == "fe80::1".parse::<Ipv6Addr>().unwrap()
                    && *oif == Some(42)
            })
            .returning(|_, _, _| Ok(()));
        mock.expect_del_route_v6().never();

        let (_tx, rx) = mpsc::channel(8);
        let mut task = FibSyncTaskV6::new(rx, mock);
        task.reconcile_v6(snapshot_v6(&[("2001:db8::/32", "fe80::1", Some(42))]))
            .await;
    }

    #[tokio::test]
    async fn reconcile_v6_global_gateway_passes_oif_none() {
        let mut mock = MockFibSinkV6::new();
        mock.expect_add_route_v6()
            .once()
            .withf(|p, g, oif| {
                *p == Ipv6Network::from_str("2001:db8::/32").unwrap()
                    && *g == "2001:db8::1".parse::<Ipv6Addr>().unwrap()
                    && oif.is_none()
            })
            .returning(|_, _, _| Ok(()));
        mock.expect_del_route_v6().never();

        let (_tx, rx) = mpsc::channel(8);
        let mut task = FibSyncTaskV6::new(rx, mock);
        task.reconcile_v6(snapshot_v6(&[("2001:db8::/32", "2001:db8::1", None)]))
            .await;
    }
}
