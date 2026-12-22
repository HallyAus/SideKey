//! Explicit hand-offs. The installed OneDrive client transports these files.
//! No file watcher, network listener, automatic import or clipboard polling.
pub mod clipboard;
use crate::model::Config;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    cmp::Reverse,
    collections::BinaryHeap,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::Storage::FileSystem::{
    MoveFileW, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
    FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_FLAG_OPEN_NO_RECALL, FILE_SHARE_READ,
};
type Result<T> = std::result::Result<T, String>;
// SKX2: magic, little-endian JSON length, JSON, payload, SHA-256(payload),
// SHA-256(prefix + JSON + payload hash), footer. The second digest permits
// validating a listing without reading the full payload. Both detect damage,
// not malicious authorship. Only accept content from trusted devices.
const MAGIC: &[u8; 4] = b"SKX2";
const FOOTER: &[u8] = b"SKX-COMPLETE";
const TRAILER: usize = 64 + FOOTER.len();
const MAX_FILE: u64 = 128 * 1024 * 1024;
const MAX_TEXT: u64 = 1024 * 1024;
const MAX_PROFILE: u64 = 512 * 1024;
const BAD: &str = "Incomplete or invalid transfer. Wait for OneDrive to finish syncing.";
static SEQ: AtomicU32 = AtomicU32::new(0);
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    File,
    Profiles,
}
impl Kind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Text => "Clipboard",
            Self::File => "File",
            Self::Profiles => "Profiles",
        }
    }
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Header {
    pub kind: Kind,
    pub name: String,
    pub size: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub header: Header,
    pub id: String,
    digest: [u8; 32],
}
impl Item {
    pub fn age(&self) -> String {
        let Some(t) = self
            .id
            .split('-')
            .nth(1)
            .and_then(|v| v.parse::<u64>().ok())
        else {
            return String::new();
        };
        let delta = now().saturating_sub(t) / 1000;
        if delta < 60 {
            "Just now".into()
        } else if delta < 3600 {
            format!("{} min", delta / 60)
        } else if delta < 86400 {
            format!("{} h", delta / 3600)
        } else {
            format!("{} d", delta / 86400)
        }
    }
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn err(e: io::Error) -> String {
    format!("The transfer could not be completed.\n{e}")
}
pub fn folder() -> Result<PathBuf> {
    let base = std::env::var_os("OneDriveConsumer")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_dir())
        .ok_or("Personal OneDrive is unavailable. Check that it is signed in on this PC.")?;
    Ok(base.join("SideKey"))
}
fn filename(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let port = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    !name.is_empty()
        && name.len() <= 220
        && !name.starts_with(['.', ' '])
        && !name.ends_with(['.', ' '])
        && !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$")
        && !port.is_some_and(|s| s.len() == 1 && s.as_bytes()[0].is_ascii_digit()
                                 || matches!(s, "¹" | "²" | "³"))
        && !name.contains(['/', '\\', ':', '<', '>', '|', '"', '?', '*'])
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}'))
        && !name.to_ascii_lowercase().ends_with(".csv")
}
fn valid(h: &Header) -> bool {
    match h.kind {
        Kind::Text => h.name == "Clipboard text" && (1..=MAX_TEXT).contains(&h.size),
        Kind::Profiles => h.name == "SideKey profiles" && (1..=MAX_PROFILE).contains(&h.size),
        Kind::File => filename(&h.name) && h.size <= MAX_FILE,
    }
}
fn safe_id(s: &str) -> bool {
    let Some(id) = s.strip_prefix("sk-").and_then(|v| v.strip_suffix(".skx")) else {
        return false;
    };
    let mut parts = id.split('-');
    [13, 10, 10].into_iter().all(|n| {
        parts
            .next()
            .is_some_and(|part| part.len() == n && part.bytes().all(|b| b.is_ascii_digit()))
    }) && parts.next().is_none()
}

fn unique_id() -> String {
    format!(
        "{:013}-{:010}-{:010}",
        now(),
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    )
}

fn move_new(from: &Path, to: &Path) -> Result<()> {
    let wide = |p: &Path| -> Result<Vec<u16>> {
        let mut s: Vec<_> = p.as_os_str().encode_wide().collect();
        if s.contains(&0) {
            return Err(BAD.into());
        }
        s.push(0);
        Ok(s)
    };
    let from = wide(from)?;
    let to = wide(to)?;
    // SAFETY: Both buffers are terminated and live through this call.
    // Unlike std::fs::rename, MoveFileW never replaces an existing file.
    if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 {
        return Err(err(io::Error::last_os_error()));
    }
    Ok(())
}

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        // Only ever remove the unique temporary file that we created.
        if !self.0.as_os_str().is_empty() {
            let _ = fs::remove_file(&self.0);
        }
    }
}

fn atomic<T>(target: &Path, write: impl FnOnce(&mut File) -> Result<T>) -> Result<T> {
    let parent = target.parent().ok_or(BAD)?;
    let path = parent.join(format!(".sidekey-{}.tmp", unique_id()));
    let file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .share_mode(0)
        .open(&path)
        .map_err(err)?;
    let mut temp = Temp(path);
    // Drop the handle before cleanup on errors, including unwinding.
    let mut file = file;
    let output = write(&mut file)?;
    file.sync_all().map_err(err)?;
    drop(file);
    move_new(&temp.0, target)?;
    temp.0.clear();
    Ok(output)
}

fn copy_hash(mut reader: impl Read, mut writer: impl Write, size: u64) -> Result<[u8; 32]> {
    let mut hash = Sha256::new();
    let mut count = 0;
    let mut block = [0; 64 * 1024];
    loop {
        let n = reader.read(&mut block).map_err(err)?;
        if n == 0 {
            break;
        }
        count += n as u64;
        if count > size {
            return Err(BAD.into());
        }
        hash.update(&block[..n]);
        writer.write_all(&block[..n]).map_err(err)?;
    }
    if count != size {
        return Err(BAD.into());
    }
    Ok(hash.finalize().into())
}

fn metadata_hash(meta: &[u8], digest: &[u8; 32]) -> [u8; 32] {
    Sha256::new()
        .chain_update(MAGIC)
        .chain_update((meta.len() as u32).to_le_bytes())
        .chain_update(meta)
        .chain_update(digest)
        .finalize()
        .into()
}

fn save(base: &Path, h: Header, reader: impl Read) -> Result<Item> {
    if !valid(&h) {
        return Err(
            "Unsupported transfer or size. Files up to 128 MiB and text up to 1 MiB are supported."
                .into(),
        );
    }
    fs::create_dir_all(base).map_err(err)?;
    if base.is_symlink() {
        return Err("Choose a normal SideKey folder.".into());
    }
    let meta = serde_json::to_vec(&h).map_err(|e| e.to_string())?;
    let id = format!("sk-{}.skx", unique_id());
    let path = base.join(&id);
    let digest = atomic(&path, |f| {
        f.write_all(MAGIC).map_err(err)?;
        f.write_all(&(meta.len() as u32).to_le_bytes())
            .map_err(err)?;
        f.write_all(&meta).map_err(err)?;
        let digest = copy_hash(reader, &mut *f, h.size)?;
        f.write_all(&digest).map_err(err)?;
        f.write_all(&metadata_hash(&meta, &digest)).map_err(err)?;
        f.write_all(FOOTER).map_err(err)?;
        Ok(digest)
    })?;
    Ok(Item {
        header: h,
        id,
        digest,
    })
}
pub fn send_text(base: &Path, s: &str) -> Result<Item> {
    if s.contains('\0') {
        return Err(BAD.into());
    }
    save(
        base,
        Header {
            kind: Kind::Text,
            name: "Clipboard text".into(),
            size: s.len() as u64,
        },
        s.as_bytes(),
    )
}
// Keep the selected file open across the confirmation prompt. Windows denies
// concurrent writers and deletion. Never reopen the selected name to send.
pub struct Source {
    header: Header,
    path: PathBuf,
    file: File,
}
impl std::ops::Deref for Source {
    type Target = Header;
    fn deref(&self) -> &Header {
        &self.header
    }
}

pub fn file_info(path: &Path) -> Result<Source> {
    let name = path
        .file_name()
        .and_then(|v| v.to_str())
        .filter(|s| filename(s))
        .ok_or("Choose a file with a supported filename.")?;
    let meta = path.symlink_metadata().map_err(err)?;
    if !meta.is_file() || meta.len() > MAX_FILE {
        return Err("Choose a regular file up to 128 MiB.".into());
    }
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .map_err(err)?;
    let meta = file.metadata().map_err(err)?;
    let h = Header {
        kind: Kind::File,
        name: name.to_owned(),
        size: meta.len(),
    };
    if !meta.is_file() || !valid(&h) {
        return Err("Choose a regular file up to 128 MiB with a supported filename.".into());
    }
    Ok(Source {
        header: h,
        path: path.to_path_buf(),
        file,
    })
}
pub fn send_file(base: &Path, path: &Path, confirmed: &Source) -> Result<Item> {
    if path != confirmed.path || confirmed.file.metadata().map_err(err)?.len() != confirmed.size {
        return Err("The source changed. Select it again.".into());
    }
    let mut input = &confirmed.file;
    input.rewind().map_err(err)?;
    save(base, confirmed.header.clone(), input)
}
pub fn publish(base: &Path, cfg: &Config) -> Result<Item> {
    if !cfg.check() {
        return Err("Review the shortcuts before publishing.".into());
    }
    let copy = cfg.portable();
    let data = serde_json::to_vec(&copy).map_err(|e| e.to_string())?;
    save(
        base,
        Header {
            kind: Kind::Profiles,
            name: "SideKey profiles".into(),
            size: data.len() as u64,
        },
        &data[..],
    )
}
fn online_only(attributes: u32) -> bool {
    attributes
        & (FILE_ATTRIBUTE_OFFLINE
            | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
            | FILE_ATTRIBUTE_RECALL_ON_OPEN)
        != 0
}

fn open(base: &Path, id: &str, local_only: bool) -> Result<(Item, File)> {
    if !safe_id(id) || !base.symlink_metadata().map_err(err)?.is_dir() {
        return Err(BAD.into());
    }
    let p = base.join(id);
    let info = p.symlink_metadata().map_err(err)?;
    if !info.is_file() || (local_only && online_only(info.file_attributes())) {
        return Err(BAD.into());
    }
    let mut options = OpenOptions::new();
    options.read(true).share_mode(FILE_SHARE_READ);
    if local_only {
        options.custom_flags(FILE_FLAG_OPEN_NO_RECALL);
    }
    let mut f = options.open(p).map_err(err)?;
    let info = f.metadata().map_err(err)?;
    if !info.is_file() || (local_only && online_only(info.file_attributes())) {
        return Err(BAD.into());
    }
    let mut prefix = [0; 8];
    f.read_exact(&mut prefix).map_err(err)?;
    let n = u32::from_le_bytes(prefix[4..].try_into().unwrap()) as usize;
    if &prefix[..4] != MAGIC || !(1..=1024).contains(&n) {
        return Err(BAD.into());
    }
    let mut meta = vec![0; n];
    f.read_exact(&mut meta).map_err(err)?;
    let h: Header = serde_json::from_slice(&meta).map_err(|_| BAD)?;
    if !valid(&h) || info.len() != (8 + n + TRAILER) as u64 + h.size {
        return Err(BAD.into());
    }
    let mut trailer = [0; TRAILER];
    f.seek(SeekFrom::End(-(TRAILER as i64))).map_err(err)?;
    f.read_exact(&mut trailer).map_err(err)?;
    let digest: [u8; 32] = trailer[..32].try_into().unwrap();
    if &trailer[64..] != FOOTER || trailer[32..64] != metadata_hash(&meta, &digest) {
        return Err(BAD.into());
    }
    f.seek(SeekFrom::Start((8 + n) as u64)).map_err(err)?;
    Ok((
        Item {
            header: h,
            id: id.into(),
            digest,
        },
        f,
    ))
}

/// Explicit refresh only. OneDrive may fetch the listed packages.
pub fn latest(base: &Path) -> Result<Vec<Item>> {
    list(base, false)
}

/// Default refresh. Skip virtual entries using the directory enumeration
/// attributes before opening a file, then recheck before any data read.
pub fn latest_local(base: &Path) -> Result<Vec<Item>> {
    list(base, true)
}

fn list(base: &Path, local_only: bool) -> Result<Vec<Item>> {
    let folder = match base.symlink_metadata() {
        Ok(metadata) => metadata,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(err(e)),
    };
    if !folder.is_dir() {
        return Err(BAD.into());
    }
    if local_only && online_only(folder.file_attributes()) {
        return Ok(Vec::new());
    }
    let mut names = BinaryHeap::new();
    let mut failure = None;
    for entry in fs::read_dir(base).map_err(err)? {
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                failure = Some(err(e));
                continue;
            }
        };
        let Ok(id) = entry.file_name().into_string() else {
            continue;
        };
        if !safe_id(&id) {
            continue;
        }
        let info = match entry.metadata() {
            Ok(m) => m,
            Err(e) => {
                failure = Some(err(e));
                continue;
            }
        };
        if local_only && online_only(info.file_attributes()) {
            continue;
        }
        if !info.is_file() || info.len() > MAX_FILE + 8 + 1024 + TRAILER as u64 {
            failure = Some(BAD.into());
            continue;
        }
        names.push(Reverse(id));
        // Bound both memory and the number of possible remote file opens.
        if names.len() > 24 {
            names.pop();
        }
    }
    let mut items = Vec::new();
    for Reverse(id) in names.into_sorted_vec() {
        match open(base, &id, local_only) {
            Ok((item, _)) => items.push(item),
            Err(e) => failure = Some(e),
        }
        if items.len() == 12 {
            break;
        }
    }
    if items.is_empty() {
        if let Some(e) = failure {
            return Err(e);
        }
    }
    Ok(items)
}

fn payload(base: &Path, item: &Item, kind: Kind, writer: impl Write) -> Result<()> {
    if item.header.kind != kind || !valid(&item.header) {
        return Err(BAD.into());
    }
    let (current, file) = open(base, &item.id, false)?;
    if current != *item {
        return Err("This transfer changed. Refresh the list.".into());
    }
    let size = current.header.size;
    if copy_hash(file.take(size), writer, size)? != current.digest {
        return Err(
            "The transfer checksum failed. Wait for OneDrive to sync, then try again.".into(),
        );
    }
    Ok(())
}
fn bytes(base: &Path, item: &Item, kind: Kind) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    payload(base, item, kind, &mut buf)?;
    Ok(buf)
}
pub fn receive_text(base: &Path, item: &Item) -> Result<String> {
    let t = String::from_utf8(bytes(base, item, Kind::Text)?).map_err(|_| BAD)?;
    if t.contains('\0') {
        return Err(BAD.into());
    }
    Ok(t)
}
pub fn profiles(base: &Path, item: &Item, start: bool) -> Result<Config> {
    let mut cfg: Config =
        serde_json::from_slice(&bytes(base, item, Kind::Profiles)?).map_err(|_| BAD)?;
    if !cfg.check() {
        return Err(BAD.into());
    }
    cfg.retain_local(&Config {
        start,
        ..Default::default()
    });
    Ok(cfg)
}
pub fn receive_file(base: &Path, item: &Item, target: &Path) -> Result<()> {
    if !target
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(filename)
    {
        return Err("Choose a new file with a supported name.".into());
    }
    if target.try_exists().map_err(err)? {
        return Err("That name is already in use. Choose a new file.".into());
    }
    atomic(target, |out| payload(base, item, Kind::File, out))
}
#[cfg(test)]
mod tests;
