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
    pub(super) async fn prepare_host_virtual_display(&self) -> Result<bool> {
        let options = VirtualDisplayOptions::from_preferences(&self.store()?.preferences);
        if !options.enabled { self.sunshine.set_adaptive_display(false); return Ok(false); }
        let mut display = self.virtual_display.lock().await;
        display.initialize().await?;
        if display.status.active {
            if display.status.error.is_none() && self.sunshine.running().await { return Ok(false); }
            return Err(AppError::new(ErrorCode::Busy, "上次虚拟显示器使用尚未结束，请先关闭虚拟显示器再重新开启。"));
        }
        if self.sunshine.external || self.sunshine.running().await {
            return Err(AppError::new(ErrorCode::Busy, "请先停止 Sunshine；虚拟显示器仅由 LL 启动的 Sunshine 使用。"));
        }
        self.sunshine.set_adaptive_display(true);
        let display_off=platform::display_powered()==Some(false);
        let physical=display.physical_available(&self.sunshine.effective_output(),display_off).await;
        if physical.unwrap_or(true) && !display_off && platform::display_powered()!=Some(false) {
            self.sunshine.set_stream_output(None)?;
            display.status.status="使用实体屏 · 虚拟屏备用".into();
            return Ok(false);
        }
        let output = match display.prepare(&options).await {
            Ok(output) => output,
            Err(error) => { display.note_error(&error); return Err(error); }
        };
        if let Err(error) = self.sunshine.set_stream_output(Some(output)) {
            display.release(true).await?;
            return Err(error);
        }
        Ok(true)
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
        let mut interval=tokio::time::interval(Duration::from_secs(2));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut unavailable=0u8;
        loop {
            interval.tick().await;
            if self.exiting.load(Ordering::SeqCst){break;}
            let Ok(_guard)=self.administrative_lock.try_lock() else {continue};
            let Ok(preferences)=self.store().map(|store|store.preferences.clone()) else {continue};
            let accepting=preferences.accept_control || self.direct_acceptance.lock().await.is_some();
            if !preferences.virtual_display || !accepting || self.sunshine.external || !self.sunshine.running().await {unavailable=0;continue;}
            let mut display=self.virtual_display.lock().await;
            if display.status.active || display.status.error.is_some(){unavailable=0;continue;}
            let physical=display.physical_available(&self.sunshine.effective_output(),platform::display_powered()==Some(false)).await;
            match physical {
                Ok(true) if platform::display_powered()!=Some(false)=>{unavailable=0;continue;},
                Err(error) if platform::display_powered()!=Some(false)=>{unavailable=0;tracing::debug!(code=?error.code,"Physical display probe failed; preserving current capture");continue;},
                _=>{unavailable=unavailable.saturating_add(1);}
            }
            if unavailable<2 {continue;}
            let options=VirtualDisplayOptions::from_preferences(&preferences);
            let switched=match display.prepare(&options).await {
                Ok(output)=>self.sunshine.set_stream_output(Some(output)),
                Err(error)=>Err(error),
            };
            if let Err(error)=switched {display.note_error(&error);}
            drop(display);
            // The pinned Sunshine capture loop reenumerates when the physical
            // output is removed. No streaming service/network restart is used.
            self.sync_annotation_host().await;
            self.emit_virtual_display_snapshot().await;
            unavailable=0;
        }
    }
}
