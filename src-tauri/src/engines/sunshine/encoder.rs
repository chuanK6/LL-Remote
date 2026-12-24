//! The pinned Sunshine re-enumerates displays during a stream, but keeps the
//! original encoder. Only a failed switch between GPU vendors justifies a
//! temporary software override. Encoder probes during startup routinely fail.
use super::config_value;
use crate::storage::atomic_write;
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

const FAILURE_LIMIT: u8 = 8;
const RETRY_FILE: &str = "virtual-display-encoder.json";

#[derive(Default)]
pub(super) struct DisplaySwitchLog {
    connected: bool,
    source: Option<u32>,
    current: Option<u32>,
    switching: bool,
    failures: u8,
}

fn unsupported_vendor(event: &str) -> Option<u32> {
    let (backend, mode) = event
        .strip_suffix(" mode not supported")?
        .split_once(": ")?;
    let (codec, suffix) = mode.split_once('_')?;
    if !matches!(codec, "h264" | "hevc" | "av1") {
        return None;
    }
    match (backend, suffix) {
        ("quicksync", "qsv") => Some(0x8086),
        ("nvenc", "nvenc") => Some(0x10de),
        ("amdvce", "amf") => Some(0x1002),
        _ => None,
    }
}

impl DisplaySwitchLog {
    pub(super) fn failed_vendors(&self) -> Option<(u32, u32)> {
        if !self.connected || self.failures < FAILURE_LIMIT {
            return None;
        }
        Some((self.source?, self.current?))
    }

    pub(super) fn observe(&mut self, line: &str) {
        if let Some(value) = line.strip_prefix("Device Vendor ID   : 0x") {
            let vendor = u32::from_str_radix(value.trim(), 16).ok();
            if self.current != vendor {
                self.failures = 0;
            }
            self.current = vendor;
            return;
        }
        let Some((_, event)) = line.split_once("]: ") else {
            return;
        };
        match event {
            "Info: CLIENT CONNECTED" | "Info: CLIENT DISCONNECTED" | "Info: Process terminated" => {
                self.connected = event == "Info: CLIENT CONNECTED";
                self.current = None;
                self.source = None;
                self.switching = false;
                self.failures = 0;
            }
            _ if event.starts_with("Info: Sunshine version:")
                || event.ends_with(": Ping Timeout") =>
            {
                *self = Self::default()
            }
            _ if !self.connected => {}
            _ if event.starts_with("Warning: Previous active display [")
                && event.ends_with("] is no longer present") =>
            {
                self.switching = true;
                self.current = None;
                self.failures = 0;
            }
            _ if event.starts_with("Info: Minimum FPS target set to ") => {
                self.source = self.current;
                self.switching = false;
                self.failures = 0;
            }
            _ if self.switching => {
                let Some(expected) = event.strip_prefix("Error: ").and_then(unsupported_vendor)
                else {
                    return;
                };
                if self.current.is_some_and(|actual| actual != expected)
                    && self.source == Some(expected)
                {
                    self.failures = self.failures.saturating_add(1);
                }
            }
            _ => {}
        }
    }
}

// One managed acceptance at a time. Reading historical Sunshine logs at
// startup would penalize a newly corrected GPU binding for old failures.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct EncoderRetry {
    schema: u8,
    physical: u32,
    virtual_gpu: u32,
}

fn automatic(config: &Path) -> bool {
    config_value(config, "encoder").is_none_or(|value| value.is_empty() || value == "auto")
}

fn pending(root: &Path) -> Option<EncoderRetry> {
    let path = root.join(RETRY_FILE);
    let metadata = fs::symlink_metadata(&path).ok()?;
    if !metadata.is_file() || metadata.len() > 256 {
        return None;
    }
    let retry: EncoderRetry = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    (retry.schema == 1 && retry.physical != retry.virtual_gpu).then_some(retry)
}

pub(super) fn prefer_software(
    config: &Path,
    root: &Path,
    vendors: impl FnOnce() -> Vec<u32>,
) -> bool {
    let Some(retry) = pending(root) else {
        return false;
    };
    if !automatic(config) {
        return false;
    }
    let adapters = vendors();
    adapters.contains(&retry.physical) && adapters.contains(&retry.virtual_gpu)
}

pub(super) fn clear_retry(root: &Path) {
    if pending(root).is_some() && fs::remove_file(root.join(RETRY_FILE)).is_err() {
        tracing::warn!("Could not clear virtual display encoder retry");
    }
}

pub(super) fn record_switch(
    config: &Path,
    root: &Path,
    observed: Option<(u32, u32)>,
    failed: Option<(u32, u32)>,
    compatibility: bool,
) {
    // A successful physical return is not a successful virtual switch. Only
    // call this for an owned virtual target in a live, authenticated session.
    if failed.is_none() && observed.is_some_and(|(from, to)| from == to) {
        clear_retry(root);
        return;
    }
    let Some((physical, virtual_gpu)) = failed.or(observed.filter(|_| compatibility)) else {
        return;
    };
    if physical == virtual_gpu || !automatic(config) {
        return;
    }
    let retry = EncoderRetry {
        schema: 1,
        physical,
        virtual_gpu,
    };
    let path = root.join(RETRY_FILE);
    if path.exists() {
        let Some(previous) = pending(root) else {
            return;
        };
        if previous == retry {
            return;
        }
    }
    if atomic_write(
        &path,
        &serde_json::to_vec(&retry).expect("numeric encoder retry"),
    )
    .is_err()
    {
        tracing::warn!("Could not persist virtual display encoder retry");
    } else {
        tracing::info!(
            physical,
            virtual_gpu,
            "Virtual display software encoding requested for next acceptance"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;

    const INTEL: u32 = 0x8086;
    const NVIDIA: u32 = 0x10de;
    const SWITCH: &str =
        "[12:35:25]: Warning: Previous active display [DISPLAY1] is no longer present\n";
    const STARTED: &str = "[12:35:26]: Info: Minimum FPS target set to ~30fps (33.3333ms)\n";
    const QSV: &str = "[12:34:48]: Info: Found H.264 encoder: h264_qsv [quicksync]\n";

    fn session(encoder: &str, from: u32, to: u32) -> String {
        format!("{encoder}[12:34:49]: Info: CLIENT CONNECTED\nDevice Vendor ID   : 0x{from:08X}\n{STARTED}{SWITCH}Device Vendor ID   : 0x{to:08X}\n")
    }

    fn feed(log: &mut DisplaySwitchLog, input: &str) {
        for line in input.lines() {
            log.observe(line);
        }
    }

    fn failures(codec: &str, n: usize) -> String {
        format!("[12:35:26]: Info: Creating encoder [{codec}_qsv]\n[12:35:26]: Error: quicksync: {codec}_qsv mode not supported\n").repeat(n)
    }

    #[test]
    fn intel_stream_switches_to_nvidia_then_recovers_on_original_output() {
        for codec in ["h264", "hevc"] {
            let mut log = DisplaySwitchLog::default();
            feed(&mut log, &session(QSV, INTEL, NVIDIA));
            feed(&mut log, &failures(codec, 7));
            assert_eq!(log.failed_vendors(), None);
            feed(&mut log, &failures(codec, 5500));
            assert_eq!(log.failed_vendors(), Some((INTEL, NVIDIA)));
            feed(
                &mut log,
                &format!("{SWITCH}Device Vendor ID   : 0x00008086\n{STARTED}"),
            );
            assert_eq!(log.failed_vendors(), None);
            feed(&mut log, "[12:36:25]: Info: CLIENT DISCONNECTED\n");
            feed(&mut log, &failures(codec, 15));
            assert_eq!(log.failed_vendors(), None);
        }
    }

    #[test]
    fn probes_missing_evidence_and_same_vendor_failures_do_not_switch_encoders() {
        for head in [
            String::new(),
            session(QSV, INTEL, INTEL),
            session(QSV, NVIDIA, INTEL),
            session(QSV, INTEL, NVIDIA).replace(SWITCH, ""),
            session(QSV, INTEL, NVIDIA) + STARTED,
            session(QSV, INTEL, NVIDIA) + "[12:36:25]: Info: CLIENT DISCONNECTED\n",
        ] {
            let mut log = DisplaySwitchLog::default();
            feed(&mut log, &head);
            feed(&mut log, &failures("h264", 16));
            assert_eq!(log.failed_vendors(), None);
        }
        for malformed in [
            "other: h264_qsv mode not supported",
            "quicksync: h264_nvenc mode not supported",
            "quicksync: invalid_qsv mode not supported",
            "quicksync: h264_qsv mode not supported extra",
        ] {
            assert_eq!(unsupported_vendor(malformed), None);
        }
    }

    #[tokio::test]
    async fn only_a_live_owned_output_records_early_and_late_encoder_failures() {
        use super::super::{EnginePaths, SunshineAdapter};
        use std::sync::atomic::Ordering;
        let dir = tempfile::tempdir().unwrap();
        let paths = EnginePaths::open(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .into(),
        )
        .unwrap();
        let adapter = SunshineAdapter::new(paths, dir.path().into(), false).unwrap();
        adapter.ensure_managed_config().unwrap();
        let pair = Some((INTEL, NVIDIA));
        let wants_software =
            || prefer_software(&adapter.config_path, dir.path(), || vec![INTEL, NVIDIA]);
        let output = r"\\.\DISPLAY21";
        adapter.set_adaptive_display(true);
        adapter.compatibility_encoder.store(true, Ordering::SeqCst);
        adapter
            .activate_virtual_output(output.into(), pair)
            .await
            .unwrap();
        assert!(!wants_software(), "preflight alone cannot extend a retry");
        adapter.compatibility_encoder.store(false, Ordering::SeqCst);
        adapter.set_stream_output(None).unwrap();
        let head = session(QSV, INTEL, NVIDIA);
        let burst = failures("hevc", 8);
        {
            let mut log = adapter.incoming_log.lock().await;
            adapter.read_stream_events(&mut log, head.as_bytes());
            adapter.read_stream_events(&mut log, burst.as_bytes());
            assert!(!wants_software(), "no virtual target yet");
        }
        assert_eq!(
            adapter
                .activate_virtual_output(output.into(), pair)
                .await
                .unwrap(),
            pair
        );
        assert!(wants_software());
        clear_retry(dir.path());
        let mut log = adapter.incoming_log.lock().await;
        adapter.read_stream_events(&mut log, burst.as_bytes());
        assert!(!wants_software(), "one record per failure interval");
        let reconnect = format!("[12:35:27]: Info: CLIENT DISCONNECTED\n{head}");
        adapter.read_stream_events(&mut log, reconnect.as_bytes());
        adapter.read_stream_events(&mut log, failures("hevc", 7).as_bytes());
        assert!(!wants_software());
        adapter.read_stream_events(&mut log, failures("hevc", 1).as_bytes());
        assert!(
            wants_software(),
            "eighth failure arrived after the acknowledgement"
        );
        clear_retry(dir.path());
        adapter.read_stream_events(&mut log, head.as_bytes());
        adapter.read_stream_events(&mut log, burst.as_bytes());
        assert_eq!(log.control.count, 2);
        assert!(!wants_software(), "ambiguous sessions");
        adapter.set_adaptive_display(false);
        adapter.read_stream_events(&mut log, b"[12:35:28]: Info: Process terminated\n");
        adapter.read_stream_events(&mut log, head.as_bytes());
        adapter.read_stream_events(&mut log, burst.as_bytes());
        assert!(!wants_software(), "adaptive display disabled");
    }

    #[test]
    fn failure_enables_one_managed_start_and_same_gpu_switch_restores_hardware_preference() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let config = root.join("sunshine.conf");
        let both = || vec![INTEL, NVIDIA];
        let pair = Some((INTEL, NVIDIA));
        let want_software = || prefer_software(&config, root, both);
        fs::write(&config, "locale = zh\n").unwrap();
        // V3 evidence cannot override a new attempt with an explicit VDD binding.
        fs::write(
            root.join("sunshine.log"),
            session(QSV, INTEL, NVIDIA) + &failures("h264", 50),
        )
        .unwrap();
        assert!(!prefer_software(&config, root, || panic!(
            "no need to enumerate GPUs"
        )));
        record_switch(&config, root, pair, None, false);
        assert!(!want_software());
        record_switch(&config, root, pair, pair, false);
        assert!(want_software());
        assert!(!prefer_software(&config, root, || vec![INTEL]));
        assert!(!prefer_software(&config, root, || vec![INTEL, 0x1002]));
        fs::write(&config, "encoder = quicksync\n").unwrap();
        assert!(!want_software());
        fs::write(&config, "# encoder = nvenc\n").unwrap();
        clear_retry(root);
        assert!(!want_software());
        // Only the new switch to another vendor extends the temporary retry.
        record_switch(&config, root, pair, None, true);
        assert!(want_software());
        record_switch(&config, root, Some((INTEL, INTEL)), None, true);
        assert!(!want_software());
        assert_eq!(fs::read_to_string(&config).unwrap(), "# encoder = nvenc\n");
    }

    #[test]
    fn explicit_encoder_and_unrecognized_retry_file_are_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let config = root.join("sunshine.conf");
        let pair = Some((INTEL, NVIDIA));
        fs::write(&config, "encoder = nvenc\n").unwrap();
        record_switch(&config, root, pair, pair, false);
        assert!(!root.join(RETRY_FILE).exists());
        fs::write(&config, "encoder = auto\n").unwrap();
        fs::write(root.join(RETRY_FILE), "unrelated").unwrap();
        record_switch(&config, root, pair, pair, false);
        clear_retry(root);
        assert!(!prefer_software(&config, root, || vec![INTEL, NVIDIA]));
        assert_eq!(
            fs::read_to_string(root.join(RETRY_FILE)).unwrap(),
            "unrelated"
        );
    }

    #[test]
    #[ignore = "read-only replay of supplied Sunshine switch diagnostics"]
    fn native_replay_hybrid_graphics_log() {
        let path = std::env::var_os("LLREMOTE_DISPLAY_LOG").expect("diagnostic path");
        let path = Path::new(&path);
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("sunshine.conf");
        fs::write(&config, "locale = zh\n").unwrap();
        let vendors = crate::platform::hardware_gpu_vendors();
        assert!(!prefer_software(&config, dir.path(), || vendors.clone()));
        let mut log = super::super::IncomingLog::default();
        let mut bursts = 0;
        let mut reader = std::io::BufReader::new(File::open(path).unwrap());
        let mut line = Vec::new();
        while std::io::BufRead::read_until(&mut reader, b'\n', &mut line).unwrap() > 0 {
            let failed = log.display_switch.failed_vendors();
            log.read_events(&line);
            line.clear();
            if failed.is_none() && log.display_switch.failed_vendors().is_some() {
                let pair = log.display_switch.failed_vendors();
                assert_eq!(pair, Some((INTEL, NVIDIA)));
                record_switch(&config, dir.path(), pair, pair, false);
                assert!(prefer_software(&config, dir.path(), || vendors.clone()));
                assert_eq!(log.control.count, 1);
                bursts += 1;
            }
        }
        assert!(log.display_switch.failed_vendors().is_none());
        assert_eq!(log.control.count, 0);
        assert_eq!(
            bursts,
            std::env::var("LLREMOTE_EXPECTED_BURSTS")
                .unwrap()
                .parse::<usize>()
                .unwrap()
        );
        println!("Matched {bursts} cross-vendor encoder failure intervals and session end");
    }
}
