use super::*;
use tokio::time::{sleep, sleep_until, Instant};

// Moonlight starts its local bridge before prepareHostDisplay(), which can
// wait 25 s plus TLS/hello. Reserve that time in addition to normal startup.
const BRIDGE_TIMEOUT: Duration = Duration::from_secs(20);
const FIRST_FRAME_TIMEOUT: Duration = Duration::from_secs(50);
const POLL: Duration = Duration::from_millis(200);

enum Probe {
    NoReply,
    Rendered,
    Status(serde_json::Value),
}

impl Runtime {
    pub(super) async fn await_stream(&self, cancel: &CancellationToken) -> Result<()> {
        let viewing = self.session.lock().await.snapshot.viewing;
        wait_for_frame(cancel, viewing, || self.probe_stream(viewing)).await
    }

    async fn probe_stream(&self, viewing: bool) -> Result<Probe> {
        let (pipe, token, pid) = {
            let mut session = self.session.lock().await;
            let pid = session
                .child
                .as_mut()
                .and_then(|child| {
                    if matches!(child.try_wait(), Ok(Some(_))) {
                        return None;
                    }
                    child.id()
                })
                .ok_or_else(|| {
                    AppError::new(
                        ErrorCode::StreamFailed,
                        "Moonlight 在建立视频会话前退出，请检查主机采集与配对。",
                    )
                })?;
            // The stdout ready signal confirms rendering but not input isolation.
            if !viewing && session.verified.load(Ordering::SeqCst) {
                return Ok(Probe::Rendered);
            }
            (
                session.pipe_name.clone(),
                Zeroizing::new(session.token.to_string()),
                pid,
            )
        };
        match self
            .moonlight
            .ipc(&pipe, &token, "status", json!({}), pid)
            .await
        {
            Ok(status) => Ok(Probe::Status(status)),
            Err(error)
                if matches!(
                    error.code,
                    ErrorCode::PermissionDenied | ErrorCode::ProtocolUnsupported
                ) =>
            {
                Err(error)
            }
            Err(_) => Ok(Probe::NoReply),
        }
    }
}

async fn wait_for_frame<F, Fut>(
    cancel: &CancellationToken,
    viewing: bool,
    mut probe: F,
) -> Result<()>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<Probe>>,
{
    let start = Instant::now();
    let mut bridge_ready = false;
    let mut deadline = start + BRIDGE_TIMEOUT;
    let wait = async {
        loop {
            let sample = tokio::select! {
                biased;
                _ = sleep_until(deadline) => break,
                sample = probe() => sample?,
            };
            match sample {
                Probe::Rendered if !viewing => return Ok(()),
                Probe::Status(status) => {
                    if viewing && status["viewingSupported"] != true {
                        return Err(AppError::new(
                            ErrorCode::ProtocolUnsupported,
                            "Moonlight 不支持观看模式，请使用完整的新内核。",
                        ));
                    }
                    if !bridge_ready {
                        bridge_ready = true;
                        deadline = start + FIRST_FRAME_TIMEOUT;
                        tracing::info!(
                            elapsed_ms = start.elapsed().as_millis() as u64,
                            "Moonlight session interface ready, waiting for first rendered frame"
                        );
                    }
                    if status["connected"] == true {
                        if viewing && status["viewing"] != true {
                            return Err(AppError::new(
                                ErrorCode::ProtocolUnsupported,
                                "Moonlight 未启用观看模式，已停止连接。",
                            ));
                        }
                        return Ok(());
                    }
                }
                _ => {}
            }
            sleep(POLL.min(deadline.saturating_duration_since(Instant::now()))).await;
        }
        Err(AppError::new(
            ErrorCode::Timeout,
            if bridge_ready {
                "Moonlight 已启动，但 50 秒内未显示首帧。请检查被控端的显示输出和 Sunshine 串流状态后重试。"
            } else {
                "20 秒内未收到 Moonlight 会话接口的响应。请确认控制端使用完整的 LL 便携包后重试。"
            },
        ))
    };
    let result = tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(AppError::new(ErrorCode::Canceled, "连接已取消。")),
        result = wait => result,
    };
    let elapsed_ms = start.elapsed().as_millis() as u64;
    match &result {
        Ok(()) => tracing::info!(
            elapsed_ms,
            viewing,
            "Moonlight first rendered frame confirmed"
        ),
        Err(error) => tracing::info!(elapsed_ms, viewing, bridge_ready, code = ?error.code,
            "Moonlight startup ended before frame confirmation"),
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending() -> Probe {
        Probe::Status(json!({"connected": false, "viewingSupported": true}))
    }

    #[tokio::test(start_paused = true)]
    async fn display_preflight_can_finish_before_a_late_frame() {
        // Local IPC, 25 s display preflight, then launch and first render.
        let start = Instant::now();
        wait_for_frame(&CancellationToken::new(), false, || async {
            Ok(match start.elapsed().as_secs() {
                0 => Probe::NoReply,
                1..=30 => pending(),
                _ => Probe::Status(json!({"connected":true})),
            })
        })
        .await
        .unwrap();
        assert_eq!(start.elapsed(), Duration::from_secs(31));
    }

    #[tokio::test(start_paused = true)]
    async fn responding_bridge_without_frames_cannot_keep_extending_deadline() {
        let start = Instant::now();
        let error = wait_for_frame(&CancellationToken::new(), false, || async { Ok(pending()) })
            .await
            .unwrap_err();
        assert_eq!(start.elapsed(), FIRST_FRAME_TIMEOUT);
        assert!(error.retryable && error.message.contains("首帧"));
    }

    #[tokio::test(start_paused = true)]
    async fn unresponsive_bridge_has_its_own_deadline_even_inside_ipc() {
        let start = Instant::now();
        let error = wait_for_frame(&CancellationToken::new(), false, std::future::pending)
            .await
            .unwrap_err();
        assert_eq!(start.elapsed(), BRIDGE_TIMEOUT);
        assert!(error.retryable && error.message.contains("接口"));
    }

    #[tokio::test(start_paused = true)]
    async fn cancel_interrupts_slow_startup() {
        let cancel = CancellationToken::new();
        let trigger = cancel.clone();
        tokio::spawn(async move {
            sleep(Duration::from_secs(23)).await;
            trigger.cancel();
        });
        let start = Instant::now();
        let error = wait_for_frame(&cancel, false, || async {
            if start.elapsed() > POLL {
                std::future::pending::<()>().await;
            }
            Ok(pending())
        })
        .await
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::Canceled);
        assert_eq!(start.elapsed(), Duration::from_secs(23));
    }

    #[tokio::test(start_paused = true)]
    async fn viewing_requires_confirmation_even_after_stdout_ready() {
        let mut first = true;
        let error = wait_for_frame(&CancellationToken::new(), true, || {
            let sample = if std::mem::take(&mut first) {
                Probe::Rendered
            } else {
                Probe::Status(json!({"viewingSupported":true,"connected":true,"viewing":false}))
            };
            std::future::ready(Ok(sample))
        })
        .await
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::ProtocolUnsupported);
    }

    #[tokio::test(start_paused = true)]
    async fn early_exit_and_fast_success_do_not_wait_for_deadline() {
        let start = Instant::now();
        let cancel = CancellationToken::new();
        let error = wait_for_frame(&cancel, false, || async {
            Err(AppError::new(ErrorCode::StreamFailed, "exit"))
        })
        .await
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::StreamFailed);
        wait_for_frame(&cancel, false, || async { Ok(Probe::Rendered) })
            .await
            .unwrap();
        wait_for_frame(&cancel, true, || async {
            Ok(Probe::Status(
                json!({"viewingSupported":true,"connected":true,"viewing":true}),
            ))
        })
        .await
        .unwrap();
        assert_eq!(start.elapsed(), Duration::ZERO);
    }
}
