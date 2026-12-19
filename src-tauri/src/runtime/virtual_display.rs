use super::*;

#[derive(Debug, PartialEq)]
enum DisplayAction { Physical, Retry, Wake, Wait, Virtual }

fn display_action(
    asleep: bool, available: Option<bool>, since_wake: Option<Duration>, retry_probe: bool,
) -> DisplayAction {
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

impl Runtime {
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
    pub async fn set_virtual_display(&self, options: VirtualDisplayOptions) -> Result<AppSnapshot> {
        options.validate()?;
        let _guard = self.administrative_lock.lock().await;
        self.require_virtual_display_idle(!options.enabled).await?;
        if options.enabled && self.sunshine.external {
            return Err(AppError::new(ErrorCode::Busy, "虚拟显示器需要 LL 管理的 Sunshine。请关闭“复用已有环境”并重新启动 LL。"));
        }
        if options.enabled && !self.store()?.preferences.prevent_sleep {
            return Err(AppError::new(ErrorCode::InvalidInput, "请先开启“防止电脑自动休眠”，让虚拟显示器在实体屏熄屏后继续工作。"));
        }
        if !options.enabled {
            self.stop_annotation_host().await?;
            self.sunshine.restore_direct_firewall().await?;
        }
        let result = async {
            let mut display = self.virtual_display.lock().await;
            let _ = display.initialize().await;
            let mut installed_now = false;
            if options.enabled {
                if display.has_session_journal() { display.release(false).await?; }
                display.refresh_driver().await?;
                if !display.status.driver_installed || display.status.recovery_pending {
                    let was_installed = display.status.driver_installed;
                    display.driver_action("install").await?;
                    installed_now = !was_installed;
                }
                display.require_available()?;
                display.configure_auto_mode(&self.sunshine.effective_output(),platform::display_powered()==Some(false)).await?;
            } else {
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
        if !options.enabled {
            self.sunshine.set_adaptive_display(false);
            self.sunshine.set_stream_output(None)?;
            *self.direct_acceptance.lock().await = None;
        }
        self.snapshot().await
    }
    pub(super) async fn prepare_host_virtual_display(&self) -> Result<()> {
        let options = VirtualDisplayOptions::from_preferences(&self.store()?.preferences);
        if !options.enabled { self.sunshine.set_adaptive_display(false); return Ok(()); }
        let mut display = self.virtual_display.lock().await;
        display.initialize().await?;
        if display.status.active {
            if display.status.error.is_none() && self.sunshine.running().await { return Ok(()); }
            return Err(AppError::new(ErrorCode::Busy, "上次虚拟显示器使用尚未结束，请先关闭虚拟显示器再重新开启。"));
        }
        if self.sunshine.external || self.sunshine.running().await {
            return Err(AppError::new(ErrorCode::Busy, "请先停止 Sunshine；虚拟显示器仅由 LL 启动的 Sunshine 使用。"));
        }
        self.sunshine.set_adaptive_display(true);
        self.sunshine.set_stream_output(None)?;
        display.status.status = "等待连接 · 虚拟屏备用".into();
        Ok(())
    }
    pub(super) async fn restore_host_virtual_display(&self, explicit_restore: bool) -> Result<()> {
        let mut display = self.virtual_display.lock().await;
        if !explicit_restore && !display.status.active && !display.status.recovery_pending {
            if !self.sunshine.running().await {
                self.sunshine.set_adaptive_display(false);
                self.sunshine.set_stream_output(None)?;
            }
            return Ok(());
        }
        if self.sunshine.running().await {
            return Err(AppError::new(ErrorCode::Busy, "Sunshine 仍在运行，已保留虚拟屏。请先停止服务再恢复原屏幕。"));
        }
        if explicit_restore || display.status.active || display.status.recovery_pending {display.release(explicit_restore).await?;}
        self.sunshine.set_adaptive_display(false);
        self.sunshine.set_stream_output(None)
    }
    pub(super) async fn monitor_host_display(self: Arc<Self>) {
        let _=platform::display_powered();
        let mut interval=tokio::time::interval(Duration::from_secs(1));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut wake_at: Option<tokio::time::Instant> = None;
        let mut retried_probe = false;
        let mut last_demand: Option<tokio::time::Instant> = None;
        let mut next_return_check = tokio::time::Instant::now();
        loop {
            interval.tick().await;
            if self.exiting.load(Ordering::SeqCst){break;}
            let Ok(_guard)=self.administrative_lock.try_lock() else {continue};
            let Ok(preferences)=self.store().map(|store|store.preferences.clone()) else {continue};
            let accepting=preferences.accept_control || self.direct_acceptance.lock().await.is_some();
            let (preflight, privacy_off) = self.display_preflight_state().await;
            if !preflight || privacy_off { retried_probe = false; }
            if preferences.virtual_display && !self.sunshine.external && !privacy_off
                && tokio::time::Instant::now() >= next_return_check {
                next_return_check = tokio::time::Instant::now() + Duration::from_secs(2);
                let mut display = self.virtual_display.lock().await;
                match display.try_return_to_physical(platform::display_powered() == Some(false)).await {
                    Ok(true) => {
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
                    Ok(false) => {}
                    Err(error) => tracing::debug!(code = ?error.code, "Physical layout restoration remains pending"),
                }
            }
            if !preferences.virtual_display || !accepting || self.sunshine.external || !self.sunshine.running().await {
                wake_at = None;
                last_demand = None;
                continue;
            }
            if !preflight && !self.sunshine.incoming_display_session().await {
                wake_at = None;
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
            if display.status.active || display.status.error.is_some() {
                wake_at = None;
                drop(display);
                self.finish_display_preflight().await;
                continue;
            }
            let output = self.sunshine.effective_output();
            let asleep = platform::display_powered() == Some(false);
            let physical = if asleep { None } else {
                display.physical_available(&output, false).await.ok()
            };
            let asleep = asleep || platform::display_powered() == Some(false);
            let action = display_action(asleep, physical, wake_at.map(|at| at.elapsed()), preflight && !retried_probe);
            if preflight {
                tracing::info!(asleep, ?physical, ?action, "Virtual display preflight");
            }
            match action {
                DisplayAction::Physical => {
                    wake_at = None;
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
            if privacy_off || (!preflight && !self.sunshine.incoming_display_session().await) {
                wake_at = None;
                continue;
            }
            if action == DisplayAction::Wake {
                platform::request_display_wake();
                if let Err(error) = display.wake_physical(&output).await {
                    tracing::debug!(code = ?error.code, "Could not request DDC/CI display wake");
                }
                wake_at = Some(tokio::time::Instant::now());
                continue;
            }
            let options=VirtualDisplayOptions::from_preferences(&preferences);
            let switched=match display.prepare(&options).await {
                Ok(output) => {
                    // The owned target is now the sole active output. Request
                    // rendering here, after the physical layout was journaled.
                    if asleep { platform::request_display_wake(); }
                    let capture = wait_for_virtual_capture(output.clone()).await;
                    let (width, height) = (display.status.width, display.status.height);
                    tracing::info!(?capture, width, height, "Virtual display activated");
                    self.sunshine.set_stream_output(Some(output))
                }
                Err(error)=>Err(error),
            };
            if let Err(error)=switched {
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

async fn wait_for_virtual_capture(output: String) -> Option<bool> {
    // A validated CCD layout may precede the matching DXGI output. Keep
    // the usable layout even if only SYSTEM can capture the secure desktop.
    tokio::task::spawn_blocking(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            let available = platform::display_capture_available(&output);
            if available != Some(false) || std::time::Instant::now() >= deadline {
                return available;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }).await.unwrap_or(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleeping_preflight_never_wakes_or_accepts_a_failed_probe_as_ready() {
        for result in [None, Some(false), Some(true)] {
            assert_eq!(display_action(true, result, None, true), DisplayAction::Virtual);
        }
        assert_eq!(display_action(false, None, None, true), DisplayAction::Retry);
        assert_eq!(display_action(false, None, None, false), DisplayAction::Physical);
    }

    #[test]
    fn awake_monitor_gets_a_wake_attempt_before_fallback() {
        assert_eq!(display_action(false, Some(false), None, true), DisplayAction::Wake);
        let early = Some(Duration::from_secs(1));
        assert_eq!(display_action(false, Some(false), early, true), DisplayAction::Wait);
        assert_eq!(display_action(false, Some(true), early, true), DisplayAction::Physical);
        assert_eq!(display_action(false, Some(false), Some(Duration::from_secs(3)), true), DisplayAction::Virtual);
    }
}
