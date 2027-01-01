use super::*;
use crate::shortcuts::{ShortcutAction, ShortcutEffect, Shortcuts};

impl Runtime {
    pub(super) fn watch_stream_shortcuts(
        &self,
        session: &SessionData,
        child: &Child,
        mut events: tokio::sync::mpsc::Receiver<ShortcutAction>,
    ) {
        let (Some(session_id), Some(pid)) = (session.snapshot.id.clone(), child.id()) else {
            return;
        };
        let runtime = self.app.state::<Arc<Runtime>>().inner().clone();
        tauri::async_runtime::spawn(async move {
            while let Some(action) = events.recv().await {
                let is_current = {
                    let session = runtime.session.lock().await;
                    session.snapshot.id.as_deref() == Some(&session_id)
                        && session.child.as_ref().and_then(Child::id) == Some(pid)
                        && !session.cancel.is_cancelled()
                };
                if !is_current {
                    break;
                }
                let result = runtime.trigger_shortcut(action, Some(&session_id), Some(pid)).await;
                if let Err(error) = result {
                    let _ = runtime.app.emit_to("main", "ll:operation-error", error);
                }
            }
        });
    }

    pub async fn trigger_shortcut(
        self: &Arc<Self>, action: ShortcutAction, session_id: Option<&str>, source_pid: Option<u32>,
    ) -> Result<()> {
        if self.exiting.load(Ordering::SeqCst) || !self.store()?.preferences.shortcuts.contains(action) {
            return Ok(());
        }
        // Disconnect must be able to cancel a pending update. Never hold the
        // update lock while waiting for the streaming worker to exit.
        match action {
            ShortcutAction::Display => return self.toggle_display_awake().await,
            ShortcutAction::Disconnect => return match session_id {
                Some(id) => self.disconnect(id).await.map(|_| ()),
                None => self.disconnect_from_tray().await,
            },
            _ => {}
        }
        let _update = self.session_update.lock().await;
        let (id, effect) = {
            let session = self.session.lock().await;
            let Some(id) = session.snapshot.id.as_deref() else { return Ok(()) };
            if session.snapshot.stage != "streaming" || session.cancel.is_cancelled()
                || session_id.is_some_and(|expected| expected != id)
                || source_pid.is_some_and(|pid| session.child.as_ref().and_then(Child::id) != Some(pid))
                || !self.store()?.preferences.shortcuts.contains(action)
            {
                return Ok(());
            }
            (id.to_owned(), action.session_effect(&session.snapshot)?)
        };
        match effect {
            ShortcutEffect::Panel => controls::request_shortcut_panel(self, &id, action).await,
            ShortcutEffect::Performance => self.set_performance(&id, None).await,
            ShortcutEffect::Capture => {
                let session = self.session.lock().await;
                if session.snapshot.id.as_deref() == Some(&id) && !session.cancel.is_cancelled() {
                    if let Some(pid) = session.child.as_ref().and_then(Child::id) {
                        self.moonlight.ipc(&session.pipe_name, &session.token, "input",
                            json!({"toggle": true}), pid).await?;
                    }
                }
                Ok(())
            }
            ShortcutEffect::Patch(patch) => {
                if matches!(patch, SessionPatch::AnnotationToolbar { open: true }) {
                    controls::prepare_annotation_toolbar(self, &id).await?;
                }
                let focus_stream = matches!(patch, SessionPatch::AnnotationToolbar { .. });
                self.apply_session_patch(&id, patch, None).await?;
                if focus_stream {
                    if let Some(window) = self.app.get_webview_window("main") {
                        let _ = controls::show_remote_window(self, &window).await;
                    }
                }
                Ok(())
            }
        }
    }

    pub async fn set_performance(&self, id: &str, enabled: Option<bool>) -> Result<()> {
        {
            let session = self.session.lock().await;
            if session.snapshot.id.as_deref() != Some(id)
                || !matches!(session.snapshot.stage.as_str(), "streaming" | "reconnecting")
                || session.cancel.is_cancelled()
            {
                return Err(AppError::new(ErrorCode::SessionEnded, "当前没有活动的远控会话。"));
            }
            let mut store = self.store()?;
            let previous = store.preferences.show_performance_monitor;
            let enabled = enabled.unwrap_or(!previous);
            if enabled == previous { return Ok(()); }
            store.preferences.show_performance_monitor = enabled;
            if let Err(error) = store.save_preferences() {
                store.preferences.show_performance_monitor = previous;
                return Err(error);
            }
        }
        let _ = self.app.emit_to("session-controls", "ll:session-controls-changed", ());
        Ok(())
    }

    async fn toggle_display_awake(&self) -> Result<()> {
        let _guard = self.administrative_lock.lock().await;
        if self.exiting.load(Ordering::SeqCst) {
            return Ok(());
        }
        {
            let mut store = self.store()?;
            let mut power = self
                .power
                .lock()
                .map_err(|_| AppError::new(ErrorCode::SystemFailed, "电源管理不可用。"))?;
            let previous = store.preferences.keep_display_awake;
            let prevent_sleep = store.preferences.prevent_sleep;
            power.apply(prevent_sleep, !previous)?;
            store.preferences.keep_display_awake = !previous;
            if let Err(error) = store.save_preferences() {
                store.preferences.keep_display_awake = previous;
                let _ = power.apply(prevent_sleep, previous);
                return Err(error);
            }
        }
        let snapshot = self.snapshot().await?;
        let _ = self.app.emit_to("main", "ll:snapshot", snapshot);
        Ok(())
    }

    pub async fn save_shortcuts(&self, shortcuts: Shortcuts) -> Result<AppSnapshot> {
        shortcuts.validate()?;
        let _update = self.session_update.lock().await;
        let _admin = self.administrative_lock.lock().await;
        let session = self.session.lock().await;
        let previous = self.store()?.preferences.shortcuts.clone();
        if shortcuts != previous {
            if session.snapshot.stage == "startingStream" && session.child.is_some() {
                return Err(AppError::new(
                    ErrorCode::Busy,
                    "远控正在启动，请稍候再保存快捷键。",
                ));
            }
            let pid = session.child.as_ref().and_then(Child::id).filter(|_| {
                session.snapshot.stage == "streaming" && !session.cancel.is_cancelled()
            });
            if let Some(pid) = pid {
                self.apply_stream_shortcuts(&session, pid, &shortcuts)
                    .await?;
            }
            let saved = (|| {
                let mut store = self.store()?;
                store.preferences.shortcuts = shortcuts;
                if let Err(error) = store.save_preferences() {
                    store.preferences.shortcuts = previous.clone();
                    return Err(error);
                }
                Ok(())
            })();
            if let Err(error) = saved {
                if let Some(pid) = pid {
                    let _ = self.apply_stream_shortcuts(&session, pid, &previous).await;
                }
                return Err(error);
            }
        }
        drop(session);
        let _ = self.app.emit_to("session-controls", "ll:session-controls-changed", ());
        self.snapshot().await
    }

    async fn apply_stream_shortcuts(
        &self,
        session: &SessionData,
        pid: u32,
        shortcuts: &Shortcuts,
    ) -> Result<()> {
        self.moonlight
            .ipc(
                &session.pipe_name,
                &session.token,
                "apply",
                json!({"patch":{"kind":"shortcuts"},"shortcuts":shortcuts}),
                pid,
            )
            .await?;
        Ok(())
    }
}
