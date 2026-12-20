//! Android's notification actions, within the time Android gives them ([`crate::mobile`]): a
//! reply sent and its buffer marked read, and Quit, which must write the local history before
//! the process ends whatever a WeeChat that stops answering does.

use std::time::Duration;

use futures_util::future::join_all;

/// `work` within `limit`, as a whole (the reply and the read marker after it).
pub(crate) async fn within<T>(limit: Duration, work: impl Future<Output = Result<T, String>>) -> Result<T, String> {
    tokio::time::timeout(limit, work).await.unwrap_or_else(|_| Err("it took too long".to_owned()))
}

/// Quit: every core disconnected at once (each tells WeeChat what was read), for at most
/// `budget`, then each one's history written, whether or not its disconnect finished.
pub(crate) async fn quit_all<C: Clone, D: Future<Output = ()>, W: Future<Output = ()>>(
    cores: Vec<C>,
    budget: Duration,
    disconnect: impl Fn(C) -> D,
    write_history: impl Fn(C) -> W,
) {
    if tokio::time::timeout(budget, join_all(cores.iter().cloned().map(disconnect))).await.is_err() {
        tracing::warn!("quitting: a connection did not close in {} s", budget.as_secs_f32());
    }
    join_all(cores.into_iter().map(write_history)).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[tokio::test]
    async fn quit_writes_every_history_while_a_connection_hangs() {
        let written = Arc::new(Mutex::new(Vec::new()));
        let start = tokio::time::Instant::now();
        quit_all(
            vec!["hangs", "closes"],
            Duration::from_millis(200),
            async |core| {
                if core == "hangs" {
                    std::future::pending::<()>().await;
                }
            },
            async |core| written.lock().unwrap().push(core),
        )
        .await;
        assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
        assert_eq!(*written.lock().unwrap(), ["hangs", "closes"]);
    }

    #[tokio::test]
    async fn a_reply_whose_read_marker_hangs_ends_within_the_limit() {
        let start = tokio::time::Instant::now();
        let reply = within(Duration::from_millis(200), async {
            // Sent; then marking it read waits on a WeeChat that stopped answering.
            std::future::pending::<()>().await;
            Ok(())
        });
        assert_eq!(reply.await, Err("it took too long".to_owned()));
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}
