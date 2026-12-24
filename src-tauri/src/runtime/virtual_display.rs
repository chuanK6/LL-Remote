use super::*;
use crate::annotation::PrivacyDisplayRequest;
use crate::virtual_display::{wait_for_display_capture, PhysicalReturn};

// Fast startup may preserve kernel uptime. The logon task independently
// marks a fresh session with --background. Keep the 25 s preflight bounded.
fn startup_window() -> Duration {
    if std::env::args_os().any(|arg| arg == "--background") {
        return Duration::from_secs(90);
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::GetTickCount64;
        Duration::from_secs(90).saturating_sub(Duration::from_millis(unsafe { GetTickCount64() }))
    }
    #[cfg(not(windows))]
    { Duration::ZERO }
}

// Stop treating an explicit Windows idle blank as a slow boot. Latch this
// decision because activating the virtual screen itself resets display power.
fn startup_protected(starting: bool, asleep: bool, timed_out: impl FnOnce() -> bool) -> bool {
    starting && !(asleep && timed_out())
}

#[derive(Debug, PartialEq)]
enum DisplayAction { Physical, Retry, Wake, Wait, Protected, Virtual }

// A pending Sunshine connection alone must not bypass startup protection.
// A paired client's explicit preflight can use a genuinely empty desktop
// after the wake interval. A failed probe or a sleeping path doesn't qualify.
fn headless_preflight(action: &DisplayAction, preflight: bool, paths: Option<u64>) -> bool {
    *action == DisplayAction::Protected && preflight && paths == Some(0)
}

// A complete probe starts PowerShell, compiles the CCD helper and opens a
// DXGI duplication. Keep the one-second lease loop responsive without doing
// that work every second on a healthy gaming desktop.
#[derive(Default)]
struct ProbeDelay(Option<(tokio::time::Instant, u32)>);

impl ProbeDelay {
    fn due(&self, now: tokio::time::Instant, revision: u32, urgent: bool) -> bool {
        urgent || self.0.is_none_or(|(next, previous)| revision != previous || now >= next)
    }

    fn defer(&mut self, tick: tokio::time::Instant, revision: u32) {
        // Use the scheduled tick. Waiting eight seconds after PowerShell
        // exits would push the next check into the ninth tick or later.
        self.0 = Some((tick + Duration::from_secs(8), revision));
    }
}

fn display_action(
    asleep: bool, available: Option<bool>, since_wake: Option<Duration>, retry_probe: bool, starting: bool,
) -> DisplayAction {
    if starting && (asleep || available == Some(false)) {
        return match since_wake {
            None => DisplayAction::Wake,
            Some(elapsed) if elapsed < Duration::from_secs(8) => DisplayAction::Wait,
            // Finish the bounded preflight without enabling a new adapter.
            // A live stream will be re-evaluated after the boot guard expires.
            Some(_) => DisplayAction::Protected,
        };
    }
    // ES_DISPLAY_REQUIRED changes the Windows power notification even if
    // the monitor never comes back. Keep the original sleep observation.
    if asleep { return DisplayAction::Virtual; }
    match available {
        None if retry_probe => DisplayAction::Retry,
        None | Some(true) => DisplayAction::Physical,
        Some(false) => match since_wake {
            None => DisplayAction::Wake,
            Some(elapsed) if elapsed < Duration::from_secs(3) => DisplayAction::Wait,
            Some(_) => DisplayAction::Virtual,
        },
    }
}

fn check_host_sunshine(external: bool, running: bool, adaptive_capture: bool) -> Result<()> {
    if external {
        return Err(AppError::new(ErrorCode::Busy, "正在复用外部 Sunshine。使用虚拟显示器需关闭“复用已有环境”并重启 LL。"));
    }
    if running && !adaptive_capture {
        return Err(AppError::new(ErrorCode::Busy, "当前 Sunshine 未以虚拟屏采集模式启动。请结束远控，在 LL 中停止 Sunshine 后重新开启接受控制。"));
    }
    Ok(())
}

impl Runtime {
    // All management commands hold administrative_lock, as does acceptance.
    // Opening Sunshine settings first must use the same launch options.
    pub(crate) async fn start_configured_sunshine(&self) -> Result<()> {
        if !self.sunshine.external && !self.sunshine.running().await {
            self.sunshine.set_adaptive_display(self.store()?.preferences.virtual_display);
        }
        self.sunshine.start().await?;
        Ok(())
    }
    async fn require_virtual_display_idle(&self, recovering: bool) -> Result<()> {
        if self.exiting.load(Ordering::SeqCst) || self.gate.available_permits() == 0
            || self.store()?.preferences.accept_control
            || self.nat.cached_account().await.server_running
            || (!recovering && self.direct_acceptance.lock().await.is_some())
            || self.sunshine.running().await
            || self.sunshine.incoming_control().await.count > 0
        {
            return Err(AppError::new(ErrorCode::Busy, "请先断开远控、关闭本机接受控制并停止 Sunshine，再调整虚拟显示器。"));
        }
        self.require_no_role_pause().await
    }
    async fn emit_virtual_display_snapshot(&self) {
        if let Ok(snapshot) = self.snapshot().await {
            let _ = self.app.emit_to("main", "ll:snapshot", snapshot);
        }
    }
    pub async fn restore_retained_display(&self) -> Result<AppSnapshot> {
        let _guard = self.administrative_lock.lock().await;
        self.require_virtual_display_idle(true).await?;
        if self.store()?.preferences.virtual_display {
            return Err(AppError::new(ErrorCode::Busy, "本机已开启虚拟显示器，请使用设置开关关闭。"));
        }
        let result = async {
            let mut display = self.virtual_display.lock().await;
            if display.use_current_desktop(true).await? { return Ok(()); }
            display.restore_retained().await
        }.await;
        if let Err(error) = result {
            self.emit_virtual_display_snapshot().await;
            return Err(error);
        }
        self.snapshot().await
    }
    pub async fn set_virtual_display(&self, options: VirtualDisplayOptions) -> Result<AppSnapshot> {
        options.validate()?;
        let _guard = self.administrative_lock.lock().await;
        if self.exiting.load(Ordering::SeqCst) {
            return Err(AppError::new(ErrorCode::Busy, "程序正在退出。"));
        }
        self.require_no_role_pause().await?;
        if options.enabled && self.sunshine.external {
            return Err(AppError::new(ErrorCode::Busy, "虚拟显示器需要 LL 管理的 Sunshine。请关闭“复用已有环境”并重新启动 LL。"));
        }
        // Toggling a display does not end acceptance or release its firewall
        // rules. A stopped direct host may still need its old cleanup retried.
        let stopped_direct = !options.enabled && !self.sunshine.running().await
            && self.direct_acceptance.lock().await.is_some();
        let result = async {
            let mut display = self.virtual_display.lock().await;
            let current = display.use_current_desktop(true).await?;
            if current {
                self.sunshine.set_stream_output(None)?;
            } else {
                let _ = display.initialize().await;
            }
            let mut installed_now = false;
            if options.enabled {
                if display.has_session_journal() { display.release(false).await?; }
                display.refresh_driver().await?;
                if display.status.compatible_device_count.is_some_and(|n| n > 1)
                    || (display.status.driver_installed && !display.status.driver_managed && !display.status.recovery_pending) {
                    display.require_available()?;
                }
                if !display.status.driver_installed || display.status.recovery_pending {
                    let was_installed = display.status.driver_installed;
                    display.driver_action("install").await?;
                    installed_now = !was_installed;
                }
                display.require_available()?;
                display.configure_auto_mode(&self.sunshine.effective_output(),platform::display_powered()==Some(false)).await?;
                display.refresh_driver().await?;
                display.require_available()?;
            } else if !current {
                display.disable().await?;
            }
            let saved = {
                let mut store = self.store()?;
                let previous = store.preferences.clone();
                store.preferences.virtual_display = options.enabled;
                store.preferences.virtual_display_width = options.width;
                store.preferences.virtual_display_height = options.height;
                store.preferences.virtual_display_refresh_rate = options.refresh_rate;
                let saved = store.save_preferences();
                if saved.is_err() { store.preferences = previous; }
                saved
            };
            if let Err(error) = saved {
                if installed_now {
                    if let Err(cleanup) = display.driver_action("remove").await {
                        return Err(AppError::new(ErrorCode::SystemFailed, format!("{} {}", error.message, cleanup.message)));
                    }
                }
                return Err(error);
            }
            if !options.enabled { display.set_options(&options); }
            display.retry();
            Ok(())
        }.await;
        if let Err(error) = result {
            self.virtual_display.lock().await.note_error(&error);
            self.emit_virtual_display_snapshot().await;
            return Err(error);
        }
        self.sunshine.set_adaptive_display(options.enabled);
        if !options.enabled { self.sunshine.set_stream_output(None)?; }
        if stopped_direct { self.stop_direct_acceptance().await?; }
        self.sync_annotation_host().await;
        self.snapshot().await
    }
    pub(super) async fn prepare_host_virtual_display(&self) -> Result<()> {
        let options = VirtualDisplayOptions::from_preferences(&self.store()?.preferences);
        if !options.enabled { self.sunshine.set_adaptive_display(false); return Ok(()); }
        let external = self.sunshine.external;
        let running = !external && self.sunshine.running().await;
        let adaptive = running && self.sunshine.running_adaptive_capture().await?;
        tracing::info!(external, running, adaptive, "Virtual display Sunshine preparation");
        check_host_sunshine(external, running, adaptive)?;
        let mut display = self.virtual_display.lock().await;
        display.initialize().await?;
        if display.status.active {
            if display.status.error.is_none() && adaptive { return Ok(()); }
            return Err(AppError::new(ErrorCode::Busy, "上次虚拟显示器使用尚未结束，请先关闭虚拟显示器再重新开启。"));
        }
        self.sunshine.set_adaptive_display(true);
        // start() still checks readiness. Preserve the live output on retries.
        if adaptive { return Ok(()); }
        self.sunshine.set_stream_output(None)?;
        display.status.status = "等待连接 · 虚拟屏备用".into();
        Ok(())
    }
    pub(super) async fn restore_host_virtual_display(&self, explicit_restore: bool) -> Result<()> {
        let mut display = self.virtual_display.lock().await;
        if !explicit_restore && !display.needs_physical_return() && !display.status.recovery_pending {
            if !self.sunshine.running().await {
                self.sunshine.set_adaptive_display(false);
                self.sunshine.set_stream_output(None)?;
            }
            return Ok(());
        }
        if self.sunshine.running().await {
            return Err(AppError::new(ErrorCode::Busy, "Sunshine 仍在运行，已保留虚拟屏。请先停止服务再恢复原屏幕。"));
        }
        if !explicit_restore && display.needs_physical_return() {
            // Give the original monitor a chance to wake before this copy of
            // the app (and possibly its entire Data directory) goes away.
            if let Err(error) = display.wake_retained().await {
                tracing::warn!(code = ?error.code, "Virtual display exit return deferred");
            }
        }
        if explicit_restore || display.status.active || display.status.recovery_pending {display.release(explicit_restore).await?;}
        self.sunshine.set_adaptive_display(false);
        self.sunshine.set_stream_output(None)
    }

    async fn change_privacy_display(&self, request: &PrivacyDisplayRequest,
        options: &VirtualDisplayOptions) -> Result<Option<(String, String)>> {
        if !self.privacy_request_current(request).await {
            return Err(AppError::new(ErrorCode::Busy, "本次隐私屏请求已结束。"));
        }
        let mut display = self.virtual_display.lock().await;
        if let Some(wake) = request.after_wake {
            if !self.privacy_request_current(request).await || !display.refresh_returned_output(wake).await? {
                return Err(AppError::new(ErrorCode::Busy, "实体屏采集刷新未确认，已保留当前串流。"));
            }
            return Ok(None);
        }
        if !request.turn_off {
            let restored = if display.needs_physical_return() {
                display.wake_in_stream(&self.sunshine.effective_output(), request.id).await?
            } else {
                platform::request_display_wake();
                let output = self.sunshine.effective_output();
                let _ = display.wake_physical(&output).await;
                display.physical_available(&output, platform::display_powered() == Some(false)).await?
            };
            if !restored {
                return Err(AppError::new(ErrorCode::Busy, "暂未确认实体屏可用，保留当前输出。"));
            }
            self.sunshine.set_stream_output(None)?;
            return Ok(None);
        }
        // A refresh must never start a new privacy session or move a
        // reconnected monitor back to the virtual display.
        let switching = !display.status.active && !request.refresh;
        if switching {
            if !display.has_session_journal() { display.retry(); }
            display.prepare_while(options, false, || self.privacy_request_current(request)).await?;
        }
        let (output, monitor) = display.sole_virtual_output(request.refresh).await?.ok_or_else(||
            AppError::new(ErrorCode::SystemFailed, "未能确认仅 LL 虚拟屏正在输出。"))?;
        platform::request_display_wake();
        if wait_for_display_capture(output.clone(), true).await != Some(true)
            || !self.privacy_request_current(request).await {
            return Err(AppError::new(ErrorCode::SystemFailed, "虚拟屏采集或本次请求尚未确认。"));
        }
        let vendors = display.capture_vendors(&output).await;
        if switching && !vendors.is_some_and(|(from, to)| from == to) {
            // Sunshine's session log is polled once per second. A successful
            // DuplicateOutput alone cannot confirm the new encoder started.
            for _ in 0..6 {
                if self.sunshine.display_encoder_failure().await.is_some() { break; }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
        if !self.privacy_request_current(request).await {
            return Err(AppError::new(ErrorCode::Canceled, "本次隐私屏请求已结束。"));
        }
        let failed = self.sunshine.activate_virtual_output(output.clone(), vendors).await?;
        if failed.is_some() {
            tracing::warn!(?vendors, refresh = request.refresh, "Virtual display encoder incompatible");
            return Err(AppError::new(ErrorCode::StreamFailed, "切屏后显卡与串流编码器不兼容。"));
        }
        Ok(Some((output,monitor)))
    }

    async fn start_virtual_capture(&self, display: &mut crate::virtual_display::VirtualDisplayManager,
        mut output: String) -> Result<()> {
        let mut capture = wait_for_display_capture(output.clone(), false).await;
        if capture == Some(false) {
            tracing::warn!("Virtual display capture unavailable, refreshing verified mode once");
            if let Some((refreshed, _)) = display.sole_virtual_output(true).await? {
                output = refreshed;
                capture = wait_for_display_capture(output.clone(), true).await;
            }
            if capture != Some(true) {
                return Err(AppError::new(ErrorCode::StreamFailed, "虚拟屏暂时无法采集，已保留输出，重新连接时会再次检查。"));
            }
        }
        let vendors = display.capture_vendors(&output).await;
        let (width, height) = (display.status.width, display.status.height);
        let failed = self.sunshine.activate_virtual_output(output, vendors).await?;
        tracing::info!(?capture, width, height, ?failed, "Virtual display activated");
        Ok(())
    }

    pub(super) async fn monitor_host_display(self: Arc<Self>) {
        let _=platform::display_powered();
        let startup_until = tokio::time::Instant::now() + startup_window();
        let mut starting = true;
        let mut next_attach = tokio::time::Instant::now() + Duration::from_secs(6);
        let recovery_until = tokio::time::Instant::now() + Duration::from_secs(90);
        let mut startup_recovery = true;
        let mut manual_virtual = false;
        let mut interval=tokio::time::interval(Duration::from_secs(1));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut wake_at: Option<tokio::time::Instant> = None;
        let mut retried_probe = false;
        let mut previous_preflight = false;
        let mut capture_pending = false;
        let mut last_demand: Option<tokio::time::Instant> = None;
        let mut physical_probe = ProbeDelay::default();
        let mut return_probe = ProbeDelay::default();
        loop {
            let tick = interval.tick().await;
            if self.exiting.load(Ordering::SeqCst){break;}
            let Ok(_guard)=self.administrative_lock.try_lock() else {continue};
            let Ok(preferences)=self.store().map(|store|store.preferences.clone()) else {continue};
            let accepting=preferences.accept_control || self.direct_acceptance.lock().await.is_some();
            let (preflight, privacy_off) = self.display_preflight_state().await;
            let new_request = preflight && !previous_preflight;
            previous_preflight = preflight;
            if !preflight || privacy_off { retried_probe = false; }
            starting &= tokio::time::Instant::now() < startup_until;
            if preferences.virtual_display && accepting && !self.sunshine.external && privacy_off {
                if let Some(request) = self.privacy_display_request().await {
                    capture_pending = false;
                    physical_probe = ProbeDelay::default();
                    return_probe = ProbeDelay::default();
                    wake_at = None;
                    manual_virtual = request.turn_off;
                    let options = VirtualDisplayOptions::from_preferences(&preferences);
                    let result = self.change_privacy_display(&request, &options).await;
                    tracing::info!(turn_off = request.turn_off, refresh = request.refresh, success = result.is_ok(), "Privacy display switch");
                    self.finish_privacy_display(&request, &result).await;
                    self.sync_annotation_host().await;
                    self.emit_virtual_display_snapshot().await;
                    last_demand = Some(tokio::time::Instant::now());
                    continue;
                }
            }
            if !privacy_off {
                let mut display = self.virtual_display.lock().await;
                let now = tokio::time::Instant::now();
                startup_recovery &= now < recovery_until && !display.status.active;
                if startup_recovery && now >= next_attach && display.inventory_pending() {
                    let _ = display.retry_inventory().await;
                    if display.inventory_pending() { next_attach = now + Duration::from_secs(6); }
                }
                let pending = display.needs_physical_return();
                startup_recovery &= pending || display.inventory_pending();
                let managed = preferences.virtual_display && !self.sunshine.external;
                let idle_recovery = startup_recovery && pending && !preflight
                    && !self.sunshine.incoming_display_session().await
                    && (!self.sunshine.external || !self.sunshine.running().await);
                let intent = if pending && (manual_virtual || (idle_recovery && now >= next_attach)) {
                    // The owner disconnected, expired, or used the local release
                    // shortcut. A manual OFF must never outlive that lease.
                    PhysicalReturn::Wake
                } else if managed && pending && (starting || !display.status.active) && now >= next_attach {
                    PhysicalReturn::Reconnect
                } else { PhysicalReturn::Observe };
                if intent != PhysicalReturn::Observe {
                    next_attach = now + Duration::from_secs(if starting || idle_recovery { 6 } else { 30 });
                }
                manual_virtual = false;
                let revision = platform::display_revision();
                let urgent = intent != PhysicalReturn::Observe || preflight;
                if pending && (managed || intent == PhysicalReturn::Wake) && return_probe.due(tick, revision, urgent) {
                    let result = if intent == PhysicalReturn::Wake {
                        display.wake_retained().await
                    } else {
                        display.try_return_to_physical(platform::display_powered() == Some(false), intent).await
                    };
                    match result {
                        Ok(true) => {
                            startup_recovery = false;
                            physical_probe = ProbeDelay::default();
                            return_probe = ProbeDelay::default();
                            wake_at = None;
                            if let Err(error) = self.sunshine.set_stream_output(None) {
                                display.note_error(&error);
                            }
                            drop(display);
                            self.finish_display_preflight().await;
                            self.sync_annotation_host().await;
                            self.emit_virtual_display_snapshot().await;
                            continue;
                        }
                        Ok(false) => return_probe.defer(tick, revision),
                        Err(error) => {
                            return_probe.defer(tick, revision);
                            tracing::debug!(code = ?error.code, "Physical layout restoration remains pending");
                        }
                    }
                }
            }
            if !preferences.virtual_display || !accepting || self.sunshine.external || !self.sunshine.running().await {
                wake_at = None;
                last_demand = None;
                physical_probe = ProbeDelay::default();
                continue;
            }
            if !preflight && !self.sunshine.incoming_display_session().await {
                wake_at = None;
                physical_probe = ProbeDelay::default();
                // A preflight acknowledgement precedes the Sunshine launch.
                // Retain its display through that gap and short reconnects.
                if last_demand.is_some_and(|at| at.elapsed() >= Duration::from_secs(15)) {
                    last_demand = None;
                    let mut display = self.virtual_display.lock().await;
                    if display.status.active {
                        let restored = display.release(false).await
                            .and_then(|_| self.sunshine.set_stream_output(None));
                        if let Err(error) = restored { display.note_error(&error); }
                        drop(display);
                        self.sync_annotation_host().await;
                        self.emit_virtual_display_snapshot().await;
                    }
                }
                continue;
            }
            last_demand = Some(tokio::time::Instant::now());
            if privacy_off {
                wake_at = None;
                self.finish_display_preflight().await;
                continue;
            }
            let mut display=self.virtual_display.lock().await;
            if !display.status.active {
                capture_pending = false;
                // One retry per new authenticated request. prepare_while
                // repeats inventory and ownership checks before any mutation.
                if new_request && display.status.error.is_some() && !display.status.recovery_pending
                    && !display.has_session_journal() && !display.inventory_pending() {
                    display.retry();
                    tracing::info!("Retrying virtual display for a new preflight");
                }
            } else if new_request && capture_pending {
                if let Ok(Some((output, _))) = display.sole_virtual_output(false).await {
                    match self.start_virtual_capture(&mut display, output).await {
                        Ok(()) => { capture_pending = false; display.retry(); }
                        Err(error) => display.note_error(&error),
                    }
                }
            }
            if display.status.active || display.status.error.is_some() {
                wake_at = None;
                drop(display);
                self.finish_display_preflight().await;
                continue;
            }
            let revision = platform::display_revision();
            let asleep = platform::display_powered() == Some(false);
            let waking = wake_at.is_some_and(|at| !starting || at.elapsed() < Duration::from_secs(8));
            if !physical_probe.due(tick, revision, preflight || (asleep && wake_at.is_none()) || waking) {
                continue;
            }
            let output = self.sunshine.effective_output();
            let probe = if asleep && !(preflight && starting && wake_at.is_some()) { None } else {
                display.probe_physical(&output, asleep).await.ok()
            };
            let physical = probe.map(|(available, _)| available);
            let paths = probe.and_then(|(_, count)| count);
            let asleep = asleep || platform::display_powered() == Some(false);
            starting = startup_protected(starting, asleep, platform::display_idle_timeout_reached);
            let action = display_action(asleep, physical, wake_at.map(|at| at.elapsed()), preflight && !retried_probe, starting);
            let only_if_empty = headless_preflight(&action, preflight, paths);
            let action = if only_if_empty { DisplayAction::Virtual } else { action };
            if preflight {
                tracing::info!(asleep, starting, ?physical, ?paths, only_if_empty, ?action, "Virtual display preflight");
            }
            match action {
                DisplayAction::Physical | DisplayAction::Protected => {
                    if physical == Some(true) || action == DisplayAction::Protected { physical_probe.defer(tick, revision); }
                    if action == DisplayAction::Physical { wake_at = None; }
                    retried_probe = false;
                    drop(display);
                    self.finish_display_preflight().await;
                    continue;
                }
                DisplayAction::Retry => { retried_probe = true; continue; }
                DisplayAction::Wait => continue,
                DisplayAction::Wake | DisplayAction::Virtual => {}
            }
            let (preflight, privacy_off) = self.display_preflight_state().await;
            if privacy_off || (!preflight && (only_if_empty || !self.sunshine.incoming_display_session().await)) {
                wake_at = None;
                continue;
            }
            if action == DisplayAction::Wake {
                wake_at = Some(tokio::time::Instant::now());
                platform::request_display_wake();
                if let Err(error) = display.wake_physical(&output).await {
                    tracing::debug!(code = ?error.code, "Could not request DDC/CI display wake");
                }
                continue;
            }
            let options=VirtualDisplayOptions::from_preferences(&preferences);
            return_probe = ProbeDelay::default();
            let switched=match display.prepare_while(&options, only_if_empty, || async {
                let (preflight, protected) = self.display_preflight_state().await;
                !self.exiting.load(Ordering::SeqCst) && !protected
                    && (preflight || (!only_if_empty && self.sunshine.incoming_display_session().await))
            }).await {
                Ok(output) => {
                    // The owned target is now the sole active output. Request
                    // rendering here, after the physical layout was journaled.
                    if asleep { platform::request_display_wake(); }
                    let result = self.start_virtual_capture(&mut display, output).await;
                    capture_pending = result.is_err();
                    result
                }
                Err(error)=>Err(error),
            };
            if let Err(error) = switched {
                if error.code == ErrorCode::Canceled {
                    wake_at = None;
                    continue;
                }
                tracing::warn!(code = ?error.code, "Virtual display preparation failed");
                display.note_error(&error);
            }
            drop(display);
            self.finish_display_preflight().await;
            // Count the launch grace period from the acknowledgement, even
            // when driver startup took most of the preflight window.
            last_demand = Some(tokio::time::Instant::now());
            // The pinned Sunshine capture loop reenumerates when the physical
            // output is removed. No streaming service/network restart is used.
            self.sync_annotation_host().await;
            self.emit_virtual_display_snapshot().await;
            wake_at = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_retry_requires_a_managed_adaptive_capture_launch() {
        assert!(check_host_sunshine(false, false, false).is_ok());
        assert!(check_host_sunshine(false, true, true).is_ok());
        assert!(check_host_sunshine(false, true, false).is_err());
        for running in [false, true] {
            assert!(check_host_sunshine(true, running, true).is_err());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn stable_desktop_skips_redundant_probes_but_not_display_changes_or_preflight() {
        let mut delay = ProbeDelay::default();
        let mut interval = tokio::time::interval(Duration::from_secs(1));
        let mut probes = Vec::new();
        for second in 0..60 {
            let tick = interval.tick().await;
            if delay.due(tick, 3, false) {
                probes.push(second);
                tokio::time::advance(Duration::from_millis(650)).await;
                delay.defer(tick, 3);
            }
        }
        assert_eq!(probes, [0, 8, 16, 24, 32, 40, 48, 56]);
        let now = interval.tick().await;
        assert!(!delay.due(now, 3, false));
        assert!(delay.due(now, 3, true));
        assert!(delay.due(now, 4, false));
        delay.defer(now, 4);
        assert!(!delay.due(interval.tick().await, 4, false));
        // A notification during the probe must survive completion.
        assert!(delay.due(interval.tick().await, 5, false));
    }

    #[test]
    fn sleeping_preflight_never_wakes_or_accepts_a_failed_probe_as_ready() {
        for result in [None, Some(false), Some(true)] {
            assert_eq!(display_action(true, result, None, true, false), DisplayAction::Virtual);
        }
        assert_eq!(display_action(false, None, None, true, false), DisplayAction::Retry);
        assert_eq!(display_action(false, None, None, false, false), DisplayAction::Physical);
    }

    #[test]
    fn awake_monitor_gets_a_wake_attempt_before_fallback() {
        assert_eq!(display_action(false, Some(false), None, true, false), DisplayAction::Wake);
        let early = Some(Duration::from_secs(1));
        assert_eq!(display_action(false, Some(false), early, true, false), DisplayAction::Wait);
        assert_eq!(display_action(false, Some(true), early, true, false), DisplayAction::Physical);
        assert_eq!(display_action(false, Some(false), Some(Duration::from_secs(3)), true, false), DisplayAction::Virtual);
    }
    #[test]
    fn confirmed_idle_blank_ends_startup_even_if_virtual_activation_wakes_windows() {
        assert!(startup_protected(true, false, || panic!("display is on")));
        assert!(startup_protected(true, true, || false));
        let starting = startup_protected(true, true, || true);
        assert!(!starting);
        assert_eq!(display_action(true, None, None, true, starting), DisplayAction::Virtual);
        assert!(!startup_protected(starting, false, || panic!("startup ended")));
        assert!(!startup_protected(starting, true, || panic!("startup ended")));
    }

    #[test]
    fn boot_fallback_requires_a_paired_request_and_no_active_paths_after_wake() {
        for paths in [None, Some(1), Some(2)] {
            assert!(!headless_preflight(&DisplayAction::Protected, true, paths));
        }
        assert!(!headless_preflight(&DisplayAction::Protected, false, Some(0)));
        for action in [DisplayAction::Physical, DisplayAction::Wake, DisplayAction::Wait, DisplayAction::Retry] {
            assert!(!headless_preflight(&action, true, Some(0)));
        }
        assert!(headless_preflight(&DisplayAction::Protected, true, Some(0)));
    }

    #[test]
    fn startup_waits_for_a_slow_monitor_but_bounds_headless_preflight() {
        for asleep in [true, false] {
            assert_eq!(display_action(asleep, Some(false), None, true, true), DisplayAction::Wake);
            assert_eq!(display_action(asleep, Some(false), Some(Duration::from_secs(7)), true, true), DisplayAction::Wait);
            for seconds in [8, 30, 89] {
                let elapsed = Some(Duration::from_secs(seconds));
                assert_eq!(display_action(asleep, Some(false), elapsed, true, true), DisplayAction::Protected);
                assert_eq!(display_action(asleep, Some(false), elapsed, true, false), DisplayAction::Virtual);
            }
        }
        assert_eq!(display_action(false, Some(true), None, true, true), DisplayAction::Physical);
        assert_eq!(display_action(false, None, None, false, true), DisplayAction::Physical);
    }
}
