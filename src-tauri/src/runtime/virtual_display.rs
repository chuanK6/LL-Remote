use super::*;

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
        let mut wake_at = None;
        let mut last_demand: Option<tokio::time::Instant> = None;
        let mut next_return_check = tokio::time::Instant::now();
        loop {
            interval.tick().await;
            if self.exiting.load(Ordering::SeqCst){break;}
            let Ok(_guard)=self.administrative_lock.try_lock() else {continue};
            let Ok(preferences)=self.store().map(|store|store.preferences.clone()) else {continue};
            let accepting=preferences.accept_control || self.direct_acceptance.lock().await.is_some();
            let (preflight, privacy_off) = self.display_preflight_state().await;
            if preferences.virtual_display && !self.sunshine.external && !privacy_off
                && tokio::time::Instant::now() >= next_return_check {
                next_return_check = tokio::time::Instant::now() + Duration::from_secs(2);
                let mut display = self.virtual_display.lock().await;
                match display.try_return_to_physical().await {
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
            let physical = display.physical_available(&output, platform::display_powered() == Some(false)).await;
            if !matches!(physical, Ok(false)) && platform::display_powered() != Some(false) {
                wake_at = None;
                drop(display);
                self.finish_display_preflight().await;
                continue;
            }
            let (preflight, privacy_off) = self.display_preflight_state().await;
            if privacy_off || (!preflight && !self.sunshine.incoming_display_session().await) {
                wake_at = None;
                continue;
            }
            let Some(at): Option<tokio::time::Instant> = wake_at else {
                platform::request_display_wake();
                if let Err(error) = display.wake_physical(&output).await {
                    tracing::debug!(code = ?error.code, "Could not request DDC/CI display wake");
                }
                wake_at = Some(tokio::time::Instant::now());
                continue;
            };
            if at.elapsed() < Duration::from_secs(3) { continue; }
            let options=VirtualDisplayOptions::from_preferences(&preferences);
            let switched=match display.prepare(&options).await {
                Ok(output)=>self.sunshine.set_stream_output(Some(output)),
                Err(error)=>Err(error),
            };
            if let Err(error)=switched {display.note_error(&error);}
            drop(display);
            self.finish_display_preflight().await;
            // The pinned Sunshine capture loop reenumerates when the physical
            // output is removed. No streaming service/network restart is used.
            self.sync_annotation_host().await;
            self.emit_virtual_display_snapshot().await;
            wake_at = None;
        }
    }
}
