//! After CCD detaches the virtual path, Sunshine's DXGI and NVENC threads
//! still need to release it. Avoid removing the PnP adapter mid-transition.
//! This is pacing only. The parent still requires the second physical DXGI
//! check and the helper still verifies the topology before disabling anything.
use std::{path::Path, time::Duration};
use tokio::{
    fs::File,
    io::{AsyncReadExt, AsyncSeekExt},
    time::{sleep, timeout, Instant},
};

pub(super) struct Checkpoint {
    file: Option<File>,
    removed: String,
}

pub(super) async fn checkpoint(path: &Path, previous: &str) -> Checkpoint {
    let file = timeout(Duration::from_millis(200), async {
        let mut log = File::open(path).await.ok()?;
        if !log.metadata().await.ok()?.is_file() { return None; }
        log.seek(std::io::SeekFrom::End(0)).await.ok()?;
        Some(log)
    }).await.ok().flatten();
    Checkpoint {
        file,
        removed: format!("Warning: Previous active display [{previous}] is no longer present"),
    }
}

fn restarted(bytes: &[u8], removal: &str) -> Option<bool> {
    let mut retired = false;
    for line in bytes.split_inclusive(|&b| b == b'\n') {
        if !line.ends_with(b"\n") { break; }
        let Some(event) = std::str::from_utf8(line).ok()
            .and_then(|text| text.trim_end().split_once("]: ").map(|(_, event)| event))
        else { continue };
        if event.starts_with("Info: Sunshine version:") || event.starts_with("Info: New streaming session")
            || matches!(event, "Info: CLIENT DISCONNECTED" | "Info: CLIENT CONNECTED" | "Info: Process terminated")
        {
            return Some(false);
        }
        if event.starts_with("Warning: Previous active display [") {
            retired = event.eq_ignore_ascii_case(removal);
        } else if retired && event.starts_with("Info: Minimum FPS target set to ") {
            return Some(true);
        }
    }
    None
}

pub(super) async fn settle(mut checkpoint: Checkpoint) -> bool {
    let start = Instant::now();
    let observed = timeout(Duration::from_secs(2), async {
        let mut bytes = Vec::new();
        loop {
            if let Some(log) = checkpoint.file.as_mut() {
                let remaining = 128 * 1024 - bytes.len();
                if remaining == 0 || log.take(remaining as u64).read_to_end(&mut bytes).await.is_err() {
                    checkpoint.file = None;
                } else if let Some(done) = restarted(&bytes, &checkpoint.removed) {
                    return done;
                }
            }
            // No new log, a custom log location, or a delayed driver. Never
            // hold the topology mutex indefinitely or roll back a usable screen.
            sleep(Duration::from_millis(100)).await;
        }
    }).await.unwrap_or(false);
    tracing::info!(observed, elapsed_ms = start.elapsed().as_millis() as u64,
        "Physical display encoder restart before virtual device disable");
    observed
}

#[cfg(test)]
mod tests {
    use super::*;
    const REMOVED: &str = r"Warning: Previous active display [\\.\DISPLAY15] is no longer present";
    const ENCODE: &str = "Info: Minimum FPS target set to ~30fps (33.3333ms)";

    #[test]
    fn only_the_retiring_output_and_current_session_qualify() {
        let lines = |a: &str, b: &str| format!("[t]: {a}\r\n[t]: {b}\r\n");
        assert_eq!(restarted(lines(REMOVED, ENCODE).as_bytes(), REMOVED), Some(true));
        assert_eq!(restarted(lines(ENCODE, REMOVED).as_bytes(), REMOVED), None);
        assert_eq!(restarted(lines(REMOVED, ENCODE).trim_end().as_bytes(), REMOVED), None);
        assert_eq!(restarted(lines(REMOVED, ENCODE).replace("DISPLAY15", "DISPLAY5").as_bytes(), REMOVED), None);
        let disconnect = lines(REMOVED, "Info: CLIENT DISCONNECTED") + &lines(REMOVED, ENCODE);
        assert_eq!(restarted(disconnect.as_bytes(), REMOVED), Some(false));
    }

    #[tokio::test]
    async fn ignore_old_log_and_accept_new_fragmented_events() {
        use std::io::Write;
        let mut file = tempfile::NamedTempFile::new().unwrap();
        writeln!(file, "[old]: {REMOVED}\n[old]: {ENCODE}").unwrap();
        let checkpoint = checkpoint(file.path(), r"\\.\DISPLAY15").await;
        let wait = settle(checkpoint);
        tokio::pin!(wait);
        write!(file, "[new]: {REMOVED}\n[new]: {ENCODE}").unwrap();
        assert!(timeout(Duration::from_millis(180), &mut wait).await.is_err());
        writeln!(file).unwrap();
        assert!(wait.await);
    }

    #[tokio::test(start_paused = true)]
    async fn missing_log_has_a_bounded_grace_period() {
        let start = Instant::now();
        assert!(!settle(Checkpoint { file: None, removed: REMOVED.into() }).await);
        assert_eq!(start.elapsed(), Duration::from_secs(2));
    }
}
