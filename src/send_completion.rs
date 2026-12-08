//! Finish a one-shot send on recipient acceptance, not retries for every device.
use std::time::Duration;
use rustpush::{PushError, SendResult};
use tokio::{sync::broadcast, task::JoinHandle};
use tokio_util::task::AbortOnDropHandle;

type Error = Box<dyn std::error::Error + Send + Sync>;

pub async fn finish<T: Clone>(
    mut progress: broadcast::Receiver<(T, SendResult)>,
    handle: Option<JoinHandle<Result<(), PushError>>>,
    is_recipient: impl Fn(&T) -> bool,
    limit: Duration,
) -> Result<(), Error> {
    // Never leave the library's long device-retry task running after this command finishes.
    let mut task = handle.map(AbortOnDropHandle::new);
    tokio::time::timeout(limit, async {
        let mut rejection = None;
        loop {
            match progress.recv().await {
                Ok((target, SendResult::Sent)) if is_recipient(&target) => return Ok(()),
                Ok((target, SendResult::APSError(code))) if is_recipient(&target) => {
                    rejection = Some(format!("Apple push rejected a recipient target: {code}"));
                },
                Ok((target, SendResult::TimedOut)) if is_recipient(&target) => {
                    rejection = Some("A recipient target timed out; delivery unknown. Do not automatically resend.".to_string());
                },
                Ok(_) => {}, // Sender-device sync acceptance is not recipient acceptance.
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    return Err("Send acknowledgement stream overflowed; delivery unknown. Do not automatically resend.".into());
                },
                Err(broadcast::error::RecvError::Closed) => {
                    if let Some(task) = task.as_mut() { (&mut *task).await??; }
                    return Err(rejection.unwrap_or_else(|| "No recipient acknowledgement observed; delivery unknown. Do not automatically resend.".to_string()).into());
                },
            }
        }
    }).await.map_err(|_| "Send acknowledgement timed out; delivery unknown. Do not automatically resend.")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

    struct Dropped(Arc<AtomicBool>);
    impl Drop for Dropped {
        fn drop(&mut self) { self.0.store(true, Ordering::SeqCst); }
    }

    #[tokio::test]
    async fn recipient_acceptance_finishes_while_other_device_retries_are_pending() {
        let (sender, receiver) = broadcast::channel(4);
        let dropped = Arc::new(AtomicBool::new(false));
        let task_flag = dropped.clone();
        let task = tokio::spawn(async move {
            let _guard = Dropped(task_flag);
            assert!(sender.send(("recipient", SendResult::Sent)).is_ok());
            std::future::pending::<()>().await;
            Ok(())
        });
        finish(receiver, Some(task), |target| *target == "recipient", Duration::from_secs(1)).await.unwrap();
        tokio::task::yield_now().await;
        assert!(dropped.load(Ordering::SeqCst), "retry task must be cancelled after acknowledgement");
    }

    #[tokio::test]
    async fn sender_sync_acceptance_does_not_report_recipient_success() {
        let (sender, receiver) = broadcast::channel(4);
        assert!(sender.send(("self", SendResult::Sent)).is_ok());
        let error = finish(receiver, None, |target| *target == "recipient", Duration::from_millis(20)).await.unwrap_err();
        assert!(error.to_string().contains("timed out"));
    }

    #[tokio::test]
    async fn rejection_is_reported_when_no_recipient_accepts() {
        let (sender, receiver) = broadcast::channel(4);
        assert!(sender.send(("recipient", SendResult::APSError(5030))).is_ok());
        drop(sender);
        let error = finish(receiver, None, |_| true, Duration::from_secs(1)).await.unwrap_err();
        assert!(error.to_string().contains("5030"));
    }

    #[tokio::test]
    async fn closed_stream_without_acknowledgement_is_not_success() {
        let (sender, receiver) = broadcast::channel::<(&str, SendResult)>(1);
        drop(sender);
        let error = finish(receiver, None, |_| true, Duration::from_secs(1)).await.unwrap_err();
        assert!(error.to_string().contains("No recipient acknowledgement"));
    }
}
