use crate::{
    error::{AppError, ErrorCode, Result},
    runtime::Runtime,
};
use serde_json::json;
use std::{sync::Arc, time::Duration};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow, WebviewWindowBuilder};

const BALL_DIAMETER: f64 = 28.0;
const ANNOTATION_TOOLBAR_WIDTH: f64 = 620.0;
const ANNOTATION_TOOLBAR_HEIGHT: f64 = 50.0;
const ANNOTATION_WIDTH_PICKER_HEIGHT: f64 = 42.0;
const ANNOTATION_WIDTH_PICKER_REGION_WIDTH: f64 = 188.0;
pub const ANNOTATION_TOOLBAR_LABEL: &str = "session-annotation";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rect {
    left: i32,
    top: i32,
    width: i32,
    height: i32,
}

impl Rect {
    fn bottom(self) -> i32 {
        self.top + self.height
    }

    fn contains(self, (x, y): (i32, i32)) -> bool {
        (self.left..self.left + self.width).contains(&x)
            && (self.top..self.bottom()).contains(&y)
    }
}

#[derive(Clone, Copy)]
struct Area {
    bounds: Rect,
    client: Rect,
    monitor: Rect,
    work_area: Rect,
    window_bottom: i32,
    scale: f64,
}

#[derive(Clone, Copy)]
enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

impl Edge {
    fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Top => "top",
            Self::Bottom => "bottom",
        }
    }

    fn visible_half(self, mut ball: Rect) -> Rect {
        match self {
            Self::Left => ball.width = (ball.width + 1) / 2,
            Self::Right => {
                ball.left += ball.width / 2;
                ball.width = (ball.width + 1) / 2;
            }
            Self::Top => ball.height = (ball.height + 1) / 2,
            Self::Bottom => {
                ball.top += ball.height / 2;
                ball.height = (ball.height + 1) / 2;
            }
        }
        ball
    }
}

#[derive(Clone, Copy)]
struct Anchor {
    edge: Edge,
    offset: f64,
}

impl Anchor {
    fn position(self, bounds: Rect, size: i32) -> (i32, i32) {
        let x = bounds.width - size;
        let y = bounds.height - size;
        let along = |span| (self.offset * f64::from(span)).round() as i32;
        let (left, top) = match self.edge {
            Edge::Left => (0, along(y)),
            Edge::Right => (x, along(y)),
            Edge::Top => (along(x), 0),
            Edge::Bottom => (along(x), y),
        };
        (bounds.left + left, bounds.top + top)
    }

    fn nearest(bounds: Rect, ball: Rect) -> Self {
        let x = (ball.left - bounds.left).clamp(0, bounds.width - ball.width);
        let y = (ball.top - bounds.top).clamp(0, bounds.height - ball.height);
        let room_x = bounds.width - ball.width;
        let room_y = bounds.height - ball.height;
        let (edge, _) = [
            (Edge::Left, x),
            (Edge::Right, room_x - x),
            (Edge::Top, y),
            (Edge::Bottom, room_y - y),
        ]
        .into_iter()
        .min_by_key(|&(_, distance)| distance)
        .expect("four edges");
        let offset = match edge {
            Edge::Left | Edge::Right => f64::from(y) / f64::from(room_y.max(1)),
            Edge::Top | Edge::Bottom => f64::from(x) / f64::from(room_x.max(1)),
        };
        Self { edge, offset }
    }
}

pub struct Overlay {
    anchor: Anchor,
    expanded: bool,
    drag_position: Option<(i32, i32)>,
    rect: Option<Rect>,
    visible: bool,
    pointer_down: bool,
}

impl Default for Overlay {
    fn default() -> Self {
        Self {
            anchor: Anchor {
                edge: Edge::Right,
                offset: 0.25,
            },
            expanded: false,
            drag_position: None,
            rect: None,
            visible: false,
            pointer_down: false,
        }
    }
}

#[cfg(windows)]
fn stream_window(pid: u32) -> Option<windows_sys::Win32::Foundation::HWND> {
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM},
        UI::WindowsAndMessaging::{
            EnumWindows, GetClassNameW, GetWindowThreadProcessId, IsWindowVisible,
        },
    };
    struct Search {
        pid: u32,
        window: HWND,
    }
    unsafe extern "system" fn enumerate(window: HWND, data: LPARAM) -> i32 {
        let search = &mut *(data as *mut Search);
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        if pid != search.pid || IsWindowVisible(window) == 0 {
            return 1;
        }
        let mut class = [0; 32];
        let length = GetClassNameW(window, class.as_mut_ptr(), class.len() as i32);
        if length > 0
            && class[..length as usize]
                .iter()
                .copied()
                .eq("SDL_app".encode_utf16())
        {
            search.window = window;
            return 0;
        }
        1
    }
    unsafe {
        let mut search = Search {
            pid,
            window: std::ptr::null_mut(),
        };
        EnumWindows(Some(enumerate), &mut search as *mut _ as isize);
        (!search.window.is_null()).then_some(search.window)
    }
}

#[cfg(windows)]
fn stream_area(pid: u32, foreground_owner: Option<&AppHandle>) -> Option<Area> {
    use windows_sys::Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::Gdi::{
            ClientToScreen, GetMonitorInfoW, MonitorFromWindow, MONITORINFO,
            MONITOR_DEFAULTTONEAREST,
        },
        UI::{
            HiDpi::GetDpiForWindow,
            WindowsAndMessaging::{
                GetClientRect, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId,
                IsIconic,
            },
        },
    };
    let window = stream_window(pid)?;
    unsafe {
        if IsIconic(window) != 0 {
            return None;
        }
        if let Some(app) = foreground_owner {
            let foreground = GetForegroundWindow();
            let mut foreground_pid = 0;
            GetWindowThreadProcessId(foreground, &mut foreground_pid);
            if foreground_pid != pid
                && !(foreground_pid == std::process::id()
                    && ["session-controls", ANNOTATION_TOOLBAR_LABEL]
                        .iter()
                        .filter_map(|label| app.get_webview_window(label))
                        .any(|overlay| overlay.hwnd().is_ok_and(|hwnd| hwnd.0 as HWND == foreground)))
            {
                return None;
            }
        }
        let mut client: RECT = std::mem::zeroed();
        let mut origin = POINT { x: 0, y: 0 };
        if GetClientRect(window, &mut client) == 0 || ClientToScreen(window, &mut origin) == 0
        {
            return None;
        }
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        let mut frame: RECT = std::mem::zeroed();
        let window_bottom = if GetWindowRect(window, &mut frame) != 0 {
            frame.bottom
        } else {
            origin.y + client.bottom
        };
        let to_rect = |rect: RECT| Rect {
            left: rect.left,
            top: rect.top,
            width: rect.right - rect.left,
            height: rect.bottom - rect.top,
        };
        let left = origin.x.max(info.rcMonitor.left);
        let top = origin.y.max(info.rcMonitor.top);
        let width = (origin.x + client.right).min(info.rcMonitor.right) - left;
        let height = (origin.y + client.bottom).min(info.rcMonitor.bottom) - top;
        (width > 0 && height > 0).then_some(Area {
            client: Rect {
                left: origin.x,
                top: origin.y,
                width: client.right - client.left,
                height: client.bottom - client.top,
            },
            bounds: Rect {
                left,
                top,
                width,
                height,
            },
            monitor: to_rect(info.rcMonitor),
            work_area: to_rect(info.rcWork),
            window_bottom,
            scale: f64::from(GetDpiForWindow(window).max(96)) / 96.0,
        })
    }
}

#[cfg(not(windows))]
fn stream_area(_: u32, _: Option<&AppHandle>) -> Option<Area> {
    None
}

pub async fn show_remote_window(runtime: &Runtime, owner: &WebviewWindow) -> Result<()> {
    let pid = {
        let session = runtime.session.lock().await;
        if session.snapshot.stage != "streaming" {
            return Err(AppError::new(
                ErrorCode::SessionEnded,
                "当前没有活动的远控会话。",
            ));
        }
        session.child.as_ref().and_then(tokio::process::Child::id)
    };
    let (send, receive) = tokio::sync::oneshot::channel();
    owner
        .run_on_main_thread(move || {
            #[cfg(windows)]
            let focused = pid
                .and_then(stream_window)
                .is_some_and(crate::platform::bring_window_forward);
            #[cfg(not(windows))]
            let focused = { let _ = pid; false };
            let _ = send.send(focused);
        })
        .map_err(window_error)?;
    if receive.await == Ok(true) {
        Ok(())
    } else {
        Err(AppError::new(
            ErrorCode::SystemFailed,
            "Windows 未能恢复远控窗口。",
        ))
    }
}

#[cfg(windows)]
fn cursor_position() -> Option<(i32, i32)> {
    use windows_sys::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};
    let mut point = POINT { x: 0, y: 0 };
    (unsafe { GetCursorPos(&mut point) } != 0).then_some((point.x, point.y))
}

#[cfg(not(windows))]
fn cursor_position() -> Option<(i32, i32)> {
    None
}

#[cfg(windows)]
fn mouse_button_down() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON, VK_XBUTTON1, VK_XBUTTON2,
    };
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
        .into_iter()
        .any(|key| unsafe { GetAsyncKeyState(i32::from(key)) < 0 })
}

#[cfg(not(windows))]
fn mouse_button_down() -> bool {
    false
}

fn window_error(error: tauri::Error) -> AppError {
    tracing::warn!(%error, "Session window operation failed");
    AppError::new(ErrorCode::SystemFailed, "无法调整会话悬浮窗口。")
}

fn session_window_config(
    runtime: &Runtime,
    label: &str,
) -> Result<tauri::utils::config::WindowConfig> {
    let mut config = runtime
        .app
        .config()
        .app
        .windows
        .iter()
        .find(|config| config.label == "main")
        .cloned()
        .ok_or_else(|| AppError::new(ErrorCode::SystemFailed, "主窗口配置不可用。"))?;
    // Keep browser options consistent with the main window.
    config.label = label.into();
    Ok(config)
}

fn session_window_builder<'a>(
    app: &'a AppHandle,
    config: &tauri::utils::config::WindowConfig,
) -> Result<WebviewWindowBuilder<'a, tauri::Wry, AppHandle>> {
    let (title, width, height) = match config.label.as_str() {
        "session-performance" => ("LL远程 · 性能监测", 192.0, 145.0),
        ANNOTATION_TOOLBAR_LABEL => ("LL远程 · 画笔工具", ANNOTATION_TOOLBAR_WIDTH, ANNOTATION_TOOLBAR_HEIGHT),
        _ => ("LL远程 · 本次连接", BALL_DIAMETER, BALL_DIAMETER),
    };
    let builder = WebviewWindowBuilder::from_config(app, config)
        .map_err(window_error)?
        .title(title)
        .decorations(false)
        .transparent(true)
        .always_on_top(config.label != "session-performance")
        .skip_taskbar(true)
        .resizable(false)
        .shadow(false)
        .focused(false)
        .visible(false)
        .min_inner_size(1.0, 1.0)
        .inner_size(width, height);
    Ok(match config.label.as_str() {
        "session-performance" => builder.focusable(false),
        ANNOTATION_TOOLBAR_LABEL => builder.closable(false),
        _ => builder,
    })
}

async fn create_session_window(
    runtime: &Runtime,
    label: &str,
) -> Result<WebviewWindow> {
    let config = session_window_config(runtime, label)?;
    #[cfg(windows)]
    {
        let app = runtime.app.clone();
        let main = app
            .get_webview_window("main")
            .ok_or_else(|| AppError::new(ErrorCode::SystemFailed, "主窗口不可用。"))?;
        let (send, receive) = tokio::sync::oneshot::channel();
        // Reuse the live WebView2 environment, not just its config. Create the
        // controller on the UI thread so all webviews share the same apartment
        // and portable data directory without starting another environment.
        main.with_webview(move |webview| {
            let result = session_window_builder(&app, &config).and_then(|builder| {
                builder
                    .with_environment(webview.environment())
                    .build()
                    .map_err(window_error)
            });
            let _ = send.send(result);
        })
        .map_err(window_error)?;
        receive.await.map_err(|_| {
            AppError::new(ErrorCode::SystemFailed, "会话悬浮窗口创建未完成。")
        })?
    }
    #[cfg(not(windows))]
    session_window_builder(&runtime.app, &config)?
        .build()
        .map_err(window_error)
}

fn overlay_window(runtime: &Runtime) -> Result<WebviewWindow> {
    runtime
        .app
        .get_webview_window("session-controls")
        .ok_or_else(|| AppError::new(ErrorCode::SessionEnded, "悬浮窗口已关闭。"))
}

fn ball_size(area: Area) -> i32 {
    ((BALL_DIAMETER * area.scale).round() as i32)
        .min(area.bounds.width)
        .min(area.bounds.height)
}

fn ball_rect(overlay: &Overlay, area: Area) -> Rect {
    let size = ball_size(area);
    let bounds = area.bounds;
    let (left, top) = match overlay.drag_position {
        Some((x, y)) => (
            (x - size / 2).clamp(bounds.left, bounds.left + bounds.width - size),
            (y - size / 2).clamp(bounds.top, bounds.top + bounds.height - size),
        ),
        None => overlay.anchor.position(bounds, size),
    };
    Rect {
        left,
        top,
        width: size,
        height: size,
    }
}

fn position(window: &WebviewWindow, overlay: &mut Overlay, area: Option<Area>) -> Result<()> {
    let Some(area) = area else {
        if overlay.visible {
            window.hide().map_err(window_error)?;
            overlay.visible = false;
        }
        return Ok(());
    };
    let ball = ball_rect(overlay, area);
    let bounds = area.bounds;
    let rect = if overlay.expanded {
        let width = ((316.0 * area.scale).round() as i32).min(bounds.width);
        let height = ((466.0 * area.scale).round() as i32).min(bounds.height);
        Rect {
            left: (ball.left + ball.width / 2 - width / 2)
                .clamp(bounds.left, bounds.left + bounds.width - width),
            top: (ball.top + ball.height / 2 - height / 2)
                .clamp(bounds.top, bounds.top + bounds.height - height),
            width,
            height,
        }
    } else if overlay.drag_position.is_some() {
        ball
    } else {
        overlay.anchor.edge.visible_half(ball)
    };
    if !overlay.visible {
        window.show().map_err(window_error)?;
    }
    if !overlay.visible || overlay.rect != Some(rect) {
        set_bounds(window, rect, None)?;
        overlay.rect = Some(rect);
    }
    overlay.visible = true;
    Ok(())
}

#[cfg(windows)]
fn set_bounds(window: &WebviewWindow, rect: Rect, picker: Option<Rect>) -> Result<()> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, SetWindowLongW, SetWindowPos, GWL_STYLE, HWND_TOPMOST, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOSENDCHANGING, WS_CAPTION, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
    };
    let owner = window.clone();
    window
        .run_on_main_thread(move || {
            let Ok(hwnd) = owner.hwnd() else { return };
            unsafe {
                let hwnd = hwnd.0 as _;
                let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
                let popup = (style & !(WS_CAPTION | WS_THICKFRAME | WS_SYSMENU)) | WS_POPUP;
                let frame = if style != popup {
                    SetWindowLongW(hwnd, GWL_STYLE, popup as i32);
                    SWP_FRAMECHANGED
                } else {
                    0
                };
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    rect.left,
                    rect.top,
                    rect.width,
                    rect.height,
                    frame | SWP_NOACTIVATE | SWP_NOSENDCHANGING,
                );
                if owner.label() == ANNOTATION_TOOLBAR_LABEL {
                    set_annotation_window_region(hwnd, rect, picker);
                }
            }
        })
        .map_err(window_error)
}

#[cfg(windows)]
unsafe fn set_annotation_window_region(
    hwnd: windows_sys::Win32::Foundation::HWND,
    window: Rect,
    picker: Option<Rect>,
) {
    use windows_sys::Win32::Graphics::Gdi::{CombineRgn, CreateRectRgn, DeleteObject, SetWindowRgn, RGN_OR};
    let Some(picker) = picker else {
        SetWindowRgn(hwnd, std::ptr::null_mut(), 1);
        return;
    };
    // The empty space at either side of the slider remains clickable in the stream.
    let bar_region = CreateRectRgn(0, picker.bottom(), window.width, window.height);
    let picker_region = CreateRectRgn(picker.left, picker.top, picker.left + picker.width, picker.bottom());
    if !bar_region.is_null()
        && (picker_region.is_null()
            || CombineRgn(bar_region, bar_region, picker_region, RGN_OR) == 0
            || SetWindowRgn(hwnd, bar_region, 1) == 0)
    {
        DeleteObject(bar_region);
    }
    if !picker_region.is_null() {
        DeleteObject(picker_region);
    }
}

#[cfg(not(windows))]
fn set_bounds(window: &WebviewWindow, rect: Rect, _picker: Option<Rect>) -> Result<()> {
    window
        .set_position(tauri::PhysicalPosition::new(rect.left, rect.top))
        .map_err(window_error)?;
    window
        .set_size(tauri::PhysicalSize::new(
            rect.width as u32,
            rect.height as u32,
        ))
        .map_err(window_error)
}

pub async fn show(runtime: &Arc<Runtime>) -> Result<()> {
    let mut overlay = runtime.overlay.lock().await;
    if runtime.app.get_webview_window("session-controls").is_some() {
        return Ok(());
    }
    let (id, cancel) = {
        let session = runtime.session.lock().await;
        (session.snapshot.id.clone(), session.cancel.clone())
    };
    if cancel.is_cancelled() {
        return Err(AppError::new(ErrorCode::SessionEnded, "此会话已经结束。"));
    }
    let window = create_session_window(runtime, "session-controls").await?;
    *overlay = Overlay::default();
    let pid = runtime
        .session
        .lock()
        .await
        .child
        .as_ref()
        .and_then(tokio::process::Child::id);
    // Show the ball immediately for the connected stream; the tracking loop
    // subsequently applies normal visibility/focus checks.
    if let Err(error) = position(
        &window,
        &mut overlay,
        pid.and_then(|pid| stream_area(pid, None)),
    ) {
        let _ = window.destroy();
        return Err(error);
    }
    let runtime = runtime.clone();
    tokio::spawn(async move {
        let mut delay = Duration::ZERO;
        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = tokio::time::sleep(delay) => {}
            }
            let mut overlay = runtime.overlay.lock().await;
            let pid = {
                let session = runtime.session.lock().await;
                if session.snapshot.id != id
                    || !["streaming", "reconnecting"].contains(&session.snapshot.stage.as_str())
                {
                    break;
                }
                session.child.as_ref().and_then(tokio::process::Child::id)
            };
            let area = pid.and_then(|pid| stream_area(pid, Some(&runtime.app)));
            delay = Duration::from_millis(if overlay.expanded { 16 } else { 80 });
            if overlay.expanded && overlay.visible {
                let pressed = mouse_button_down();
                let outside_click = pressed
                    && !overlay.pointer_down
                    && overlay.rect.zip(cursor_position()).is_some_and(|(rect, point)| !rect.contains(point));
                overlay.pointer_down = pressed;
                if outside_click || area.is_none() {
                    let _ = runtime.app.emit_to("session-controls", "ll:session-controls-dismiss", ());
                }
            }
            if position(&window, &mut overlay, area).is_err() {
                break;
            }
        }
    });
    Ok(())
}

pub async fn activate(runtime: &Runtime) -> Result<()> {
    let mut overlay = runtime.overlay.lock().await;
    let window = overlay_window(runtime)?;
    let pid = runtime
        .session
        .lock()
        .await
        .child
        .as_ref()
        .and_then(tokio::process::Child::id);
    let area = pid
        .and_then(|pid| stream_area(pid, None))
        .ok_or_else(|| AppError::new(ErrorCode::SessionEnded, "请先恢复远控窗口。"))?;
    position(&window, &mut overlay, Some(area))?;
    window.set_focus().map_err(window_error)
}

pub fn close(app: &AppHandle) {
    for label in ["session-controls", ANNOTATION_TOOLBAR_LABEL, "session-performance"] {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.destroy();
        }
    }
}

fn annotation_toolbar_rect(area: Area) -> Rect {
    let scaled = |size: f64| (size * area.scale).round() as i32;
    let height = scaled(ANNOTATION_TOOLBAR_HEIGHT).min(area.work_area.height);
    let below = area.window_bottom >= area.work_area.top
        && area.window_bottom + height <= area.work_area.bottom();
    let screen = if below { area.work_area } else { area.monitor };
    let width = area
        .bounds
        .width
        .clamp(scaled(440.0), scaled(ANNOTATION_TOOLBAR_WIDTH))
        .min(screen.width);
    let left = (area.bounds.left + (area.bounds.width - width) / 2)
        .clamp(screen.left, screen.left + screen.width - width);
    let top = if below {
        area.window_bottom
    } else {
        (area.bounds.bottom() - height).max(screen.top)
    };
    Rect { left, top, width, height }
}

fn annotation_window_layout(area: Area, show_picker: bool) -> (Rect, Option<Rect>) {
    let mut window = annotation_toolbar_rect(area);
    if !show_picker {
        return (window, None);
    }
    let scaled = |size: f64| (size * area.scale).round() as i32;
    let extra = scaled(ANNOTATION_WIDTH_PICKER_HEIGHT).min(area.monitor.height - window.height);
    if extra <= 0 {
        return (window, None);
    }
    window.height += extra;
    window.top = (window.top - extra).clamp(area.monitor.top, area.monitor.bottom() - window.height);
    let width = scaled(ANNOTATION_WIDTH_PICKER_REGION_WIDTH).min(window.width);
    let picker = Rect { left: (window.width - width) / 2, top: 0, width, height: extra };
    (window, Some(picker))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn annotation_toolbar_centers_below_window_on_a_high_dpi_monitor() {
        let monitor = Rect { left: -2560, top: -120, width: 2560, height: 1440 };
        let client = Rect { left: -2130, top: 80, width: 1200, height: 900 };
        let area = Area {
            bounds: client,
            client,
            monitor,
            work_area: Rect { height: 1380, ..monitor },
            window_bottom: 987,
            scale: 1.5,
        };
        assert_eq!(
            annotation_toolbar_rect(area),
            Rect { left: -1995, top: 987, width: 930, height: 75 }
        );
    }

    #[test]
    fn annotation_toolbar_stays_at_the_bottom_when_the_window_fills_the_screen() {
        let monitor = Rect { left: 0, top: 0, width: 1920, height: 1080 };
        let area = Area {
            bounds: monitor,
            client: monitor,
            monitor,
            work_area: Rect { height: 1040, ..monitor },
            window_bottom: 1080,
            scale: 1.0,
        };
        assert_eq!(
            annotation_toolbar_rect(area),
            Rect { left: 650, top: 1030, width: 620, height: 50 }
        );
    }
}

pub async fn prepare_annotation_toolbar(runtime: &Arc<Runtime>, id: &str) -> Result<()> {
    let cancel = {
        let session = runtime.session.lock().await;
        if session.snapshot.id.as_deref() != Some(id)
            || session.snapshot.stage != "streaming"
            || !session.snapshot.viewing
            || session.cancel.is_cancelled()
        {
            return Err(AppError::new(ErrorCode::SessionEnded, "请在活动的观看会话中打开画笔工具。"));
        }
        session.cancel.clone()
    };
    if runtime.app.get_webview_window(ANNOTATION_TOOLBAR_LABEL).is_some() {
        return Ok(());
    }
    let window = create_session_window(runtime, ANNOTATION_TOOLBAR_LABEL).await?;
    let runtime = runtime.clone();
    let id = id.to_owned();
    tokio::spawn(async move {
        let mut current = None;
        let mut tick = tokio::time::interval(Duration::from_millis(80));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = tick.tick() => {}
            }
            let (pid, show_picker) = {
                let mut session = runtime.session.lock().await;
                if session.snapshot.id.as_deref() != Some(id.as_str())
                    || !matches!(session.snapshot.stage.as_str(), "streaming" | "reconnecting")
                {
                    break;
                }
                let open = session.snapshot.stage == "streaming"
                    && session.snapshot.viewing
                    && session.snapshot.annotation.toolbar_open;
                if !open || !session.snapshot.annotation.available {
                    session.annotation_width_picker = false;
                }
                let pid = session.child.as_ref().filter(|_| open).and_then(tokio::process::Child::id);
                (pid, session.annotation_width_picker)
            };
            let rect = pid
                .and_then(|pid| stream_area(pid, Some(&runtime.app)))
                .map(|area| annotation_window_layout(area, show_picker));
            if rect == current {
                continue;
            }
            let result = if let Some((rect, picker)) = rect {
                set_bounds(&window, rect, picker).and_then(|_| {
                    if current.is_none() {
                        window.show().map_err(window_error)?;
                    }
                    Ok(())
                })
            } else {
                window.hide().map_err(window_error)
            };
            if result.is_err() {
                break;
            }
            current = rect;
        }
        let _ = window.destroy();
    });
    Ok(())
}

#[cfg(windows)]
unsafe fn position_owned_performance(
    window: windows_sys::Win32::Foundation::HWND,
    owner: windows_sys::Win32::Foundation::HWND,
    rect: Rect,
) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindow, SetWindowLongPtrW, SetWindowPos, GWLP_HWNDPARENT, GW_OWNER, SWP_NOACTIVATE,
        HWND_TOP, SWP_NOOWNERZORDER, SWP_SHOWWINDOW,
    };
    if GetWindow(window, GW_OWNER) != owner {
        SetWindowLongPtrW(window, GWLP_HWNDPARENT, owner as isize);
    }
    GetWindow(window, GW_OWNER) == owner
        && SetWindowPos(window, HWND_TOP, rect.left, rect.top, rect.width, rect.height,
            SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW) != 0
}

#[cfg(windows)]
fn place_performance(window: &WebviewWindow, pid: u32, rect: Rect) -> Result<()> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
    let overlay = window.clone();
    window.run_on_main_thread(move || {
        let Ok(hwnd) = overlay.hwnd() else { return };
        let hwnd = hwnd.0 as _;
        unsafe {
            if !stream_window(pid).is_some_and(|owner| position_owned_performance(hwnd, owner, rect)) {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
    }).map_err(window_error)
}

#[cfg(not(windows))]
fn place_performance(window: &WebviewWindow, _: u32, rect: Rect) -> Result<()> {
    set_bounds(window, rect, None)?;
    window.show().map_err(window_error)
}

pub async fn detach_performance(app: &AppHandle) -> Result<()> {
    #[cfg(windows)]
    if let Some(window) = app.get_webview_window("session-performance") {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindow, SetWindowLongPtrW, ShowWindow, GWLP_HWNDPARENT, GW_OWNER, SW_HIDE,
        };
        let (done, completed) = tokio::sync::oneshot::channel();
        let overlay = window.clone();
        window.run_on_main_thread(move || {
            let detached = match overlay.hwnd() {
                Ok(hwnd) => unsafe {
                    let hwnd = hwnd.0 as _;
                    ShowWindow(hwnd, SW_HIDE);
                    SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, 0);
                    GetWindow(hwnd, GW_OWNER).is_null()
                },
                Err(_) => true,
            };
            let _ = done.send(detached);
        }).map_err(window_error)?;
        if !matches!(tokio::time::timeout(Duration::from_secs(1), completed).await, Ok(Ok(true))) {
            return Err(AppError::new(ErrorCode::SystemFailed, "无法分离性能监测窗口。"));
        }
    }
    #[cfg(not(windows))]
    let _ = app;
    Ok(())
}

pub async fn show_performance(runtime: &Arc<Runtime>) -> Result<()> {
    if !runtime.store()?.preferences.show_performance_monitor {
        return Ok(());
    }
    if runtime
        .app
        .get_webview_window("session-performance")
        .is_some()
    {
        return Ok(());
    }
    let (id, cancel) = {
        let session = runtime.session.lock().await;
        (session.snapshot.id.clone(), session.cancel.clone())
    };
    if cancel.is_cancelled() {
        return Ok(());
    }
    let window = create_session_window(runtime, "session-performance").await?;
    if !runtime.store()?.preferences.show_performance_monitor {
        let _ = window.destroy();
        return Ok(());
    }
    if let Err(error) = window.set_ignore_cursor_events(true) {
        let _ = window.destroy();
        return Err(window_error(error));
    }
    let runtime = runtime.clone();
    tokio::spawn(async move {
        let mut current = None;
        let mut tick = tokio::time::interval(Duration::from_millis(250));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = tick.tick() => {}
            }
            let pid = {
                let session = runtime.session.lock().await;
                if session.snapshot.id != id
                    || !["streaming", "reconnecting"].contains(&session.snapshot.stage.as_str())
                {
                    break;
                }
                (session.snapshot.stage == "streaming").then(|| {
                    session.child.as_ref().and_then(tokio::process::Child::id)
                }).flatten()
            };
            let enabled = runtime
                .store()
                .is_ok_and(|store| store.preferences.show_performance_monitor);
            if !enabled {
                let _ = window.hide();
                let _ = window.destroy();
                break;
            }
            let Some((pid, area)) = pid.and_then(|pid| stream_area(pid, Some(&runtime.app)).map(|area| (pid, area))) else {
                if current.is_some() && window.hide().is_ok() {
                    current = None;
                }
                continue;
            };
            let margin = (16.0 * area.scale).round() as i32;
            let width = ((192.0 * area.scale).round() as i32).min(area.client.width);
            let height = ((145.0 * area.scale).round() as i32).min(area.client.height);
            let rect = Rect {
                left: area.client.left + (area.client.width - width - margin).max(0),
                top: area.client.top + (area.client.height - height - margin).max(0),
                width,
                height,
            };
            if current != Some((pid, rect)) {
                if place_performance(&window, pid, rect).is_err() {
                    let _ = window.destroy();
                    break;
                }
                current = Some((pid, rect));
            }
        }
    });
    Ok(())
}

pub async fn layout(runtime: &Runtime, expanded: bool) -> Result<()> {
    let mut overlay = runtime.overlay.lock().await;
    let window = overlay_window(runtime)?;
    let stream = {
        let session = runtime.session.lock().await;
        session
            .child
            .as_ref()
            .and_then(tokio::process::Child::id)
            .map(|pid| (session.pipe_name.clone(), session.token.clone(), pid))
    };
    let area = stream
        .as_ref()
        .and_then(|(_, _, pid)| stream_area(*pid, Some(&runtime.app)));
    if expanded {
        let (pipe, token, pid) =
            stream.ok_or_else(|| AppError::new(ErrorCode::SessionEnded, "Moonlight 已退出。"))?;
        if area.is_none() {
            return Err(AppError::new(
                ErrorCode::SessionEnded,
                "远控窗口当前不可用。",
            ));
        }
        runtime
            .moonlight
            .ipc(&pipe, &token, "input", json!({ "suspended": true }), pid)
            .await?;
        window.set_focus().map_err(window_error)?;
    }
    overlay.expanded = expanded;
    overlay.pointer_down = expanded && mouse_button_down();
    overlay.drag_position = None;
    position(&window, &mut overlay, area)
}

#[cfg(all(test, windows))]
#[test]
fn performance_overlay_stays_above_its_owner_and_below_another_app() {
    use windows_sys::{core::w, Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GetWindow, GetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE,
        GW_HWNDNEXT, GW_OWNER, HWND_TOP, SWP_NOACTIVATE, SWP_SHOWWINDOW, WS_EX_TOOLWINDOW,
        WS_EX_TOPMOST, WS_POPUP,
    }};
    unsafe {
        let make_window = || CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), w!("LL native window fixture"),
            WS_POPUP, -10000, -10000, 40, 40, std::ptr::null_mut(), std::ptr::null_mut(),
            std::ptr::null_mut(), std::ptr::null());
        let owner = make_window();
        let overlay = make_window();
        let cover = make_window();
        assert!(!owner.is_null() && !overlay.is_null() && !cover.is_null());
        let show = |window| SetWindowPos(window, HWND_TOP, -10000, -10000, 40, 40, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        assert_ne!(show(owner), 0);
        assert!(position_owned_performance(overlay, owner, Rect { left: -10000, top: -10000, width: 40, height: 40 }));
        assert_ne!(show(cover), 0);
        let above = |upper, lower| {
            let mut candidate = GetWindow(upper, GW_HWNDNEXT);
            while !candidate.is_null() {
                if candidate == lower { return true; }
                candidate = GetWindow(candidate, GW_HWNDNEXT);
            }
            false
        };
        let owned = GetWindow(overlay, GW_OWNER) == owner;
        let topmost = GetWindowLongPtrW(overlay, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
        let above_owner = above(overlay, owner);
        let below_cover = above(cover, overlay);
        DestroyWindow(cover);
        DestroyWindow(overlay);
        DestroyWindow(owner);
        assert!(owned && !topmost && above_owner && below_cover,
            "owned={owned}, topmost={topmost}, above_owner={above_owner}, below_cover={below_cover}");
    }
}

pub async fn drag(runtime: &Runtime, finished: bool) -> Result<&'static str> {
    let mut overlay = runtime.overlay.lock().await;
    if overlay.expanded {
        return Ok(overlay.anchor.edge.name());
    }
    let window = overlay_window(runtime)?;
    let pid = runtime
        .session
        .lock()
        .await
        .child
        .as_ref()
        .and_then(tokio::process::Child::id);
    let area = pid.and_then(|pid| stream_area(pid, Some(&runtime.app)));
    overlay.drag_position = cursor_position();
    if finished {
        if let Some(area) = area {
            overlay.anchor = Anchor::nearest(area.bounds, ball_rect(&overlay, area));
        }
        overlay.drag_position = None;
    }
    position(&window, &mut overlay, area)?;
    Ok(overlay.anchor.edge.name())
}
