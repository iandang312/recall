//! When the core should exit on its own: after the last session has been gone for a grace period.

use std::future::pending;
use std::time::Duration;

use tokio::sync::watch;

/// Resolves once the session count has been zero for `grace`, with no registration in between.
/// Never resolves when `grace` is `None`, or if the sender is dropped while sessions are open.
///
/// The rules, so a core nobody uses cannot live forever:
/// - The timer starts when this is called if the count is already zero (startup).
/// - Any change of the count cancels a running timer. If the count is back at zero,
///   a fresh full `grace` starts, even when the count went 0 -> 1 -> 0 between two polls.
/// - Registrations win ties: a registration published at the same instant the timer
///   fires cancels the exit. The `select!` is `biased` toward count changes, and after
///   the timer fires the count is re-checked for a change that hasn't been polled yet.
/// - If the sender is dropped while the count is zero, nobody can register any more,
///   so this resolves right away instead of waiting out the rest of the grace period.
pub async fn idle_exit(mut count: watch::Receiver<usize>, grace: Option<Duration>) {
    let Some(grace) = grace else {
        return pending().await;
    };

    loop {
        let sessions_open = *count.borrow_and_update() > 0;

        if sessions_open {
            if count.changed().await.is_err() {
                return pending().await;
            }
            continue;
        }

        tokio::select! {
            biased;
            changed = count.changed() => {
                if changed.is_err() {
                    return;
                }
            }
            _ = tokio::time::sleep(grace) => {
                if !count.has_changed().unwrap_or(false) {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::{Registration, Registry};
    use tokio::task::{JoinHandle, yield_now};

    const GRACE: Duration = Duration::from_secs(60);

    fn spawn_idle_exit(count: &watch::Sender<usize>, grace: Option<Duration>) -> JoinHandle<()> {
        tokio::spawn(idle_exit(count.subscribe(), grace))
    }

    /// Moves paused time forward. The task gets to run both before (so it has seen any
    /// earlier count change and started its timer) and after (so it can react).
    async fn advance(duration: Duration) {
        yield_now().await;
        tokio::time::advance(duration).await;
        yield_now().await;
    }

    #[tokio::test(start_paused = true)]
    async fn resolves_after_grace_when_count_starts_at_zero() {
        let (sender, _receiver) = watch::channel(0);
        let task = spawn_idle_exit(&sender, Some(GRACE));

        advance(GRACE).await;

        assert!(task.is_finished());
    }

    #[tokio::test(start_paused = true)]
    async fn does_not_resolve_before_grace() {
        let (sender, _receiver) = watch::channel(0);
        let task = spawn_idle_exit(&sender, Some(GRACE));

        advance(GRACE - Duration::from_secs(1)).await;
        assert!(!task.is_finished());

        advance(Duration::from_secs(1)).await;
        assert!(task.is_finished());
    }

    #[tokio::test(start_paused = true)]
    async fn registration_during_grace_cancels_the_exit() {
        let (sender, _receiver) = watch::channel(0);
        let task = spawn_idle_exit(&sender, Some(GRACE));

        advance(GRACE / 2).await;
        sender.send_replace(1);
        advance(GRACE * 10).await;

        assert!(!task.is_finished());
    }

    #[tokio::test(start_paused = true)]
    async fn dropping_back_to_zero_restarts_the_full_grace() {
        let (sender, _receiver) = watch::channel(0);
        let task = spawn_idle_exit(&sender, Some(GRACE));

        advance(GRACE / 2).await;
        sender.send_replace(1);
        advance(GRACE / 2).await;
        sender.send_replace(0);
        advance(Duration::from_millis(1)).await;

        advance(GRACE - Duration::from_secs(1)).await;
        assert!(!task.is_finished());

        advance(Duration::from_secs(1)).await;
        assert!(task.is_finished());
    }

    #[tokio::test(start_paused = true)]
    async fn starts_the_timer_when_the_last_session_leaves() {
        let (sender, _receiver) = watch::channel(1);
        let task = spawn_idle_exit(&sender, Some(GRACE));

        advance(GRACE * 10).await;
        assert!(!task.is_finished());

        sender.send_replace(0);
        advance(GRACE - Duration::from_secs(1)).await;
        assert!(!task.is_finished());

        advance(Duration::from_secs(1)).await;
        assert!(task.is_finished());
    }

    #[tokio::test(start_paused = true)]
    async fn never_resolves_without_a_grace_period() {
        let (sender, _receiver) = watch::channel(0);
        let task = spawn_idle_exit(&sender, None);

        advance(GRACE * 1000).await;

        assert!(!task.is_finished());
    }

    #[tokio::test(start_paused = true)]
    async fn stays_pending_while_sessions_are_open() {
        let (sender, _receiver) = watch::channel(2);
        let task = spawn_idle_exit(&sender, Some(GRACE));

        advance(GRACE * 10).await;
        assert!(!task.is_finished());

        sender.send_replace(1);
        advance(GRACE * 10).await;
        assert!(!task.is_finished());
    }

    #[tokio::test(start_paused = true)]
    async fn stays_pending_if_the_sender_drops_while_sessions_are_open() {
        let (sender, _) = watch::channel(1);
        let task = spawn_idle_exit(&sender, Some(GRACE));
        drop(sender);

        advance(GRACE * 10).await;

        assert!(!task.is_finished());
    }

    #[tokio::test(start_paused = true)]
    async fn resolves_if_the_sender_drops_while_the_count_is_zero() {
        let (sender, _) = watch::channel(0);
        let task = spawn_idle_exit(&sender, Some(GRACE));
        drop(sender);

        yield_now().await;

        assert!(task.is_finished());
    }

    #[tokio::test(start_paused = true)]
    async fn resolves_if_the_sender_drops_while_waiting_at_zero() {
        let (sender, _) = watch::channel(0);
        let task = spawn_idle_exit(&sender, Some(GRACE));

        yield_now().await;
        drop(sender);
        yield_now().await;

        assert!(task.is_finished());
    }

    #[tokio::test(start_paused = true)]
    async fn stays_pending_if_the_sender_drops_while_waiting_with_sessions_open() {
        let (sender, _) = watch::channel(1);
        let task = spawn_idle_exit(&sender, Some(GRACE));

        yield_now().await;
        drop(sender);
        advance(GRACE * 10).await;

        assert!(!task.is_finished());
    }

    /// A session joins and leaves with no yield in between, so the task never sees it.
    #[tokio::test(start_paused = true)]
    async fn a_registration_and_leave_between_polls_restarts_the_full_grace() {
        let (sender, _) = watch::channel(0);
        let task = spawn_idle_exit(&sender, Some(GRACE));

        advance(GRACE / 2).await;
        sender.send_replace(1);
        sender.send_replace(0);
        advance(Duration::from_millis(1)).await;

        advance(GRACE - Duration::from_secs(1)).await;
        assert!(!task.is_finished());

        advance(Duration::from_secs(1)).await;
        assert!(task.is_finished());
    }

    /// Time moves to exactly the deadline without letting the task run, then a session
    /// registers before it does. Repeated because one trial can pass by luck: without
    /// the tie-break this failed about half the time.
    #[tokio::test(start_paused = true)]
    async fn a_registration_at_the_instant_the_timer_fires_wins() {
        for _ in 0..50 {
            let (sender, _) = watch::channel(0);
            let task = spawn_idle_exit(&sender, Some(GRACE));

            yield_now().await;
            tokio::time::advance(GRACE).await;
            sender.send_replace(1);
            yield_now().await;

            assert!(!task.is_finished());
            task.abort();
        }
    }

    #[tokio::test(start_paused = true)]
    async fn works_with_a_real_registry() {
        let registry = Registry::new();
        let task = tokio::spawn(idle_exit(registry.subscribe(), Some(GRACE)));
        let registration = Registration {
            harness: "claude-code".to_string(),
            harness_version: None,
            cwd: None,
        };

        advance(GRACE / 2).await;
        registry.register("a", registration);
        advance(GRACE * 10).await;
        assert!(!task.is_finished());

        registry.unregister("a");
        advance(GRACE - Duration::from_secs(1)).await;
        assert!(!task.is_finished());

        advance(Duration::from_secs(1)).await;
        assert!(task.is_finished());
    }
}
