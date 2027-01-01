//! End the old remote session after a confirmed physical return. The worker
//! keeps its permit and cancellation token across the handoff, not its IPC.
use super::*;
use serde_json::Value;

pub(super) fn check_scope(expected: &str, actual: &str, cancel: &CancellationToken) -> Result<()> {
    if cancel.is_cancelled() || expected != actual {
        return Err(AppError::new(ErrorCode::Canceled, "连接已取消或账号已切换。"));
    }
    Ok(())
}

pub(super) fn check_host(expected: &str, actual: &str) -> Result<()> {
    if expected.is_empty() || !expected.eq_ignore_ascii_case(actual) {
        return Err(AppError::new(ErrorCode::PermissionDenied, "主机身份已变化，已停止自动重连。"));
    }
    Ok(())
}

impl SessionData {
    pub(super) fn fresh_channel(&mut self) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        self.pipe_name = format!("LLRemote-{id}");
        self.token = Zeroizing::new(format!(
            "{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple()
        ));
        self.verified = Arc::new(AtomicBool::new(false));
        id
    }
}

fn next_session(old: &SessionSnapshot, id: String) -> SessionSnapshot {
    SessionSnapshot {
        id: Some(id),
        requested_device_id: old.device_id.clone(),
        device_id: old.device_id.clone(),
        device_name: old.device_name.clone(),
        stage: if old.direct { "checkingHost" } else { "preparingNetwork" }.into(),
        attempt: 1,
        direct: old.direct,
        app: old.app.clone(),
        viewing: old.viewing,
        preferences: old.preferences.clone(),
        restore_window_mode: old.restore_window_mode.clone(),
        local_acceptance_paused: old.local_acceptance_paused,
        extension_available: old.extension_available,
        ..Default::default()
    }
}

async fn wait_for_release(cancel: &CancellationToken, since: tokio::time::Instant) -> Result<()> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(AppError::new(ErrorCode::Canceled, "已取消远控重连。")),
        _ = tokio::time::sleep_until(since + Duration::from_secs(4)) => Ok(()),
    }
}

impl Runtime {
    pub(super) async fn reopen_after_wake(&self, request: &mut ConnectRequest) -> Result<Device> {
        let _update = self.session_update.lock().await;
        let since = tokio::time::Instant::now();
        let (cancel, direct, expected, scope, device_id) = {
            let mut session = self.session.lock().await;
            if !std::mem::take(&mut session.reopen_after_wake) || session.child.is_some()
                || session.snapshot.stage != "reconnecting" || session.changing {
                return Err(AppError::new(ErrorCode::Busy, "上一次远控尚未退出，已停止重连。"));
            }
            let (expected, scope) = session.bound_host.clone().ok_or_else(||
                AppError::new(ErrorCode::PermissionDenied, "原主机身份不可用。"))?;
            let device_id = session.snapshot.device_id.clone().ok_or_else(||
                AppError::new(ErrorCode::SessionEnded, "原设备资料不可用。"))?;
            (session.cancel.clone(), session.direct, expected, scope, device_id)
        };
        if !direct {
            let _guard = self.administrative_lock.lock().await;
            check_scope(&scope, &self.store()?.account_scope, &cancel)?;
            // A borrowed network route must remain under its owner's control.
            self.nat.end_session_connection(None).await?;
        }
        wait_for_release(&cancel, since).await?;
        let mut session = self.session.lock().await;
        let device = {
            let store = self.store()?;
            check_scope(&scope, &store.account_scope, &cancel)?;
            store.device(&device_id)?
        };
        check_host(&expected, device.uuid.as_deref().unwrap_or_default())?;
        if self.exiting.load(Ordering::SeqCst) || session.snapshot.stage != "reconnecting" {
            return Err(AppError::new(ErrorCode::Canceled, "已停止远控重连。"));
        }
        request.device_id = Some(device_id);
        request.viewing = session.snapshot.viewing;
        let id = session.fresh_channel();
        if let Some(resume) = session.role_resume.as_mut() {
            resume.session_id = id.clone();
        }
        session.address = None;
        session.role_conflict_address = None;
        session.snapshot = next_session(&session.snapshot, id);
        self.emit_session(&session.snapshot);
        tracing::info!(direct, "Physical display starting new remote session");
        Ok(device)
    }
}

// These two exit codes are emitted by the bundled Moonlight only for a
// display recovery, before RTSP starts. No remote text or URL is logged.
pub(super) fn launch_exit(code: Option<i32>) -> AppError {
    match code {
        Some(75) => {
            tracing::warn!("Sunshine returned 503 during display recovery launch");
            AppError::new(ErrorCode::SunshineUnavailable, "被控端暂时无法恢复串流（503），请检查显示器与编码器。")
        }
        Some(76) => AppError::new(ErrorCode::Timeout, "等待被控端恢复串流超时。"),
        _ => AppError::new(ErrorCode::StreamFailed, "Moonlight 在建立视频会话前退出，请检查主机采集与配对。"),
    }
}

pub(super) async fn retry_launch<F, Fut>(cancel: &CancellationToken, mut launch: F) -> Result<()>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<()>>,
{
    // One logical recovery per wake. A fresh process re-reads the host's
    // running app and decides between launch and resume on each attempt.
    let start = tokio::time::Instant::now();
    let mut delays = [4, 8].into_iter();
    loop {
        if cancel.is_cancelled() {
            return Err(AppError::new(ErrorCode::Canceled, "已取消画面重连。"));
        }
        let error = match launch().await {
            Err(error) if matches!(error.code, ErrorCode::SunshineUnavailable | ErrorCode::Timeout) => error,
            result => return result,
        };
        let Some(seconds) = delays.next() else { return Err(error) };
        if start.elapsed() + Duration::from_secs(seconds) > Duration::from_secs(60) {
            return Err(error);
        }
        tracing::warn!(code = ?error.code, seconds, "Retrying physical display stream launch");
        tokio::select! {
            _ = cancel.cancelled() => return Err(AppError::new(ErrorCode::Canceled, "已取消画面重连。")),
            _ = tokio::time::sleep(Duration::from_secs(seconds)) => {}
        }
    }
}

#[derive(Default)]
pub(super) struct WakeRecovery {
    attempted: Option<(u32, u32)>,
}

impl WakeRecovery {
    // Consume the opportunity even when blocked. Closing a transfer window or
    // bringing a minimized stream forward much later must not cause a restart.
    pub(super) fn observe(&mut self, pid: u32, session: &SessionSnapshot) -> Option<u32> {
        let privacy = &session.privacy_screen;
        let wake = privacy.wake_id;
        if !privacy.no_frames_after_wake || wake == 0 || self.attempted == Some((pid, wake)) {
            return None;
        }
        self.attempted = Some((pid, wake));
        check_session(session, wake, true).ok().map(|_| wake)
    }
}

fn confirmed_return(privacy: &PrivacyScreenState, wake: u32, automatic: bool) -> bool {
    wake != 0 && privacy.wake_id == wake && privacy.available && privacy.virtual_privacy
        && !privacy.virtual_active && !privacy.physical_pending && !privacy.pending
        && privacy.mode.as_deref() == Some("disabled")
        && (!automatic || (privacy.no_frames_after_wake && privacy.video_state.as_deref() == Some("stalled")))
}

pub(super) fn check_session(session: &SessionSnapshot, wake: u32, automatic: bool) -> Result<()> {
    if session.stage != "streaming" || !confirmed_return(&session.privacy_screen, wake, automatic) {
        return Err(AppError::new(ErrorCode::Busy, "显示状态已变化，已保留当前串流。"));
    }
    if session.sharing.open {
        return Err(AppError::new(ErrorCode::Busy, "请先完成文件传输并关闭传输窗口，再重连画面。"));
    }
    if session.annotation.toolbar_open || session.annotation.strokes > 0 {
        return Err(AppError::new(ErrorCode::Busy, "请先清空标注并关闭画笔，再重连画面。"));
    }
    Ok(())
}

// Recheck the live stream before interrupting it. A missing field must not
// default to "safe to disconnect", even when the last UI snapshot was idle.
pub(super) fn idle_for_restart(status: &Value) -> bool {
    let privacy = &status["privacyScreen"];
    status["connected"] == true && status["sharing"]["open"] == false
        && status["annotation"]["toolbarOpen"] == false && status["annotation"]["strokes"] == 0
        && privacy["pending"] == false && privacy["virtualActive"] == false
        && privacy["physicalPending"] == false && privacy["mode"] == "disabled"
}

pub(super) fn still_safe(status: &Value, wake: u32, automatic: bool) -> bool {
    idle_for_restart(status)
        && serde_json::from_value::<PrivacyScreenState>(status["privacyScreen"].clone())
            .is_ok_and(|value| confirmed_return(&value, wake, automatic))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_session_preserves_target_viewing_and_quality_but_drops_live_state() {
        for direct in [true, false] {
            let mut old = stalled();
            old.direct = direct;
            old.id = Some("old".into());
            old.device_id = Some("saved".into());
            old.requested_device_id = Some("old-row".into());
            old.app = Some("Desktop".into());
            old.viewing = true;
            old.local_acceptance_paused = !direct;
            old.preferences = Some(StreamPreferences::default());
            old.started_at = Some("old".into());
            old.sharing.available = true;
            old.annotation.strokes = 2;
            let new = next_session(&old, "new".into());
            assert_eq!(new.id.as_deref(), Some("new"));
            assert_eq!(new.stage, if direct { "checkingHost" } else { "preparingNetwork" });
            assert_eq!(new.direct, direct);
            assert_eq!(new.requested_device_id, old.device_id);
            assert_eq!(new.app, old.app);
            assert_eq!(new.preferences, old.preferences);
            assert!(new.viewing && new.started_at.is_none() && new.pin.is_none());
            assert_eq!(new.local_acceptance_paused, !direct);
            assert!(!new.sharing.available && new.annotation.strokes == 0);
            assert_eq!(new.privacy_screen.wake_id, 0);
            assert!(WakeRecovery::default().observe(123, &new).is_none());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn network_teardown_counts_toward_release_and_cancel_prevents_reopening() {
        let cancel = CancellationToken::new();
        let start = tokio::time::Instant::now();
        tokio::time::sleep(Duration::from_secs(3)).await;
        wait_for_release(&cancel, start).await.unwrap();
        assert_eq!(start.elapsed(), Duration::from_secs(4));
        let (result, _) = tokio::join!(wait_for_release(&cancel, tokio::time::Instant::now()), async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            cancel.cancel();
        });
        assert_eq!(result.unwrap_err().code, ErrorCode::Canceled);
        assert_eq!(start.elapsed(), Duration::from_secs(5));
        assert!(check_scope("a", "a", &cancel).is_err());
        assert!(check_scope("a", "b", &CancellationToken::new()).is_err());
        assert!(check_host("a", "A").is_ok());
        assert!(check_host("a", "b").is_err() && check_host("", "").is_err());
    }

    #[test]
    fn normal_rendering_or_temporary_recovery_never_requests_a_disconnect() {
        for state in ["checking", "rendering", "refreshing", "resetting", "stalled", ""] {
            let mut session = stalled();
            session.privacy_screen.video_state = Some(state.into());
            session.privacy_screen.no_frames_after_wake = false;
            assert!(WakeRecovery::default().observe(41, &session).is_none());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn transient_launch_errors_are_retried_until_a_frame_is_confirmed() {
        let start = tokio::time::Instant::now();
        let mut attempts = Vec::new();
        retry_launch(&CancellationToken::new(), || {
            attempts.push(start.elapsed().as_secs());
            std::future::ready(match attempts.len() {
                1 => Err(launch_exit(Some(75))),
                2 => Err(launch_exit(Some(76))),
                _ => Ok(()),
            })
        }).await.unwrap();
        assert_eq!(attempts, [0, 4, 12]);
    }

    #[tokio::test(start_paused = true)]
    async fn recovery_stops_on_cancel_or_changed_identity_and_never_loops() {
        let cancel = CancellationToken::new();
        for error in [
            launch_exit(Some(75)), launch_exit(Some(76)), launch_exit(None), launch_exit(Some(0)),
            AppError::new(ErrorCode::PermissionDenied, "identity"),
            AppError::new(ErrorCode::Canceled, "account"),
            AppError::new(ErrorCode::Busy, "previous process"),
        ] {
            let mut attempts = 0;
            let result = retry_launch(&cancel, || {
                attempts += 1;
                std::future::ready(Err(error.clone()))
            }).await;
            assert_eq!(result, Err(error.clone()));
            assert_eq!(attempts, if matches!(error.code, ErrorCode::SunshineUnavailable | ErrorCode::Timeout) { 3 } else { 1 });
        }
        let mut attempts = 0;
        let wait = retry_launch(&cancel, || {
            attempts += 1;
            std::future::ready(Err(launch_exit(Some(75))))
        });
        let (result, _) = tokio::join!(wait, async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            cancel.cancel();
        });
        assert_eq!(result.unwrap_err().code, ErrorCode::Canceled);
        assert_eq!(attempts, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn slow_first_frame_timeout_still_allows_one_fresh_launch() {
        let mut attempts = 0;
        let result = retry_launch(&CancellationToken::new(), || {
            attempts += 1;
            async {
                tokio::time::sleep(Duration::from_secs(50)).await;
                Err(launch_exit(Some(76)))
            }
        }).await;
        assert_eq!(result.unwrap_err().code, ErrorCode::Timeout);
        assert_eq!(attempts, 2);
    }

    fn stalled() -> SessionSnapshot {
        SessionSnapshot {
            stage: "streaming".into(),
            privacy_screen: PrivacyScreenState {
                available: true, virtual_privacy: true, mode: Some("disabled".into()),
                wake_id: 7, no_frames_after_wake: true, video_state: Some("stalled".into()),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn one_attempt_per_confirmed_wake_and_process() {
        let mut recovery = WakeRecovery::default();
        let mut session = stalled();
        assert_eq!(recovery.observe(41, &session), Some(7));
        for _ in 0..50 { assert_eq!(recovery.observe(41, &session), None); }
        session.privacy_screen.wake_id = 8;
        assert_eq!(recovery.observe(41, &session), Some(8));
        assert_eq!(recovery.observe(42, &session), Some(8));
        session.privacy_screen.wake_id = 0;
        assert_eq!(recovery.observe(42, &session), None);
    }

    #[test]
    fn busy_or_protected_streams_never_restart_later_from_a_stale_stall() {
        let blocked: [fn(&mut SessionSnapshot); 9] = [
            |s| s.sharing.open = true,
            |s| s.annotation.toolbar_open = true,
            |s| s.annotation.strokes = 1,
            |s| s.privacy_screen.mode = Some("off".into()),
            |s| s.privacy_screen.mode = Some("wallpaper".into()),
            |s| s.privacy_screen.pending = true,
            |s| s.privacy_screen.physical_pending = true,
            |s| s.privacy_screen.virtual_active = true,
            |s| s.stage = "disconnecting".into(),
        ];
        for block in blocked {
            let mut recovery = WakeRecovery::default();
            let mut session = stalled();
            block(&mut session);
            assert!(check_session(&session, 7, false).is_err());
            assert_eq!(recovery.observe(3, &session), None);
            assert_eq!(recovery.observe(3, &stalled()), None);
        }
    }

    #[test]
    fn changing_host_audio_requires_an_idle_stream_but_no_wake_event() {
        let session = SessionSnapshot::default();
        let mut status = json!({"connected":true,"privacyScreen":session.privacy_screen,
            "sharing":session.sharing,"annotation":session.annotation});
        status["privacyScreen"]["mode"] = json!("disabled");
        assert!(idle_for_restart(&status));
        for (path, value) in [
            ("/sharing/open", json!(true)), ("/annotation/toolbarOpen", json!(true)),
            ("/annotation/strokes", json!(1)), ("/privacyScreen/mode", json!("wallpaper")),
            ("/privacyScreen/mode", json!("off")), ("/privacyScreen/pending", json!(true)),
            ("/privacyScreen/virtualActive", json!(true)), ("/privacyScreen/physicalPending", json!(true)),
        ] {
            let mut busy = status.clone();
            *busy.pointer_mut(path).unwrap() = value;
            assert!(!idle_for_restart(&busy), "{path}");
            *busy.pointer_mut(path).unwrap() = Value::Null;
            assert!(!idle_for_restart(&busy), "{path}");
        }
    }

    #[test]
    fn final_ipc_must_match_the_wake_and_still_need_recovery() {
        let session = stalled();
        let mut status = json!({"connected":true,"privacyScreen":session.privacy_screen,
            "sharing":session.sharing,"annotation":session.annotation});
        assert!(still_safe(&status, 7, true));
        assert!(!still_safe(&status, 6, true));
        assert!(!still_safe(&status, 0, false));
        for path in ["/connected", "/sharing/open", "/annotation/strokes", "/annotation/toolbarOpen",
            "/privacyScreen/virtualActive", "/privacyScreen/physicalPending", "/privacyScreen/pending",
            "/privacyScreen/wakeId", "/privacyScreen/available", "/privacyScreen/virtualPrivacy"] {
            let mut incomplete = status.clone();
            *incomplete.pointer_mut(path).unwrap() = Value::Null;
            assert!(!still_safe(&incomplete, 7, false), "{path}");
        }
        status["privacyScreen"]["noFramesAfterWake"] = json!(false);
        assert!(!still_safe(&status, 7, true));
        assert!(still_safe(&status, 7, false));
        status["sharing"]["open"] = json!(true);
        assert!(!still_safe(&status, 7, false));
        let patch: SessionPatch = serde_json::from_value(json!({"kind":"reconnectVideo","wakeId":7})).unwrap();
        let settings = StreamPreferences::default();
        assert_eq!(settings.patched(&patch).unwrap(), settings);
    }
}
