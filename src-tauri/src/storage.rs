use crate::{
    error::{AppError, ErrorCode, Result},
    model::{AccountData, Device, DeviceEdit, Preferences},
};
use sha2::{Digest, Sha256};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};
use zeroize::{Zeroize, Zeroizing};

pub fn digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    write_atomic(path, bytes, true)
}

fn write_atomic(path: &Path, bytes: &[u8], preserve_previous: bool) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| AppError::new(ErrorCode::StorageFailed, "数据路径无效。"))?;
    fs::create_dir_all(parent)?;
    let temp = parent.join(format!(".{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        use std::io::Write;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        if preserve_previous && path.exists() {
            fs::copy(path, path.with_extension("bak"))?;
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            use windows_sys::Win32::Storage::FileSystem::{
                MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
            };
            let from: Vec<u16> = temp.as_os_str().encode_wide().chain(Some(0)).collect();
            let to: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            if unsafe {
                MoveFileExW(
                    from.as_ptr(),
                    to.as_ptr(),
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
            } == 0
            {
                return Err(std::io::Error::last_os_error().into());
            }
        }
        #[cfg(not(windows))]
        fs::rename(&temp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

pub(crate) fn read_json<T: serde::de::DeserializeOwned + Default>(path: &Path) -> Result<(T, bool)> {
    if !path.exists() {
        return Ok((T::default(), false));
    }
    let bytes = fs::read(path)?;
    match serde_json::from_slice(&bytes) {
        Ok(value) => Ok((value, false)),
        Err(_) => {
            let backup = fs::read(path.with_extension("bak"))?;
            Ok((serde_json::from_slice(&backup)?, true))
        }
    }
}

const HISTORY_LIMIT: usize = 60;

fn timestamp(value: &str) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    chrono::DateTime::parse_from_rfc3339(value).ok()
}

fn device_priority(device: &Device) -> (Option<chrono::DateTime<chrono::FixedOffset>>, bool, u32) {
    let confirmed = device
        .uuid
        .as_ref()
        .is_some_and(|uuid| !uuid.trim().is_empty());
    let priority = u32::from(device.credential_ref.is_some()) * 10
        + u32::from(device.favorite) * 3
        + u32::from(device.display_name != device.host_name) * 2
        + u32::from(device.wallpaper.is_some())
        + u32::from(!device.note.is_empty())
        + u32::from(device.preferences != crate::model::StreamPreferences::default())
        + u32::from(device.quick_apps != ["Desktop"]);
    (device.last_connected_at.as_deref().and_then(timestamp), confirmed, priority)
}

pub struct Store {
    pub root: PathBuf,
    pub preferences: Preferences,
    pub account_data: AccountData,
    pub account_scope: String,
    pub warning: Option<String>,
}
impl Store {
    pub fn open(root: PathBuf) -> Result<Self> {
        fs::create_dir_all(&root)?;
        let (preferences, recovered) = read_json(&root.join("preferences.json"))?;
        let mut store = Self {
            root,
            preferences,
            account_data: AccountData::default(),
            account_scope: String::new(),
            warning: recovered.then(|| "偏好文件损坏，已读取上一份备份。".into()),
        };
        store.switch_account(None)?;
        Ok(store)
    }
    pub fn switch_account(&mut self, username: Option<&str>) -> Result<()> {
        let scope = username
            .map(|u| digest(&u.trim().to_lowercase()))
            .unwrap_or_else(|| "unassigned".into());
        if scope == self.account_scope {
            return Ok(());
        }
        let path = self.root.join("accounts").join(&scope).join("devices.json");
        let (mut data, recovered): (AccountData, bool) = read_json(&path)?;
        for device in &mut data.devices {
            device.status = "unknown".into();
            device.service_ready = None;
        }
        self.account_data = data;
        self.account_scope = scope;
        let migration_needed = self.account_data.identity_migration_version < 1;
        let original_count = self.account_data.devices.len();
        if migration_needed {
            self.merge_duplicate_host_names();
            self.account_data.identity_migration_version = 1;
        }
        let mut devices = std::mem::take(&mut self.account_data.devices);
        devices.sort_by_key(|device| (device.source == "account" && device.uuid.is_none()
            && device.peer_code.is_none(), Reverse(device_priority(device))));
        for device in devices {
            // Replaying an unverified list entry through same_host would bind
            // it to a previous owner of this transient ID before the first refresh.
            if device.source == "account" && device.uuid.is_none() && device.peer_code.is_none() {
                self.account_data.devices.push(device);
            } else {
                self.merge_device(device);
            }
        }
        let pruned = self.prune_history();
        if pruned || self.account_data.devices.len() < original_count || (migration_needed && path.exists()) {
            self.save_deletion(self.account_data.clone())?;
        }
        if recovered {
            self.warning = Some("设备文件损坏，已读取上一份备份。".into());
        }
        Ok(())
    }
    pub fn save_preferences(&self) -> Result<()> {
        atomic_write(
            &self.root.join("preferences.json"),
            &serde_json::to_vec_pretty(&self.preferences)?,
        )
    }
    pub fn save_devices(&self) -> Result<()> {
        atomic_write(
            &self
                .root
                .join("accounts")
                .join(&self.account_scope)
                .join("devices.json"),
            &serde_json::to_vec_pretty(&self.account_data)?,
        )
    }
    pub fn add_history(&mut self, entry: crate::model::HistoryEntry) {
        self.account_data.history.push(entry);
        self.prune_history();
    }

    fn prune_history(&mut self) -> bool {
        let history = &mut self.account_data.history;
        if history.len() <= HISTORY_LIMIT {
            return false;
        }
        // Stable order keeps the newest insertion for equal, second-resolution dates.
        history.sort_by_key(|entry| timestamp(&entry.connected_at));
        let removed: Vec<_> = history.drain(..history.len() - HISTORY_LIMIT).collect();
        let removed_devices: HashSet<String> = removed
            .into_iter()
            .filter_map(|entry| entry.device_id)
            .collect();
        let retained_devices: HashSet<&str> = self
            .account_data
            .history
            .iter()
            .filter_map(|entry| entry.device_id.as_deref())
            .collect();
        for device in &mut self.account_data.devices {
            if removed_devices.contains(&device.id) && !retained_devices.contains(device.id.as_str()) {
                device.history_fallback_hidden = true;
            }
        }
        true
    }

    fn merge_duplicate_host_names(&mut self) {
        // Use successful streams only. A directory refresh or failed attempt can
        // have a later observedAt than the last working profile.
        let mut groups: BTreeMap<String, Vec<Device>> = BTreeMap::new();
        for mut device in std::mem::take(&mut self.account_data.devices) {
            let Some(key) = device.host_name_key() else {
                self.account_data.devices.push(device);
                continue;
            };
            let success = self.account_data.history.iter()
                .filter(|entry| entry.device_id.as_ref() == Some(&device.id) && entry.result == "success")
                .filter_map(|entry| timestamp(&entry.connected_at).map(|date| (date, &entry.connected_at)))
                .max_by_key(|(date, _)| *date);
            if let Some((date, time)) = success {
                if Some(date) > device.last_connected_at.as_deref().and_then(timestamp) {
                    device.last_connected_at = Some(time.clone());
                }
            }
            groups.entry(key).or_default().push(device);
        }
        for mut group in groups.into_values() {
            group.sort_by_key(device_priority);
            let mut winner = group.pop().expect("nonempty host group");
            // Keep the winning identity and stream settings. A matching name
            // does not turn the older UUID or its password into an alias.
            for other in group.into_iter().rev() {
                for entry in &mut self.account_data.history {
                    if entry.device_id.as_ref() == Some(&other.id) {
                        entry.device_id = Some(winner.id.clone());
                    }
                }
                winner.favorite |= other.favorite;
                winner.history_fallback_hidden |= other.history_fallback_hidden;
                if winner.note.is_empty() { winner.note = other.note; }
                if winner.wallpaper.is_none() { winner.wallpaper = other.wallpaper; }
                if (winner.display_name.is_empty() || winner.display_name == winner.host_name)
                    && !other.display_name.is_empty() && other.display_name != other.host_name {
                    winner.display_name = other.display_name;
                }
                if winner.direct_address.is_none() && winner.source != "direct" {
                    winner.direct_address = other.direct_address.or_else(||
                        (other.source == "direct").then(|| other.address.clone()).flatten());
                }
                if winner.source == "direct" && other.source == "account" && other.nat_id.is_some() {
                    winner.direct_address = winner.direct_address.or(winner.address);
                    winner.address = other.address;
                    winner.nat_id = other.nat_id;
                    winner.account_host_name = other.account_host_name;
                    winner.source = "account".into();
                }
            }
            self.account_data.devices.push(winner);
        }
    }

    pub fn device(&self, id: &str) -> Result<Device> {
        self.account_data
            .devices
            .iter()
            .find(|d| d.id == id)
            .cloned()
            .ok_or_else(|| {
                AppError::new(
                    ErrorCode::Offline,
                    "设备已移除或不属于当前账号，请刷新设备列表。",
                )
            })
    }
    pub fn remove_device(&mut self, id: &str) -> Result<()> {
        let device = self.device(id)?;
        let wallpaper = device.wallpaper.as_deref()
            .map(|relative| self.obsolete_wallpaper(relative, id)).transpose()?.flatten();
        let credential = device.credential_ref.as_deref()
            .map(|reference| self.obsolete_device_credential(&device, reference))
            .transpose()?.filter(|obsolete| *obsolete)
            .and(device.credential_ref.as_deref());
        let mut account = self.account_data.clone();
        account.devices.retain(|candidate| candidate.id != id);
        account.history.retain(|entry| entry.device_id.as_deref() != Some(id));
        self.save_deletion(account)?;
        let credential_result = credential.map(|reference| Vault::new(&self.root).delete(reference)).transpose();
        let wallpaper_result = wallpaper.map(|path| match fs::remove_file(path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(AppError::from(error)),
            _ => Ok(()),
        }).transpose();
        credential_result?;
        wallpaper_result?;
        Ok(())
    }

    pub fn remove_history_entry(&mut self, id: &str) -> Result<()> {
        let mut account = self.account_data.clone();
        let device_id = if let Some(index) = account.history.iter().position(|entry| entry.id == id) {
            account.history.remove(index).device_id
        } else if let Some(device_id) = id.strip_prefix("saved-") {
            if account.history.iter().any(|entry| entry.device_id.as_deref() == Some(device_id)) {
                return Ok(());
            }
            Some(device_id.to_owned())
        } else {
            return Ok(());
        };
        if let Some(device) = account.devices.iter_mut().find(|device| device_id.as_ref() == Some(&device.id)) {
            device.history_fallback_hidden = true;
        } else if id.starts_with("saved-") {
            return Ok(());
        }
        self.save_deletion(account)
    }

    fn save_deletion(&mut self, account: AccountData) -> Result<()> {
        let path = self.root.join("accounts").join(&self.account_scope).join("devices.json");
        let bytes = serde_json::to_vec_pretty(&account)?;
        // Write sanitized recovery data first so recovery never restores deleted rows.
        write_atomic(&path.with_extension("bak"), &bytes, false)?;
        write_atomic(&path, &bytes, false)?;
        self.account_data = account;
        Ok(())
    }

    fn obsolete_device_credential(&self, device: &Device, reference: &str) -> Result<bool> {
        let owned = device.uuid.iter().chain(&device.nat_id).chain(&device.known_nat_ids)
            .chain(&device.peer_code)
            .any(|identity| Vault::reference(&self.account_scope, identity).eq_ignore_ascii_case(reference));
        if !owned || self.account_data.devices.iter()
            .any(|other| other.id != device.id && other.credential_ref.as_deref().is_some_and(|value| value.eq_ignore_ascii_case(reference)))
        {
            return Ok(false);
        }
        let accounts = self.root.join("accounts");
        if accounts.exists() {
            for entry in fs::read_dir(accounts)? {
                let entry = entry?;
                if !entry.file_type()?.is_dir() || entry.file_name() == self.account_scope.as_str() {
                    continue;
                }
                let (account, _): (AccountData, bool) = read_json(&entry.path().join("devices.json"))?;
                if account.devices.iter().any(|other| other.credential_ref.as_deref().is_some_and(|value| value.eq_ignore_ascii_case(reference))) {
                    return Ok(false);
                }
            }
        }
        let directory = self.root.join("credentials");
        if directory.exists() && directory.canonicalize()? != self.root.canonicalize()?.join("credentials") {
            return Err(AppError::new(ErrorCode::PermissionDenied, "凭据不在应用数据目录内，无法删除。"));
        }
        Ok(true)
    }
    pub fn merge_account_directory(&mut self, directory: Vec<Device>) {
        for device in &mut self.account_data.devices {
            device.account_online = false;
            if device.source == "account" {
                device.status = "offline".into();
                device.service_ready = None;
            }
        }
        // A pclist ID is a route for this snapshot. Previously used IDs can
        // belong to a different machine now. Never let one profile absorb two
        // live entries, even if they have the same name or share an old ID.
        let mut seen = HashSet::new();
        for incoming in &directory {
            let Some(peer) = incoming.nat_id.as_deref().map(str::trim).filter(|id| !id.is_empty()) else { continue };
            if !seen.insert(peer.to_ascii_lowercase()) { continue; }
            let name = incoming.directory_name_key();
            let unique = name.is_some() && directory.iter()
                .filter(|row| row.directory_name_key() == name).count() == 1;
            let same_peer = |d: &Device| d.nat_id.as_deref().is_some_and(|id| id.eq_ignore_ascii_case(peer));
            let same_name = |d: &Device| name.is_some() && d.directory_name_key() == name;
            let available = |d: &Device| !d.account_online && (same_peer(d) ||
                !directory.iter().any(|other| d.nat_id.as_deref().zip(other.nat_id.as_deref())
                    .is_some_and(|(saved, live)| saved.eq_ignore_ascii_case(live))
                    && (d.directory_name_key() == other.directory_name_key() || d.last_connected_at.is_none())));
            let candidates: Vec<_> = self.account_data.devices.iter().filter(|d| available(d))
                .filter(|d| incoming.uuid.as_deref().is_none_or(|uuid| d.uuid.is_none() || d.matches_uuid(uuid)))
                .collect();
            // Pick one saved identity, using successful connections rather than
            // last observation. Keep other confirmed profiles and their history.
            let chosen = candidates.iter().copied()
                .filter(|d| incoming.uuid.as_deref().is_some_and(|uuid| d.matches_uuid(uuid))
                    || (same_name(d) && (unique || same_peer(d))))
                .max_by_key(|d| {
                    let (success, confirmed, edits) = device_priority(d);
                    (incoming.uuid.as_deref().is_some_and(|uuid| d.matches_uuid(uuid)),
                        success, confirmed, same_peer(d), edits)
                })
                .or_else(|| {
                    // Allow a rename for an unconnected entry. Do not bind
                    // an unrelated new name to an old successful connection.
                    let mut current = candidates.iter().copied().filter(|d| same_peer(d)
                        && (d.last_connected_at.is_none() || name.is_none()));
                    current.next().filter(|_| current.next().is_none())
                });
            let mut ids = Vec::new();
            if let Some(profile) = chosen {
                ids.push(profile.id.clone());
                ids.extend(candidates.iter().filter(|d| d.uuid.is_none() && d.id != profile.id
                    && same_name(d) && (unique || same_peer(d))).map(|d| d.id.clone()));
            }
            let id = self.merge_device_with_matches(incoming.clone(), Some(&ids));
            for other in &mut self.account_data.devices {
                if other.id != id && same_peer(other) {
                    other.nat_id = None;
                }
            }
            let saved = self.account_data.devices.iter_mut().find(|d| d.id == id).expect("directory row");
            saved.account_online = true;
            saved.nat_id = Some(peer.to_owned());
            saved.status = incoming.status.clone();
            saved.service_ready = incoming.service_ready;
            saved.observed_at = incoming.observed_at.clone();
            if incoming.address.is_some() { saved.address = incoming.address.clone(); }
        }
    }

    pub fn save_connected_device(
        &mut self,
        connected: Device,
        profile: Option<&Device>,
        selected: Option<&Device>,
    ) -> Result<String> {
        let separate = !connected.note.is_empty();
        let uuid = connected.uuid.as_deref().expect("probed host");
        if let Some(profile) = profile {
            let saved = self.account_data.devices.iter_mut().find(|d| d.id == profile.id)
                .ok_or_else(|| AppError::new(ErrorCode::Offline, "设备资料已更新，请重新连接。"))?;
            if saved.uuid != profile.uuid && !saved.matches_uuid(uuid) {
                return Err(AppError::new(ErrorCode::PermissionDenied, "设备身份已变更，请重新连接。"));
            }
            // The user confirmed the replacement and Moonlight has paired
            // the new UUID. Never carry an obsolete code credential across it.
            if saved.uuid.is_some() && !saved.matches_uuid(uuid) {
                saved.credential_ref = None;
                saved.credential_state = "missing".into();
                saved.peer_code = None;
                saved.known_nat_ids.clear();
            }
            saved.uuid = connected.uuid.clone();
        }
        // Only the confirmed profile owns the live route after a successful stream.
        if connected.source == "account" && connected.nat_id.is_some() {
            for other in &mut self.account_data.devices {
                if other.uuid.is_some() && !other.matches_uuid(uuid) && other.nat_id == connected.nat_id {
                    other.nat_id = None;
                    other.account_online = false;
                    other.status = "offline".into();
                    other.service_ready = None;
                    other.known_nat_ids.retain(|id| Some(id) != connected.nat_id.as_ref());
                }
            }
        }
        let mut other_ids: Vec<_> = self.account_data.devices.iter()
            .filter(|d| d.matches_uuid(uuid)).map(|d| d.id.clone()).collect();
        if let Some(row) = selected.filter(|d| d.uuid.is_none()) {
            if self.account_data.devices.iter().any(|d| d.id == row.id && d.uuid.is_none()) {
                other_ids.push(row.id.clone());
            }
        }
        let id = self.merge_device_with_matches(connected.clone(), Some(&other_ids));
        let saved = self.account_data.devices.iter_mut().find(|d| d.id == id).expect("merged profile");
        if let Some(name) = connected.sunshine_host_name {
            if saved.display_name.is_empty() || saved.display_name == saved.host_name {
                saved.display_name = name.clone();
            }
            saved.host_name = name;
        }
        if separate { saved.note = connected.note; }
        if connected.credential_ref.is_some() {
            saved.credential_ref = connected.credential_ref;
            saved.credential_state = connected.credential_state;
        }
        if connected.source == "account" && connected.nat_id.is_some() {
            saved.account_online = true;
            saved.nat_id = connected.nat_id;
            saved.account_host_name = selected.and_then(|d| d.account_host_name.clone())
                .or_else(|| saved.account_host_name.take());
        }
        Ok(id)
    }

    pub fn merge_device(&mut self, incoming: Device) -> String {
        self.merge_device_with_matches(incoming, None)
    }

    fn merge_device_with_matches(&mut self, mut incoming: Device, explicit_ids: Option<&[String]>) -> String {
        for identifier in [
            &mut incoming.nat_id,
            &mut incoming.uuid,
            &mut incoming.peer_code,
        ] {
            *identifier = identifier
                .take()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty());
        }
        if incoming.source == "direct" {
            incoming.direct_address = incoming
                .direct_address
                .clone()
                .or_else(|| incoming.address.clone());
        }
        let mut matches: Vec<Device> = self
            .account_data
            .devices
            .iter()
            .filter(|d| match explicit_ids {
                Some(ids) => ids.contains(&d.id),
                None => d.same_host(&incoming),
            })
            .cloned()
            .collect();
        let known_uuids: HashSet<String> = matches
            .iter()
            .filter_map(|device| device.uuid.as_deref())
            .map(|uuid| uuid.trim().to_ascii_lowercase())
            .filter(|uuid| !uuid.is_empty())
            .collect();
        if incoming.uuid.is_none() && known_uuids.len() > 1 {
            // The directory can reuse a peer ID across different Sunshine hosts.
            // Resolve an unverified directory row only when its current peer ID
            // and reported host name point to one of the verified records.
            let directory_match = if incoming.source == "account"
                && incoming.peer_code.is_none()
                && incoming.credential_ref.is_none()
                && !incoming.host_name.trim().is_empty()
            {
                let mut candidates = matches.iter().filter(|device| {
                    device
                        .uuid
                        .as_deref()
                        .is_some_and(|uuid| !uuid.trim().is_empty())
                        && device
                            .nat_id
                            .as_deref()
                            .zip(incoming.nat_id.as_deref())
                            .is_some_and(|(saved, reported)| saved.eq_ignore_ascii_case(reported))
                        && device
                            .host_name
                            .trim()
                            .eq_ignore_ascii_case(incoming.host_name.trim())
                });
                candidates
                    .next()
                    .filter(|_| candidates.next().is_none())
                    .map(|device| device.id.clone())
            } else {
                None
            };
            matches.retain(|device| {
                device.id == incoming.id
                    || directory_match.as_deref() == Some(device.id.as_str())
                    || (device.uuid.is_none()
                        && (directory_match.is_none()
                            || device
                                .host_name
                                .trim()
                                .eq_ignore_ascii_case(incoming.host_name.trim())))
            });
        }
        let primary = matches.iter().find(|device| device.id == incoming.id)
            .or_else(|| explicit_ids.and_then(|ids| ids.first())
                .and_then(|id| matches.iter().find(|d| &d.id == id)))
            .or_else(|| matches.iter().max_by_key(|device| device_priority(device)));
        if let Some(primary) = primary {
            let mut current = primary.clone();
            let latest = matches
                .iter()
                .chain(std::iter::once(&incoming))
                .max_by(|left, right| {
                    left.observed_at
                        .as_ref()
                        .max(left.last_connected_at.as_ref())
                        .cmp(
                            &right
                                .observed_at
                                .as_ref()
                                .max(right.last_connected_at.as_ref()),
                        )
                })
                .unwrap()
                .clone();
            let credential = matches
                .iter()
                .chain(std::iter::once(&incoming))
                .filter(|device| device.credential_ref.is_some())
                .max_by_key(|device| {
                    (
                        device.credential_state == "valid",
                        device
                            .observed_at
                            .as_ref()
                            .max(device.last_connected_at.as_ref()),
                    )
                })
                .map(|device| {
                    (
                        device.credential_ref.clone(),
                        device.credential_state.clone(),
                    )
                });
            if current.display_name.is_empty() || current.display_name == current.host_name {
                if let Some(customized) =
                    matches
                        .iter()
                        .chain(std::iter::once(&incoming))
                        .find(|device| {
                            !device.display_name.is_empty()
                                && device.display_name != device.host_name
                        })
                {
                    current.display_name = customized.display_name.clone();
                }
            }
            current.favorite |= incoming.favorite || matches.iter().any(|d| d.favorite);
            current.history_fallback_hidden |= incoming.history_fallback_hidden || matches.iter().any(|d| d.history_fallback_hidden);
            current.account_online |= incoming.account_online || matches.iter().any(|d| d.account_online);
            if current.wallpaper.is_none() {
                current.wallpaper = matches
                    .iter()
                    .find_map(|d| d.wallpaper.clone())
                    .or_else(|| incoming.wallpaper.clone());
            }
            if current.note.is_empty() {
                current.note = matches
                    .iter()
                    .find(|d| !d.note.is_empty())
                    .map(|d| d.note.clone())
                    .unwrap_or_else(|| incoming.note.clone());
            }
            if current.peer_code.is_none() {
                current.peer_code = matches.iter().find_map(|d| d.peer_code.clone());
            }
            current.direct_address = incoming.direct_address.clone()
                .or(current.direct_address)
                .or_else(|| matches.iter().find_map(|d| d.direct_address.clone()));
            let preserve_settings = explicit_ids.is_some() && current.last_connected_at.is_some();
            if !preserve_settings && current.preferences == crate::model::StreamPreferences::default() {
                if let Some(customized) = matches
                    .iter()
                    .chain(std::iter::once(&incoming))
                    .find(|device| device.preferences != crate::model::StreamPreferences::default())
                {
                    current.preferences = customized.preferences.clone();
                }
            }
            if !preserve_settings && current.quick_apps == ["Desktop"] {
                if let Some(customized) = matches
                    .iter()
                    .chain(std::iter::once(&incoming))
                    .find(|device| device.quick_apps != ["Desktop"])
                {
                    current.quick_apps = customized.quick_apps.clone();
                }
            }
            for history in &mut self.account_data.history {
                if history.device_id.as_deref() == Some(&incoming.id)
                    || matches
                        .iter()
                        .any(|d| history.device_id.as_deref() == Some(&d.id))
                {
                    history.device_id = Some(current.id.clone());
                }
            }
            self.account_data
                .devices
                .retain(|d| !matches.iter().any(|matched| matched.id == d.id));
            let unverified_account_name =
                incoming.source == "account" && incoming.uuid.is_none() && current.uuid.is_some();
            if crate::model::host_name_key(&latest.host_name).is_some() && !unverified_account_name {
                if current.display_name.is_empty() || current.display_name == current.host_name {
                    current.display_name = latest.host_name.clone();
                }
                current.host_name = latest.host_name;
            }
            if incoming.uuid.is_some() || current.uuid.is_some() {
                for id in matches
                    .iter()
                    .chain(std::iter::once(&incoming))
                    .flat_map(|device| device.nat_id.iter().chain(&device.known_nat_ids))
                {
                    if !current.known_nat_ids.iter().any(|known| known.eq_ignore_ascii_case(id)) {
                        current.known_nat_ids.push(id.clone());
                    }
                }
            }
            current.nat_id = latest.nat_id.or_else(|| incoming.nat_id.clone()).or(current.nat_id);
            current.account_host_name = incoming
                .account_host_name.clone()
                .or_else(|| matches.iter().find_map(|device| device.account_host_name.clone()))
                .or(current.account_host_name);
            current.sunshine_host_name = incoming
                .sunshine_host_name.clone()
                .or(latest.sunshine_host_name)
                .or(current.sunshine_host_name);
            current.uuid = incoming.uuid.clone().or(current.uuid);
            // Never replace the VPN route with the IP used for a direct stream.
            current.address = matches.iter().chain(std::iter::once(&incoming))
                .filter(|d| d.source != "direct" && d.address.is_some())
                .max_by_key(|d| d.observed_at.as_ref().max(d.last_connected_at.as_ref()))
                .and_then(|d| d.address.clone());
            current.peer_code = latest.peer_code.or_else(|| incoming.peer_code.clone()).or(current.peer_code);
            current.status = latest.status;
            current.service_ready = latest.service_ready;
            current.observed_at = latest.observed_at;
            if !latest.apps.is_empty() {
                current.apps = latest.apps;
            } else if !incoming.apps.is_empty() {
                current.apps = incoming.apps.clone();
            }
            current.last_connected_at = matches
                .iter()
                .chain(std::iter::once(&incoming))
                .filter_map(|device| device.last_connected_at.clone())
                .max_by_key(|time| timestamp(time));
            if let Some((reference, state)) = credential {
                current.credential_ref = reference;
                current.credential_state = state;
            }
            if incoming.source == "account" || matches.iter().any(|device| device.source == "account") {
                current.source = "account".into();
            } else if incoming.source == "code" || matches.iter().any(|device| device.source == "code") {
                current.source = "code".into();
            } else if current.direct_address.is_some() && current.address.is_none() {
                current.source = "direct".into();
                current.address = current.direct_address.clone();
            }
            let id = current.id.clone();
            self.account_data.devices.push(current);
            id
        } else {
            let id = incoming.id.clone();
            self.account_data.devices.push(incoming);
            id
        }
    }
    pub fn edit_device(&mut self, edit: &DeviceEdit) -> Result<()> {
        let name = edit.display_name.trim();
        if name.is_empty() || name.chars().count() > 64 || edit.note.chars().count() > 256 {
            return Err(AppError::new(
                ErrorCode::InvalidInput,
                "设备名称为 1–64 个字符，备注不超过 256 个字符。",
            ));
        }
        let device = self.device(&edit.device_id)?;
        let changing_wallpaper = edit.reset_wallpaper || edit.wallpaper_path.is_some();
        let obsolete = if changing_wallpaper {
            device
                .wallpaper
                .as_deref()
                .map(|relative| self.obsolete_wallpaper(relative, &device.id))
                .transpose()?
                .flatten()
        } else {
            None
        };
        let wallpaper = if edit.reset_wallpaper {
            None
        } else if let Some(path) = &edit.wallpaper_path {
            Some(self.import_wallpaper(Path::new(path))?)
        } else {
            device.wallpaper.clone()
        };
        let imported = edit.wallpaper_path.is_some() && !edit.reset_wallpaper;
        let index = self
            .account_data
            .devices
            .iter()
            .position(|d| d.id == edit.device_id)
            .unwrap();
        let current = &mut self.account_data.devices[index];
        current.display_name = name.into();
        current.favorite = edit.favorite;
        current.note = edit.note.trim().into();
        current.wallpaper = wallpaper.clone();
        if let Err(error) = self.save_devices() {
            self.account_data.devices[index] = device;
            if imported {
                if let Some(relative) = &wallpaper {
                    fs::remove_file(self.root.join(relative))?;
                }
            }
            return Err(error);
        }
        // Delete only the superseded managed copy after saving the new record.
        // The selected source and bundled default are never cleanup targets.
        if let Some(path) = obsolete {
            if let Err(error) = fs::remove_file(&path) {
                if error.kind() != std::io::ErrorKind::NotFound {
                    let committed =
                        std::mem::replace(&mut self.account_data.devices[index], device);
                    if self.save_devices().is_err() {
                        self.account_data.devices[index] = committed;
                        return Err(AppError::new(
                            ErrorCode::StorageFailed,
                            "设备设置已保存，但旧壁纸删除失败，请检查壁纸目录权限。",
                        ));
                    }
                    if imported {
                        if let Some(relative) = &wallpaper {
                            fs::remove_file(self.root.join(relative))?;
                        }
                    }
                    return Err(AppError::new(
                        ErrorCode::StorageFailed,
                        "旧壁纸无法删除，已保留原设置，请检查图片是否被占用或设为只读。",
                    ));
                }
            }
        }
        Ok(())
    }
    fn obsolete_wallpaper(&self, relative: &str, device_id: &str) -> Result<Option<PathBuf>> {
        let path = Path::new(relative);
        // Only flat custom bitmaps in Data/wallpapers are managed by LL.
        // Default SVG assets and paths outside that directory are preserved.
        if !relative.starts_with("wallpapers/")
            || path.components().count() != 2
            || path
                .components()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
            || !path.extension().is_some_and(|extension| {
                matches!(
                    extension.to_string_lossy().to_ascii_lowercase().as_str(),
                    "png" | "jpg" | "jpeg" | "webp"
                )
            })
        {
            return Ok(None);
        }
        if self
            .account_data
            .devices
            .iter()
            .any(|device| device.id != device_id && device.wallpaper.as_deref() == Some(relative))
        {
            return Ok(None);
        }
        // Imports are unique, but legacy records can share a managed image.
        let accounts = self.root.join("accounts");
        if accounts.exists() {
            for entry in fs::read_dir(accounts)? {
                let entry = entry?;
                if !entry.file_type()?.is_dir() || entry.file_name() == self.account_scope.as_str()
                {
                    continue;
                }
                let (account, _): (AccountData, bool) =
                    read_json(&entry.path().join("devices.json"))?;
                if account
                    .devices
                    .iter()
                    .any(|device| device.wallpaper.as_deref() == Some(relative))
                {
                    return Ok(None);
                }
            }
        }
        let absolute = self.root.join(path);
        let metadata = match fs::symlink_metadata(&absolute) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let root = self.root.canonicalize()?;
        let directory = self.root.join("wallpapers").canonicalize()?;
        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || directory != root.join("wallpapers")
            || absolute.canonicalize()?.parent() != Some(directory.as_path())
        {
            return Err(AppError::new(
                ErrorCode::PermissionDenied,
                "旧壁纸不在应用壁纸目录内，无法删除。",
            ));
        }
        Ok(Some(absolute))
    }
    fn import_wallpaper(&self, path: &Path) -> Result<String> {
        let (bytes, extension) = read_wallpaper(path)?;
        let relative = format!("wallpapers/{}.{extension}", uuid::Uuid::new_v4());
        atomic_write(&self.root.join(&relative), &bytes)?;
        Ok(relative)
    }
    pub fn wallpaper_path(&self, relative: &str) -> Result<PathBuf> {
        let path = Path::new(relative);
        if path.is_absolute()
            || !relative.starts_with("wallpapers/")
            || path
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            return Err(AppError::new(
                ErrorCode::PermissionDenied,
                "壁纸路径不在应用数据目录内。",
            ));
        }
        let absolute = self.root.join(path).canonicalize()?;
        if !absolute.starts_with(self.root.canonicalize()?) {
            return Err(AppError::new(
                ErrorCode::PermissionDenied,
                "壁纸路径不在应用数据目录内。",
            ));
        }
        Ok(absolute)
    }
}

pub fn read_wallpaper(path: &Path) -> Result<(Vec<u8>, &'static str)> {
    const MAX_BYTES: u64 = 5 * 1024 * 1024;
    let file = fs::File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(AppError::new(
            ErrorCode::InvalidInput,
            "请选择不超过 5 MB 的 PNG、JPEG 或 WebP 图片。",
        ));
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(AppError::new(
            ErrorCode::InvalidInput,
            "请选择不超过 5 MB 的 PNG、JPEG 或 WebP 图片。",
        ));
    }
    let extension = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        "jpg"
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        "webp"
    } else {
        return Err(AppError::new(
            ErrorCode::InvalidInput,
            "图片格式不受支持，请选择 PNG、JPEG 或 WebP。",
        ));
    };
    Ok((bytes, extension))
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct SecretRecord {
    pub username: String,
    pub password: String,
}
impl Drop for SecretRecord {
    fn drop(&mut self) {
        self.password.zeroize();
    }
}

#[derive(Clone)]
pub struct Vault {
    root: PathBuf,
}
impl Vault {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.join("credentials"),
        }
    }
    pub fn reference(scope: &str, identity: &str) -> String {
        digest(&format!("LLRemote-v1:{scope}:{identity}"))
    }
    pub fn contains(&self, reference: &str) -> bool {
        self.validate_reference(reference).is_ok()
            && self.root.join(format!("{reference}.bin")).is_file()
    }
    pub fn put(&self, reference: &str, secret: &SecretRecord) -> Result<()> {
        self.validate_reference(reference)?;
        let bytes = Zeroizing::new(serde_json::to_vec(secret)?);
        let encrypted = protect(&bytes, reference.as_bytes())?;
        atomic_write(&self.root.join(format!("{reference}.bin")), &encrypted)
    }
    pub fn get(&self, reference: &str) -> Result<SecretRecord> {
        self.validate_reference(reference)?;
        let bytes = fs::read(self.root.join(format!("{reference}.bin"))).map_err(|_| {
            AppError::new(
                ErrorCode::CredentialUnavailable,
                "本机保存的凭据不可用，请重新验证。",
            )
        })?;
        let decrypted = Zeroizing::new(unprotect(&bytes, reference.as_bytes())?);
        serde_json::from_slice(&decrypted).map_err(|_| {
            AppError::new(
                ErrorCode::CredentialUnavailable,
                "本机凭据无法解析，请重新验证。",
            )
        })
    }
    pub fn delete(&self, reference: &str) -> Result<()> {
        self.validate_reference(reference)?;
        let path = self.root.join(format!("{reference}.bin"));
        if path.exists() {
            fs::remove_file(&path)?;
        }
        let backup = path.with_extension("bak");
        if backup.exists() {
            fs::remove_file(backup)?;
        }
        Ok(())
    }
    fn validate_reference(&self, reference: &str) -> Result<()> {
        if reference.len() != 64 || !reference.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(AppError::new(
                ErrorCode::CredentialUnavailable,
                "凭据引用无效。",
            ));
        }
        Ok(())
    }
}

#[cfg(windows)]
fn crypt(bytes: &[u8], entropy: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        },
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr() as *mut u8,
    };
    let entropy = CRYPT_INTEGER_BLOB {
        cbData: entropy.len() as u32,
        pbData: entropy.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let success = unsafe {
        if encrypt {
            CryptProtectData(
                &input,
                std::ptr::null(),
                &entropy,
                std::ptr::null_mut(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                &entropy,
                std::ptr::null_mut(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    if success == 0 {
        return Err(AppError::new(
            ErrorCode::CredentialUnavailable,
            "Windows 无法解密此凭据；更换电脑或用户后需要重新验证。",
        ));
    }
    let mut value =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    if !encrypt {
        unsafe {
            std::ptr::write_bytes(output.pbData, 0, output.cbData as usize);
        }
    }
    unsafe {
        LocalFree(output.pbData as _);
    }
    if value.len() > 65536 {
        value.zeroize();
        return Err(AppError::new(
            ErrorCode::CredentialUnavailable,
            "凭据数据长度无效。",
        ));
    }
    Ok(value)
}
#[cfg(windows)]
fn protect(bytes: &[u8], entropy: &[u8]) -> Result<Vec<u8>> {
    crypt(bytes, entropy, true)
}
#[cfg(windows)]
fn unprotect(bytes: &[u8], entropy: &[u8]) -> Result<Vec<u8>> {
    crypt(bytes, entropy, false)
}
#[cfg(not(windows))]
fn protect(_: &[u8], _: &[u8]) -> Result<Vec<u8>> {
    Err(AppError::new(
        ErrorCode::SystemFailed,
        "凭据保存需要 Windows DPAPI。",
    ))
}
#[cfg(not(windows))]
fn unprotect(_: &[u8], _: &[u8]) -> Result<Vec<u8>> {
    Err(AppError::new(
        ErrorCode::CredentialUnavailable,
        "凭据解密需要 Windows DPAPI。",
    ))
}
