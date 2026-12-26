//! Finding, downloading, verifying and installing new versions of the app.
//!
//! Only the latest release of one GitHub repository is ever looked at. A
//! package is installed after the user asked for it and its SHA-256 matches
//! the checksum file published beside it. Everything here runs on worker
//! threads; `Updater` is the state the windows show.

use crate::tr;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fmt, fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/Nanichoke/WeatherWidget/releases/latest";
const RELEASE_PAGES: &str = "https://github.com/Nanichoke/WeatherWidget/releases";
const DOWNLOADS: &str = "https://github.com/Nanichoke/WeatherWidget/releases/download/";
/// The only file taken out of a package.
const PACKAGE_EXE: &str = "weather_widget.exe";
const MAX_PACKAGE: u64 = 100 * 1024 * 1024;
const MAX_EXE: u64 = 150 * 1024 * 1024;
const MAX_ENTRIES: usize = 1_000;
/// For connecting and for every single read, not for a whole download.
const NETWORK_TIMEOUT: Duration = Duration::from_secs(20);
/// How long the new version may take to report that it runs.
const HANDOFF_TIMEOUT: Duration = Duration::from_secs(30);
const HANDOFF_ARGUMENT: &str = "--after-update=";
const PENDING_FILE: &str = "pending.json";
const DOWNLOAD_FOLDER: &str = "download-";
const AUTO_CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

type Hash = [u8; 32];

// ---------------------------------------------------------------------------
// Versions, release and checksum
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version(u32, u32, u32);

impl Version {
    /// `1.2.3` or `v1.2.3`. Anything else, such as `1.2.3-beta`, is not a
    /// version to update to.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text
            .strip_prefix('v')
            .unwrap_or(text)
            .split('.')
            .map(|part| {
                let plain = part.bytes().all(|byte| byte.is_ascii_digit())
                    && (part.len() == 1 || !part.starts_with('0'));
                plain.then(|| part.parse::<u32>().ok()).flatten()
            });
        let version = Self(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(version)
    }

    pub fn current() -> Self {
        Self::parse(CURRENT_VERSION).unwrap_or(Self(0, 0, 0))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{}.{}", self.0, self.1, self.2)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    Cancelled,
    Network(String),
    BadRelease(String),
    NoPackage,
    NoChecksum,
    WrongChecksum,
    BadPackage(String),
    NotWritable(String),
    /// Files could not be written or exchanged; the old version is in place.
    Install(String),
    /// The new version did not start; the old version is in place again.
    Restart(String),
    /// The old version could not be put back.
    Broken(String),
}

impl UpdateError {
    /// One or two short lines; `Display` has the details for the log.
    pub fn text(&self, language: &str) -> String {
        match self {
            Self::Cancelled => tr(language, "Đã hủy cập nhật.", "Update cancelled."),
            Self::Network(_) => tr(
                language,
                "Không kết nối được tới GitHub. Hãy kiểm tra mạng rồi thử lại.",
                "Could not reach GitHub. Check the connection and try again.",
            ),
            Self::BadRelease(_) => tr(
                language,
                "Không đọc được thông tin bản phát hành trên GitHub.",
                "The release information on GitHub could not be read.",
            ),
            Self::NoPackage => tr(
                language,
                "Bản phát hành này không có gói cho Windows. Hãy xem trên GitHub.",
                "This release has no Windows package. See it on GitHub.",
            ),
            Self::NoChecksum => tr(
                language,
                "Bản phát hành thiếu mã SHA256 nên không tự cài. Hãy tải từ GitHub.",
                "Not installed: the release has no SHA256 checksum. Get it from GitHub.",
            ),
            Self::WrongChecksum => tr(
                language,
                "Tệp tải về không khớp mã SHA256 nên đã bị xóa.",
                "The download does not match its SHA256 checksum and was deleted.",
            ),
            Self::BadPackage(_) => tr(
                language,
                "Gói cập nhật không hợp lệ nên không được cài.",
                "The update package is not valid and was not installed.",
            ),
            Self::NotWritable(_) => tr(
                language,
                "Không ghi được vào thư mục của ứng dụng. Hãy tải bản mới từ GitHub.",
                "The app's folder is not writable. Get the new version from GitHub.",
            ),
            Self::Install(_) => tr(
                language,
                "Không cài được bản mới. Bản hiện tại vẫn được giữ nguyên.",
                "The update could not be installed. The current version is unchanged.",
            ),
            Self::Restart(_) => tr(
                language,
                "Bản mới không khởi động được. Đã khôi phục bản hiện tại.",
                "The new version did not start. The current version was restored.",
            ),
            Self::Broken(detail) => {
                return format!(
                    "{} {detail}",
                    tr(
                        language,
                        "Không khôi phục được tệp cũ. Hãy đổi tên lại:",
                        "The old file could not be restored. Rename it back:",
                    )
                )
            }
        }
        .into()
    }
}

impl fmt::Display for UpdateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (text, detail) = match self {
            Self::Network(detail)
            | Self::BadRelease(detail)
            | Self::BadPackage(detail)
            | Self::NotWritable(detail)
            | Self::Install(detail)
            | Self::Restart(detail) => (self.text("en"), detail.as_str()),
            _ => (self.text("en"), ""),
        };
        write!(formatter, "{text}")?;
        if !detail.is_empty() {
            write!(formatter, " ({detail})")?;
        }
        Ok(())
    }
}

type Result<T> = std::result::Result<T, UpdateError>;

#[derive(Debug, Deserialize)]
struct ReleaseJson {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<AssetJson>,
}

#[derive(Debug, Deserialize)]
struct AssetJson {
    name: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
    browser_download_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Asset {
    name: String,
    url: String,
    size: u64,
    digest: Option<Hash>,
}

/// A newer release. Without a package or checksum it can only be viewed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub version: Version,
    page: String,
    package: Option<Asset>,
    checksum: Option<Asset>,
}

fn package_name(version: Version) -> String {
    format!("WeatherWidget-v{version}-windows.zip")
}

/// The release GitHub calls the latest, if it is newer than `current`.
fn parse_release(json: &str, current: Version) -> Result<Option<Update>> {
    let release: ReleaseJson =
        serde_json::from_str(json).map_err(|error| UpdateError::BadRelease(error.to_string()))?;
    if release.draft || release.prerelease {
        return Ok(None);
    }
    let tag = release.tag_name;
    let Some(version) = Version::parse(&tag) else {
        return Err(UpdateError::BadRelease(format!("tag '{tag}'")));
    };
    if version <= current {
        return Ok(None);
    }
    // By exact name, and only from the download address of this very tag.
    let find = |name: String| -> Result<Option<Asset>> {
        let Some(asset) = release.assets.iter().find(|asset| asset.name == name) else {
            return Ok(None);
        };
        if asset.browser_download_url != format!("{DOWNLOADS}{tag}/{name}") {
            return Err(UpdateError::BadRelease(format!(
                "unexpected address of {name}: {}",
                asset.browser_download_url
            )));
        }
        let digest = match asset
            .digest
            .as_deref()
            .and_then(|text| text.strip_prefix("sha256:"))
        {
            Some(hex) => Some(
                parse_hash(hex)
                    .ok_or_else(|| UpdateError::BadRelease(format!("digest of {name}")))?,
            ),
            None => None,
        };
        Ok(Some(Asset {
            name,
            url: asset.browser_download_url.clone(),
            size: asset.size,
            digest,
        }))
    };
    let package = package_name(version);
    Ok(Some(Update {
        version,
        page: format!("{RELEASE_PAGES}/tag/{tag}"),
        checksum: find(format!("{package}.sha256"))?,
        package: find(package)?,
    }))
}

fn parse_hash(hex: &str) -> Option<Hash> {
    if hex.len() != 64 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut hash = [0; 32];
    for (index, slot) in hash.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(hash)
}

/// Checksum of `file` in the format of `sha256sum` (`<hash>  <name>`), or a
/// file with nothing but one hash.
fn parse_checksum(text: &str, file: &str) -> Option<Hash> {
    let lines: Vec<&str> = text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if let [hash] = lines[..] {
        if !hash.contains(char::is_whitespace) {
            return parse_hash(hash);
        }
    }
    let mut found = lines.iter().filter_map(|line| {
        let (hash, name) = line.split_once(char::is_whitespace)?;
        let name = name.trim_start();
        (name.strip_prefix('*').unwrap_or(name) == file).then(|| parse_hash(hash))
    });
    let hash = found.next()??;
    // Two entries for the same file: which one is right is anyone's guess.
    found.next().is_none().then_some(hash)
}

fn sha256(bytes: &[u8]) -> Hash {
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    let mut hash = [0; 32];
    hash.copy_from_slice(digest.as_ref());
    hash
}

/// The published checksum decides; GitHub's own digest must agree with it.
fn verify_package(bytes: &[u8], published: &Hash, digest: Option<&Hash>) -> Result<()> {
    let actual = sha256(bytes);
    if actual != *published || digest.is_some_and(|digest| *digest != actual) {
        return Err(UpdateError::WrongChecksum);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Package
// ---------------------------------------------------------------------------

struct ZipEntry {
    name: String,
    method: u16,
    crc: u32,
    packed: usize,
    size: u64,
    offset: usize,
    link: bool,
}

fn le16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(at..at.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn le32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

/// Read the list of files at the end of a ZIP, and where that list starts.
/// Read here instead of with a crate that hides what is to be refused, such
/// as two files with the same name.
fn zip_entries(zip: &[u8]) -> Option<(Vec<ZipEntry>, usize)> {
    const END: usize = 22;
    let last = zip.len().checked_sub(END)?;
    let end = (last.saturating_sub(0xFFFF)..=last).rev().find(|&at| {
        zip[at..].starts_with(b"PK\x05\x06")
            && le16(zip, at + 20).is_some_and(|comment| at + END + comment as usize == zip.len())
    })?;
    let count = le16(zip, end + 10)? as usize;
    let size = le32(zip, end + 12)? as usize;
    let start = le32(zip, end + 16)? as usize;
    // One disk, and not ZIP64 (whose values do not fit this check either).
    if le32(zip, end + 4)? != 0
        || le16(zip, end + 8)? as usize != count
        || count > MAX_ENTRIES
        || start.checked_add(size)? != end
    {
        return None;
    }
    let mut entries = Vec::with_capacity(count);
    let mut at = start;
    for _ in 0..count {
        if !zip.get(at..end)?.starts_with(b"PK\x01\x02") {
            return None;
        }
        let made_by_unix = zip.get(at + 5)? == &3;
        let flags = le16(zip, at + 8)?;
        let name_size = le16(zip, at + 28)? as usize;
        let name = zip.get(at + 46..at + 46 + name_size)?;
        let next =
            at + 46 + name_size + le16(zip, at + 30)? as usize + le16(zip, at + 32)? as usize;
        // Encrypted.
        if flags & 1 != 0 {
            return None;
        }
        entries.push(ZipEntry {
            name: std::str::from_utf8(name).ok()?.to_owned(),
            method: le16(zip, at + 10)?,
            crc: le32(zip, at + 16)?,
            packed: le32(zip, at + 20)? as usize,
            size: le32(zip, at + 24)? as u64,
            offset: le32(zip, at + 42)? as usize,
            link: made_by_unix && (le32(zip, at + 38)? >> 28) == 0xA,
        });
        at = next;
    }
    (at == end).then_some((entries, start))
}

/// Refuse a package with any name that could leave the folder or be taken
/// for the executable, even though only one file is extracted.
fn check_entry_names(entries: &[ZipEntry]) -> std::result::Result<(), String> {
    let mut seen = HashSet::new();
    for entry in entries {
        let name = entry.name.replace('\\', "/").to_lowercase();
        let file = name.strip_suffix('/').unwrap_or(&name);
        let unsafe_part = |part: &str| part.is_empty() || part == "." || part == "..";
        if name.contains(|ch: char| ch == ':' || ch.is_control())
            || file.split('/').any(unsafe_part)
        {
            return Err(format!("unsafe path {:?}", entry.name));
        }
        if file.contains('/') && file.ends_with(".exe") {
            return Err(format!("executable in a folder {:?}", entry.name));
        }
        if !seen.insert(file.to_owned()) {
            return Err(format!("duplicate file {:?}", entry.name));
        }
    }
    Ok(())
}

/// Take the executable out of a verified package, in memory.
fn extract_exe(zip: &[u8]) -> Result<Vec<u8>> {
    let bad = |detail: &str| UpdateError::BadPackage(detail.to_owned());
    let (entries, list) = zip_entries(zip).ok_or_else(|| bad("not a readable ZIP"))?;
    check_entry_names(&entries).map_err(UpdateError::BadPackage)?;
    let entry = entries
        .iter()
        .find(|entry| entry.name == PACKAGE_EXE)
        .ok_or_else(|| bad("weather_widget.exe is missing"))?;
    if entry.link || entry.size == 0 || entry.size > MAX_EXE {
        return Err(bad("size or kind of weather_widget.exe"));
    }
    let data = || {
        let at = entry.offset;
        let name_size = le16(zip, at.checked_add(26)?)? as usize;
        let start = at + 30 + name_size + le16(zip, at + 28)? as usize;
        let same = zip.get(at..)?.starts_with(b"PK\x03\x04")
            && zip.get(at + 30..at + 30 + name_size)? == PACKAGE_EXE.as_bytes();
        let end = start.checked_add(entry.packed)?;
        (same && end <= list).then(|| &zip[start..end])
    };
    let data = data().ok_or_else(|| bad("entry of weather_widget.exe"))?;
    let mut exe = Vec::new();
    // One byte more than announced is enough to notice a lie.
    let read = match entry.method {
        0 => data.take(entry.size + 1).read_to_end(&mut exe),
        8 => flate2::read::DeflateDecoder::new(data)
            .take(entry.size + 1)
            .read_to_end(&mut exe),
        _ => return Err(bad("compression method")),
    };
    read.map_err(|error| UpdateError::BadPackage(error.to_string()))?;
    let mut crc = flate2::Crc::new();
    crc.update(&exe);
    if exe.len() as u64 != entry.size || crc.sum() != entry.crc {
        return Err(bad("damaged weather_widget.exe"));
    }
    Ok(exe)
}

/// A Windows program for this processor.
fn is_windows_program(exe: &[u8]) -> bool {
    let machine = if cfg!(target_arch = "aarch64") {
        0xAA64
    } else if cfg!(target_arch = "x86") {
        0x014C
    } else {
        0x8664
    };
    let header = le32(exe, 0x3C).map_or(usize::MAX, |at| at as usize);
    exe.starts_with(b"MZ")
        && exe
            .get(header..)
            .is_some_and(|rest| rest.starts_with(b"PE\0\0"))
        && le16(exe, header.saturating_add(4)) == Some(machine)
}

fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    text.encode_wide().chain([0]).collect()
}

/// Version in the file's resources, written by build.rs from Cargo.toml.
fn file_version(path: &Path) -> Option<Version> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO,
    };

    let path = wide(path.as_os_str());
    unsafe {
        let size = GetFileVersionInfoSizeW(path.as_ptr(), std::ptr::null_mut());
        if size == 0 {
            return None;
        }
        // u32 for the alignment of the structure read from it.
        let mut data = vec![0u32; (size as usize).div_ceil(4)];
        let mut info: *mut VS_FIXEDFILEINFO = std::ptr::null_mut();
        let mut length = 0u32;
        let found = GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) != 0
            && VerQueryValueW(
                data.as_ptr().cast(),
                [b'\\' as u16, 0].as_ptr(),
                (&mut info as *mut *mut VS_FIXEDFILEINFO).cast(),
                &mut length,
            ) != 0;
        if !found || info.is_null() || (length as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        let info = &*info;
        Some(Version(
            info.dwFileVersionMS >> 16,
            info.dwFileVersionMS & 0xFFFF,
            info.dwFileVersionLS >> 16,
        ))
    }
}

// ---------------------------------------------------------------------------
// Network
// ---------------------------------------------------------------------------

/// GitHub answers a download with a redirect to its own file servers.
fn trusted_redirect(url: &reqwest::Url) -> bool {
    url.scheme() == "https"
        && url
            .host_str()
            .is_some_and(|host| host == "github.com" || host.ends_with(".githubusercontent.com"))
}

fn client() -> Result<reqwest::blocking::Client> {
    reqwest::blocking::Client::builder()
        .https_only(true)
        .timeout(NETWORK_TIMEOUT)
        .user_agent(concat!("WeatherWidget/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() > 5 {
                attempt.error("too many redirects")
            } else if trusted_redirect(attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("redirect to another host")
            }
        }))
        .build()
        .map_err(network)
}

fn network(error: reqwest::Error) -> UpdateError {
    UpdateError::Network(format!("{:#}", anyhow::Error::from(error)))
}

/// Read a response of at most `limit` bytes.
fn read_response(
    mut response: reqwest::blocking::Response,
    limit: u64,
    progress: Option<&Progress>,
) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        if progress.is_some_and(|progress| progress.cancelled.load(Ordering::SeqCst)) {
            return Err(UpdateError::Cancelled);
        }
        let count = response
            .read(&mut buffer)
            .map_err(|error| UpdateError::Network(error.to_string()))?;
        if count == 0 {
            return Ok(bytes);
        }
        bytes.extend_from_slice(&buffer[..count]);
        if bytes.len() as u64 > limit {
            return Err(UpdateError::Network("response is too large".into()));
        }
        if let Some(progress) = progress {
            progress.done.store(bytes.len() as u64, Ordering::SeqCst);
        }
    }
}

fn get(
    client: &reqwest::blocking::Client,
    url: &str,
    accept: &str,
) -> Result<reqwest::blocking::Response> {
    client
        .get(url)
        .header("Accept", accept)
        .send()
        .and_then(|response| response.error_for_status())
        .map_err(network)
}

/// Ask GitHub for a release newer than this one.
pub fn check() -> Result<Option<Update>> {
    let response = get(
        &client()?,
        LATEST_RELEASE_API,
        "application/vnd.github+json",
    )?;
    let json = read_response(response, 4 * 1024 * 1024, None)?;
    parse_release(&String::from_utf8_lossy(&json), Version::current())
}

#[derive(Debug, Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub verifying: AtomicBool,
    cancelled: AtomicBool,
}

/// A verified new executable, not installed yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Staged {
    pub version: Version,
    folder: PathBuf,
    exe: PathBuf,
    hash: Hash,
}

/// Download and verify `update` into a new folder below `updates`. `target`
/// is the running executable; its folder is tested before anything is
/// downloaded.
pub fn download(
    update: &Update,
    updates: &Path,
    target: &Path,
    progress: &Progress,
) -> Result<Staged> {
    static DOWNLOADS_STARTED: AtomicU64 = AtomicU64::new(0);

    let package = update.package.as_ref().ok_or(UpdateError::NoPackage)?;
    let checksum = update.checksum.as_ref().ok_or(UpdateError::NoChecksum)?;
    if package.size > MAX_PACKAGE {
        return Err(UpdateError::BadPackage(format!("{} bytes", package.size)));
    }
    check_writable(target)?;
    remove_downloads(updates);
    let folder = updates.join(format!(
        "{DOWNLOAD_FOLDER}{}-{}-{}",
        update.version,
        std::process::id(),
        DOWNLOADS_STARTED.fetch_add(1, Ordering::SeqCst)
    ));
    let result = download_into(&folder, update.version, package, checksum, progress);
    if result.is_err() {
        let _ = fs::remove_dir_all(&folder);
    }
    result
}

fn download_into(
    folder: &Path,
    version: Version,
    package: &Asset,
    checksum: &Asset,
    progress: &Progress,
) -> Result<Staged> {
    let files = |error: std::io::Error| UpdateError::Install(format!("staging: {error}"));
    progress.total.store(package.size, Ordering::SeqCst);
    fs::create_dir_all(folder).map_err(files)?;
    let client = client()?;
    let binary = "application/octet-stream";
    let text = read_response(get(&client, &checksum.url, binary)?, 64 * 1024, None)?;
    let published = parse_checksum(&String::from_utf8_lossy(&text), &package.name)
        .ok_or(UpdateError::NoChecksum)?;
    let bytes = read_response(
        get(&client, &package.url, binary)?,
        MAX_PACKAGE,
        Some(progress),
    )?;

    // The very bytes that were verified are the ones extracted.
    progress.verifying.store(true, Ordering::SeqCst);
    verify_package(&bytes, &published, package.digest.as_ref())?;
    let exe_bytes = extract_exe(&bytes)?;
    if !is_windows_program(&exe_bytes) {
        return Err(UpdateError::BadPackage("not a program for this PC".into()));
    }
    let exe = folder.join(PACKAGE_EXE);
    fs::write(&exe, &exe_bytes).map_err(files)?;
    // A package with an old executable would be offered again forever.
    let found = file_version(&exe);
    if found != Some(version) {
        return Err(UpdateError::BadPackage(format!(
            "executable has version {found:?} instead of {version}"
        )));
    }
    if progress.cancelled.load(Ordering::SeqCst) {
        return Err(UpdateError::Cancelled);
    }
    Ok(Staged {
        version,
        folder: folder.to_owned(),
        exe,
        hash: sha256(&exe_bytes),
    })
}

/// Drop downloads that were cancelled, given up or never installed.
fn remove_downloads(updates: &Path) -> bool {
    let mut clean = true;
    for entry in fs::read_dir(updates).into_iter().flatten().flatten() {
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with(DOWNLOAD_FOLDER)
        {
            clean &= fs::remove_dir_all(entry.path()).is_ok();
        }
    }
    clean
}

pub fn discard(staged: &Staged) {
    let _ = fs::remove_dir_all(&staged.folder);
}

// ---------------------------------------------------------------------------
// Installing
// ---------------------------------------------------------------------------

/// `weather_widget.exe` -> `weather_widget.exe<suffix>` in the same folder.
fn beside(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = exe.file_name().unwrap_or_default().to_owned();
    name.push(suffix);
    exe.with_file_name(name)
}

fn check_writable(exe: &Path) -> Result<()> {
    let probe = beside(exe, &format!(".new-test-{}", std::process::id()));
    fs::write(&probe, b"")
        .and_then(|()| fs::remove_file(&probe))
        .map_err(|error| UpdateError::NotWritable(format!("{}: {error}", probe.display())))
}

/// Put `incoming` in the place of `exe`, which Windows allows to be renamed
/// while it runs. The old file stays as `backup`, or returns if this fails.
fn swap(exe: &Path, incoming: &Path, backup: &Path) -> Result<()> {
    fs::rename(exe, backup).map_err(|error| UpdateError::Install(format!("backup: {error}")))?;
    fs::rename(incoming, exe).map_err(|error| match fs::rename(backup, exe) {
        Ok(()) => UpdateError::Install(format!("replace: {error}")),
        Err(_) => UpdateError::Broken(backup.display().to_string()),
    })
}

/// Undo `swap`. The new file may still be in use for a moment, so it is
/// renamed out of the way before it is deleted.
fn swap_back(exe: &Path, rejected: &Path, backup: &Path) -> Result<()> {
    let broken = |_| UpdateError::Broken(backup.display().to_string());
    if exe.exists() {
        fs::rename(exe, rejected).map_err(broken)?;
    }
    fs::rename(backup, exe).map_err(broken)?;
    let _ = fs::remove_file(rejected);
    Ok(())
}

/// What the new version has to tidy up once it runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Pending {
    from: String,
    to: String,
    exe: PathBuf,
}

/// Replace the running executable and start the new one. Returns once the
/// new process runs and waits for this one to exit; after any error this
/// process continues with the old executable in place.
pub fn install_and_start(staged: &Staged, exe: &Path, updates: &Path) -> Result<()> {
    install_with(staged, exe, updates, start_new_version)
}

fn install_with(
    staged: &Staged,
    exe: &Path,
    updates: &Path,
    start: impl FnOnce(&Path) -> std::result::Result<(), String>,
) -> Result<()> {
    let install = |error: std::io::Error| UpdateError::Install(error.to_string());
    check_writable(exe)?;
    // It may have waited here for hours.
    let bytes = fs::read(&staged.exe).map_err(install)?;
    if sha256(&bytes) != staged.hash {
        return Err(UpdateError::WrongChecksum);
    }
    let incoming = beside(exe, &format!(".new-{}", staged.version));
    let copied = fs::File::create(&incoming).and_then(|mut file| {
        file.write_all(&bytes)?;
        file.sync_all()
    });
    if let Err(error) = copied {
        let _ = fs::remove_file(&incoming);
        return Err(install(error));
    }
    let pending = Pending {
        from: CURRENT_VERSION.into(),
        to: staged.version.to_string(),
        exe: exe.to_owned(),
    };
    let record = updates.join(PENDING_FILE);
    let backup = (0..100)
        .map(|index| match index {
            0 => beside(exe, &format!(".old-{CURRENT_VERSION}")),
            _ => beside(exe, &format!(".old-{CURRENT_VERSION}-{index}")),
        })
        .find(|path| !path.exists());
    let swapped = match (backup, serde_json::to_string_pretty(&pending)) {
        (Some(backup), Ok(text)) => fs::write(&record, text)
            .map_err(install)
            .and_then(|()| swap(exe, &incoming, &backup))
            .map(|()| backup),
        _ => Err(UpdateError::Install("no name for the backup".into())),
    };
    let undo = |error| {
        let _ = fs::remove_file(&incoming);
        let _ = fs::remove_file(&record);
        Err(error)
    };
    let backup = match swapped {
        Ok(backup) => backup,
        Err(error) => return undo(error),
    };
    if let Err(detail) = start(exe) {
        return undo(match swap_back(exe, &incoming, &backup) {
            Ok(()) => UpdateError::Restart(detail),
            Err(error) => error,
        });
    }
    Ok(())
}

fn handoff_event(pid: u32) -> Vec<u16> {
    wide(format!("Local\\WeatherWidget.UpdateHandoff.{pid}").as_ref())
}

/// Start the new version and wait until it says that it runs. It then waits
/// for this process to exit before it takes over the single-instance lock.
fn start_new_version(exe: &Path) -> std::result::Result<(), String> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, WAIT_OBJECT_0},
        System::Threading::{CreateEventW, WaitForSingleObject},
    };

    let pid = std::process::id();
    let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, handoff_event(pid).as_ptr()) };
    if event.is_null() {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let wait = || {
        let mut command = std::process::Command::new(exe);
        command
            .arg(format!("{HANDOFF_ARGUMENT}{pid}"))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if let Some(folder) = exe.parent() {
            command.current_dir(folder);
        }
        let mut child = command.spawn().map_err(|error| error.to_string())?;
        let started = Instant::now();
        while started.elapsed() < HANDOFF_TIMEOUT {
            if unsafe { WaitForSingleObject(event, 100) } == WAIT_OBJECT_0 {
                return Ok(());
            }
            if let Ok(Some(status)) = child.try_wait() {
                return Err(format!("new version ended at once: {status}"));
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        Err("new version did not answer".into())
    };
    let result = wait();
    unsafe {
        CloseHandle(event);
    }
    result
}

/// The process that started this one to replace it.
pub fn handoff_from(arguments: impl Iterator<Item = String>) -> Option<u32> {
    arguments
        .filter_map(|argument| argument.strip_prefix(HANDOFF_ARGUMENT)?.parse().ok())
        .next()
}

/// Tell the old version that this one runs, and wait for it to exit.
pub fn take_over(old_pid: u32) {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{
            OpenEventW, OpenProcess, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE,
            PROCESS_SYNCHRONIZE,
        },
    };

    unsafe {
        // Before the signal: afterwards the process may already be gone.
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, old_pid);
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, handoff_event(old_pid).as_ptr());
        if !event.is_null() {
            SetEvent(event);
            CloseHandle(event);
        }
        if !process.is_null() {
            WaitForSingleObject(process, HANDOFF_TIMEOUT.as_millis() as u32);
            CloseHandle(process);
        }
    }
}

/// Whether `name` is a leftover that an update made of `exe_name`.
fn is_leftover(name: &str, exe_name: &str) -> bool {
    let Some(rest) = name.strip_prefix(exe_name) else {
        return false;
    };
    let Some(version) = rest
        .strip_prefix(".old-")
        .or_else(|| rest.strip_prefix(".new-"))
    else {
        return false;
    };
    let (version, index) = version.split_once('-').unwrap_or((version, "1"));
    Version::parse(version).is_some() && index.parse::<u32>().is_ok()
}

/// Called when this version runs. Deletes the backup and the download of the
/// update that led to it. Returns what to log; after a failure the record
/// stays, so the next start tries again.
pub fn finish_update(updates: &Path, exe: &Path, running: Version) -> Option<String> {
    let record = updates.join(PENDING_FILE);
    let text = fs::read_to_string(&record).ok()?;
    let Ok(pending) = serde_json::from_str::<Pending>(&text) else {
        return Some("update: unreadable record; keeping all files".into());
    };
    let same_file =
        pending.exe.to_string_lossy().to_lowercase() == exe.to_string_lossy().to_lowercase();
    if !same_file || Version::parse(&pending.to).is_none_or(|version| running < version) {
        return Some(format!(
            "update: {running} is running, not the updated {}; keeping the backup",
            pending.to
        ));
    }
    let exe_name = exe.file_name()?.to_string_lossy().into_owned();
    let mut failed = Vec::new();
    for entry in fs::read_dir(exe.parent()?).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_leftover(&name, &exe_name) {
            if let Err(error) = fs::remove_file(entry.path()) {
                failed.push(format!("{name}: {error}"));
            }
        }
    }
    if !remove_downloads(updates) {
        failed.push("staged files".into());
    }
    if failed.is_empty() {
        if let Err(error) = fs::remove_file(&record) {
            failed.push(format!("{PENDING_FILE}: {error}"));
        }
    }
    Some(if failed.is_empty() {
        format!(
            "update: now running {running}, updated from {}",
            pending.from
        )
    } else {
        format!(
            "update: now running {running}; cleanup will be tried again: {}",
            failed.join("; ")
        )
    })
}

/// Open a release page in the browser.
pub fn open_page(page: &str) {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    let page = wide(page.as_ref());
    // The browser may take its time to answer.
    std::thread::spawn(move || unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            wide("open".as_ref()).as_ptr(),
            page.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    });
}

// ---------------------------------------------------------------------------
// State shown by the windows
// ---------------------------------------------------------------------------

/// A button of the update area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateAction {
    Check,
    Install,
    Cancel,
    Restart,
    Later,
    ViewRelease,
}

impl UpdateAction {
    pub fn label(self, language: &str) -> &'static str {
        match self {
            Self::Check => tr(language, "Kiểm tra cập nhật", "Check for updates"),
            Self::Install => tr(language, "Cập nhật ngay", "Update now"),
            Self::Cancel => tr(language, "Hủy", "Cancel"),
            Self::Restart => tr(language, "Khởi động lại", "Restart now"),
            Self::Later => tr(language, "Để sau", "Later"),
            Self::ViewRelease => tr(language, "Xem bản phát hành", "View release"),
        }
    }
}

#[derive(Debug, Default)]
pub enum Phase {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading(Arc<Progress>),
    /// Verified; replaces the running version when the user restarts.
    Ready(Staged),
    Restarting,
    Failed(UpdateError),
}

#[derive(Debug, Default)]
pub struct Updater {
    phase: Phase,
    changed: Option<Instant>,
    offer: Option<Update>,
    /// The user does not want to be reminded of this version for now.
    later: Option<Version>,
    /// Results of an older request are dropped.
    generation: u64,
    /// An automatic check runs: nothing shows it, nor its failure.
    quiet_check: bool,
    last_auto_check: Option<Instant>,
}

impl Updater {
    fn set(&mut self, phase: Phase) {
        self.phase = phase;
        self.changed = Some(Instant::now());
    }

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    /// The buttons just changed: a second click of a double-click would hit
    /// one the user has not seen yet.
    pub fn settling(&self) -> bool {
        self.changed
            .is_some_and(|at| at.elapsed() < Duration::from_millis(500))
    }

    /// Whether the automatic check should run: once shortly after the start,
    /// when the network works or after five minutes anyway, then daily.
    pub fn auto_check_due(&self, now: Instant, uptime: Duration, online: bool) -> bool {
        match self.last_auto_check {
            Some(last) => now.saturating_duration_since(last) >= AUTO_CHECK_INTERVAL,
            None => {
                uptime >= Duration::from_secs(20) && online || uptime >= Duration::from_secs(300)
            }
        }
    }

    /// Returns the number of the request to start, if one is needed.
    pub fn begin_check(&mut self, manual: bool) -> Option<u64> {
        if !manual {
            self.last_auto_check = Some(Instant::now());
        }
        if matches!(
            self.phase,
            Phase::Checking | Phase::Downloading(_) | Phase::Ready(_) | Phase::Restarting
        ) {
            return None;
        }
        if manual {
            self.set(Phase::Checking);
            if std::mem::take(&mut self.quiet_check) {
                // The running automatic check answers the user now.
                return None;
            }
        } else {
            if self.quiet_check {
                return None;
            }
            self.quiet_check = true;
        }
        self.generation += 1;
        Some(self.generation)
    }

    pub fn checked(&mut self, generation: u64, result: Result<Option<Update>>) {
        if generation != self.generation {
            return;
        }
        let quiet = std::mem::take(&mut self.quiet_check);
        match result {
            Ok(Some(update)) => {
                if !quiet {
                    self.later = None;
                }
                self.offer = Some(update);
                self.set(Phase::Available);
            }
            Ok(None) => {
                self.offer = None;
                self.set(Phase::UpToDate);
            }
            Err(_) if quiet => {}
            Err(error) => {
                // "Try again" repeats the check.
                self.offer = None;
                self.set(Phase::Failed(error));
            }
        }
    }

    pub fn begin_download(&mut self) -> Option<(u64, Update, Arc<Progress>)> {
        if !matches!(self.phase, Phase::Available | Phase::Failed(_)) {
            return None;
        }
        let update = self.offer.clone()?;
        let progress = Arc::new(Progress::default());
        self.quiet_check = false;
        self.generation += 1;
        self.set(Phase::Downloading(Arc::clone(&progress)));
        Some((self.generation, update, progress))
    }

    pub fn cancel(&mut self) {
        if let Phase::Downloading(progress) = &self.phase {
            progress.cancelled.store(true, Ordering::SeqCst);
            self.generation += 1;
            self.set(Phase::Available);
        }
    }

    pub fn downloaded(&mut self, generation: u64, result: Result<Staged>) {
        if generation != self.generation {
            if let Ok(staged) = result {
                discard(&staged);
            }
            return;
        }
        self.set(match result {
            Ok(staged) => Phase::Ready(staged),
            Err(error) => Phase::Failed(error),
        });
    }

    pub fn begin_restart(&mut self) -> Option<Staged> {
        let Phase::Ready(staged) = &self.phase else {
            return None;
        };
        let staged = staged.clone();
        self.set(Phase::Restarting);
        Some(staged)
    }

    pub fn restart_failed(&mut self, error: UpdateError) {
        self.set(Phase::Failed(error));
    }

    pub fn remind_later(&mut self) {
        self.later = self.offer.as_ref().map(|update| update.version);
    }

    /// Version waiting for a decision, and whether it is already downloaded.
    pub fn waiting(&self) -> Option<(Version, bool)> {
        let ready = match self.phase {
            Phase::Available => false,
            Phase::Ready(_) => true,
            _ => return None,
        };
        self.offer.as_ref().map(|update| (update.version, ready))
    }

    /// Like `waiting`, unless the user chose to be left alone about it.
    pub fn reminder(&self) -> Option<(Version, bool)> {
        self.waiting()
            .filter(|(version, _)| self.later != Some(*version))
    }

    pub fn release_page(&self) -> &str {
        self.offer
            .as_ref()
            .map_or(RELEASE_PAGES, |update| update.page.as_str())
    }

    pub fn actions(&self) -> &'static [UpdateAction] {
        use UpdateAction::*;
        match &self.phase {
            Phase::Idle | Phase::UpToDate => &[Check],
            Phase::Checking | Phase::Restarting => &[],
            Phase::Available => &[Install, Later, ViewRelease],
            Phase::Downloading(_) => &[Cancel],
            Phase::Ready(_) => &[Restart, Later],
            Phase::Failed(_) if self.offer.is_some() => &[Install, ViewRelease],
            Phase::Failed(_) => &[Check, ViewRelease],
        }
    }

    pub fn status(&self, language: &str) -> String {
        let version = self
            .offer
            .as_ref()
            .map(|update| update.version.to_string())
            .unwrap_or_default();
        match &self.phase {
            Phase::Idle => String::new(),
            Phase::Checking => tr(
                language,
                "Đang kiểm tra cập nhật...",
                "Checking for updates...",
            )
            .into(),
            Phase::UpToDate => tr(
                language,
                "Bạn đang dùng phiên bản mới nhất.",
                "You are using the latest version.",
            )
            .into(),
            Phase::Available => {
                format!(
                    "{} {version}.",
                    tr(language, "Đã có phiên bản", "New version available:")
                )
            }
            Phase::Downloading(progress) if progress.verifying.load(Ordering::SeqCst) => tr(
                language,
                "Đang kiểm tra tệp tải về...",
                "Verifying the download...",
            )
            .into(),
            Phase::Downloading(progress) => {
                let megabytes =
                    |bytes: &AtomicU64| bytes.load(Ordering::SeqCst) as f64 / 1024.0 / 1024.0;
                format!(
                    "{} {version}: {:.1} / {:.1} MB",
                    tr(language, "Đang tải", "Downloading"),
                    megabytes(&progress.done),
                    megabytes(&progress.total)
                )
            }
            Phase::Ready(_) => format!(
                "{} {version} {}",
                tr(language, "Bản", "Version"),
                tr(
                    language,
                    "đã sẵn sàng. Khởi động lại ứng dụng để cập nhật.",
                    "is ready. Restart the app to update."
                )
            ),
            Phase::Restarting => tr(
                language,
                "Đang cài đặt và khởi động lại...",
                "Installing and restarting...",
            )
            .into(),
            Phase::Failed(error) => error.text(language),
        }
    }

    /// Share of the download, while there is one.
    pub fn download_share(&self) -> Option<f32> {
        let Phase::Downloading(progress) = &self.phase else {
            return None;
        };
        let total = progress.total.load(Ordering::SeqCst).max(1);
        Some((progress.done.load(Ordering::SeqCst) as f32 / total as f32).clamp(0.0, 1.0))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        assert_eq!(Version::parse("v0.1.2"), Some(Version(0, 1, 2)));
        assert_eq!(Version::parse("0.1.2"), Some(Version(0, 1, 2)));
        assert!(version("v0.1.10") > version("v0.1.9"));
        assert!(version("v0.10.0") > version("v0.9.9"));
        assert!(version("v2.0.0") > version("v1.99.99"));
        assert_eq!(version("v1.2.3").to_string(), "1.2.3");
        for text in [
            "",
            "v",
            "1.2",
            "1.2.3.4",
            "v1.2.3-beta",
            "1.2.3+4",
            "vv1.2.3",
            "V1.2.3",
            "1.02.3",
            "1..3",
            " 1.2.3",
            "+1.2.3",
            "1.2.99999999999",
            "latest",
        ] {
            assert_eq!(Version::parse(text), None, "{text:?}");
        }
        assert!(Version::current() > Version(0, 0, 0));
    }

    const HEX: &str = "3f676ef3454d44543649b1a4129d9baa567f9e4ac250a3518afdaa1e5c3490d8";

    /// A release like the ones GitHub returns.
    fn release(tag: &str, assets: &[&str]) -> serde_json::Value {
        let assets: Vec<_> = assets
            .iter()
            .map(|name| {
                serde_json::json!({
                    "name": name,
                    "size": 6_645_955,
                    "digest": format!("sha256:{HEX}"),
                    "state": "uploaded",
                    "browser_download_url": format!("{DOWNLOADS}{tag}/{name}"),
                })
            })
            .collect();
        serde_json::json!({
            "tag_name": tag, "name": "WeatherWidget", "draft": false, "prerelease": false,
            "html_url": "https://example.com/", "assets": assets, "body": "text",
        })
    }

    fn parse(json: &serde_json::Value) -> Result<Option<Update>> {
        parse_release(&json.to_string(), version("0.1.9"))
    }

    #[test]
    fn only_a_newer_full_release_is_offered() {
        let zip = "WeatherWidget-v0.1.10-windows.zip";
        let sum = "WeatherWidget-v0.1.10-windows.zip.sha256";
        let mut json = release("v0.1.10", &["Source.zip", sum, zip]);
        let update = parse(&json).unwrap().unwrap();
        assert_eq!(update.version, version("0.1.10"));
        assert_eq!(update.package.as_ref().unwrap().name, zip);
        assert_eq!(update.package.as_ref().unwrap().digest, parse_hash(HEX));
        assert_eq!(update.checksum.as_ref().unwrap().name, sum);
        // The page is built here, not taken from the answer.
        assert_eq!(update.page, format!("{RELEASE_PAGES}/tag/v0.1.10"));

        for flag in ["draft", "prerelease"] {
            json[flag] = true.into();
            assert_eq!(parse(&json), Ok(None), "{flag}");
            json[flag] = false.into();
        }
        for tag in ["v0.1.9", "v0.1.8", "v0.0.99"] {
            assert_eq!(parse(&release(tag, &[])), Ok(None), "{tag}");
        }
        for bad in ["nightly", "v0.2.0-rc1"] {
            assert!(matches!(
                parse(&release(bad, &[])),
                Err(UpdateError::BadRelease(_))
            ));
        }
        for text in ["", "[]", "{}", "<html>"] {
            let result = parse_release(text, version("0.1.9"));
            assert!(matches!(result, Err(UpdateError::BadRelease(_))), "{text}");
        }
    }

    #[test]
    fn only_the_exact_asset_of_this_tag_is_used() {
        for name in [
            "WeatherWidget-v0.1.10-windows.exe",
            "WeatherWidget-v0.1.9-windows.zip",
            "weatherwidget-v0.1.10-windows.zip",
            "WeatherWidget-v0.1.10-windows.zip.zip",
            "WeatherWidget-0.1.10-windows.zip",
        ] {
            let update = parse(&release("v0.1.10", &[name])).unwrap().unwrap();
            assert_eq!((update.package, update.checksum), (None, None), "{name}");
        }
        let name = "WeatherWidget-v0.1.10-windows.zip";
        for url in [
            "https://evil.example/WeatherWidget-v0.1.10-windows.zip".to_owned(),
            format!("http://github.com/Nanichoke/WeatherWidget/releases/download/v0.1.10/{name}"),
            format!("https://github.com/Other/WeatherWidget/releases/download/v0.1.10/{name}"),
            format!("{DOWNLOADS}v0.1.8/{name}"),
        ] {
            let mut json = release("v0.1.10", &[name]);
            json["assets"][0]["browser_download_url"] = url.into();
            assert!(matches!(parse(&json), Err(UpdateError::BadRelease(_))));
        }
        // No digest is fine, a broken one is not.
        let mut json = release("v0.1.10", &[name]);
        json["assets"][0]["digest"] = serde_json::Value::Null;
        assert_eq!(parse(&json).unwrap().unwrap().package.unwrap().digest, None);
        json["assets"][0]["digest"] = "sha256:123".into();
        assert!(parse(&json).is_err());
    }

    #[test]
    fn redirects_stay_with_github() {
        for (url, trusted) in [
            ("https://release-assets.githubusercontent.com/a?b", true),
            ("https://objects.githubusercontent.com/a", true),
            ("https://github.com/a", true),
            ("http://github.com/a", false),
            ("https://github.com.evil.example/a", false),
            ("https://evilgithubusercontent.com/a", false),
            ("https://example.com/", false),
        ] {
            assert_eq!(
                trusted_redirect(&reqwest::Url::parse(url).unwrap()),
                trusted,
                "{url}"
            );
        }
    }

    #[test]
    fn checksum_files_are_read_strictly() {
        let name = "WeatherWidget-v0.1.10-windows.zip";
        let hash = parse_hash(HEX);
        assert!(hash.is_some());
        for text in [
            HEX.to_owned(),
            format!("{}\r\n", HEX.to_uppercase()),
            format!("\u{feff}{HEX}\n"),
            format!("{HEX}  {name}\n"),
            format!("{HEX} *{name}\r\n"),
            format!("{}  other.zip\n{HEX}  {name}\n", "0".repeat(64)),
        ] {
            assert_eq!(parse_checksum(&text, name), hash, "{text:?}");
        }
        for text in [
            String::new(),
            HEX[1..].to_owned(),
            format!("{HEX}0"),
            format!("g{}", &HEX[1..]),
            format!("{HEX}  other.zip"),
            format!("{HEX}\n{HEX}"),
            format!("{HEX}  {name}\n{}  {name}", "0".repeat(64)),
            "<html>Not Found</html>".to_owned(),
        ] {
            assert_eq!(parse_checksum(&text, name), None, "{text:?}");
        }
    }

    #[test]
    fn a_wrong_checksum_is_refused() {
        // Known value: SHA-256 of "abc".
        let abc = parse_hash("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let abc = abc.unwrap();
        assert_eq!(sha256(b"abc"), abc);
        assert_eq!(verify_package(b"abc", &abc, None), Ok(()));
        assert_eq!(verify_package(b"abc", &abc, Some(&abc)), Ok(()));
        let wrong = Err(UpdateError::WrongChecksum);
        assert_eq!(verify_package(b"abd", &abc, None), wrong);
        assert_eq!(verify_package(b"", &abc, None), wrong);
        // The published file alone is not enough if GitHub disagrees.
        assert_eq!(verify_package(b"abc", &abc, Some(&sha256(b"x"))), wrong);
    }

    /// Build a ZIP; `method` 0 or 8.
    fn zip(files: &[(&str, &[u8])], method: u16) -> Vec<u8> {
        let (mut out, mut list) = (Vec::new(), Vec::new());
        for (name, data) in files {
            let mut crc = flate2::Crc::new();
            crc.update(data);
            let packed = if method == 8 {
                let level = flate2::Compression::default();
                let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), level);
                encoder.write_all(data).unwrap();
                encoder.finish().unwrap()
            } else {
                data.to_vec()
            };
            let mut common = Vec::new();
            for value in [20, 0, method, 0, 0] {
                common.extend(u16::to_le_bytes(value));
            }
            for value in [crc.sum(), packed.len() as u32, data.len() as u32] {
                common.extend(value.to_le_bytes());
            }
            common.extend((name.len() as u16).to_le_bytes());
            common.extend([0, 0]);
            list.extend(b"PK\x01\x02\x14\x03");
            list.extend(&common);
            list.extend([0; 10]);
            list.extend((out.len() as u32).to_le_bytes());
            list.extend(name.as_bytes());
            out.extend(b"PK\x03\x04");
            out.extend(&common);
            out.extend(name.as_bytes());
            out.extend(packed);
        }
        let start = out.len() as u32;
        let count = (files.len() as u16).to_le_bytes();
        out.extend(&list);
        out.extend(b"PK\x05\x06\0\0\0\0");
        out.extend(count);
        out.extend(count);
        out.extend((list.len() as u32).to_le_bytes());
        out.extend(start.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    #[test]
    fn only_the_executable_in_the_root_is_extracted() {
        let exe = b"MZ program ".repeat(5_000);
        let files: &[(&str, &[u8])] = &[
            ("weather_widget.exe", &exe),
            ("README.md", b"text"),
            ("docs/", b""),
            ("docs/images/dark.png", b"png"),
            ("run.ps1", b"script"),
        ];
        for method in [0, 8] {
            assert_eq!(extract_exe(&zip(files, method)), Ok(exe.clone()));
        }
    }

    #[test]
    fn unsafe_packages_are_refused() {
        let exe: (&str, &[u8]) = ("weather_widget.exe", b"MZ");
        let refused = |files: &[(&str, &[u8])]| {
            matches!(extract_exe(&zip(files, 8)), Err(UpdateError::BadPackage(_)))
        };
        assert!(!refused(&[exe]));
        for name in [
            "../weather_widget.exe",
            "..\\evil.dll",
            "docs/../../evil.txt",
            "/etc/passwd",
            "\\\\server\\share",
            "C:\\Windows\\evil.dll",
            "C:evil.dll",
            "weather_widget.exe:stream",
            "docs//file",
            "./file",
            "",
            "bin/weather_widget.exe",
            "bin\\other.EXE",
            "weather_widget.exe",
            "Weather_Widget.exe",
            "weather_widget.exe/",
        ] {
            assert!(refused(&[exe, (name, b"x")]), "{name:?}");
            assert!(refused(&[(name, b"x"), exe]), "{name:?} first");
        }
        // Missing, only in a folder, empty.
        assert!(refused(&[("README.md", b"text")]));
        assert!(refused(&[("app/weather_widget.exe", b"MZ")]));
        assert!(refused(&[("weather_widget.exe", b"")]));
        assert!(refused(&[]));
    }

    #[test]
    fn damaged_or_lying_packages_are_refused() {
        let good = zip(&[("weather_widget.exe", &[7; 5_000])], 8);
        assert!(extract_exe(&good).is_ok());
        let list = good
            .windows(4)
            .position(|part| part == b"PK\x01\x02")
            .unwrap();
        let with_size = |size: u32| {
            let mut zip = good.clone();
            zip[list + 24..list + 28].copy_from_slice(&size.to_le_bytes());
            extract_exe(&zip)
        };
        // Announces less or more than it unpacks to, or far too much.
        for size in [1, 4_999, 5_001, MAX_EXE as u32 + 1, u32::MAX] {
            assert!(with_size(size).is_err(), "{size}");
        }
        assert!(with_size(5_000).is_ok());
        // Cut off anywhere, or any one byte changed: refused or unharmed,
        // and never a panic.
        for end in 0..good.len() {
            assert!(extract_exe(&good[..end]).is_err());
        }
        for index in 0..good.len() {
            let mut zip = good.clone();
            zip[index] ^= 0xFF;
            if let Ok(exe) = extract_exe(&zip) {
                assert_eq!(exe, [7; 5_000]);
            }
        }
    }

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!(
            "weather-widget-update-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("app")).unwrap();
        fs::create_dir_all(folder.join("updates")).unwrap();
        folder
    }

    fn staged(folder: &Path, bytes: &[u8]) -> Staged {
        let folder = folder.join("updates").join("download-9.9.9-1-0");
        fs::create_dir_all(&folder).unwrap();
        let exe = folder.join(PACKAGE_EXE);
        fs::write(&exe, bytes).unwrap();
        Staged {
            version: version("9.9.9"),
            folder,
            exe,
            hash: sha256(bytes),
        }
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn update_replaces_only_the_executable_and_tidies_up_later() {
        let root = folder("install");
        let (app, updates) = (root.join("app"), root.join("updates"));
        let exe = app.join(PACKAGE_EXE);
        fs::write(&exe, b"old").unwrap();
        for name in [
            "settings.toml",
            "weather_widget.exe.old-notes",
            "weather_widget.exe.bak",
        ] {
            fs::write(app.join(name), b"mine").unwrap();
        }
        let before = names(&app);
        let staged = staged(&root, b"new");
        install_with(&staged, &exe, &updates, |started| {
            assert_eq!(started, exe);
            assert_eq!(fs::read(started).unwrap(), b"new");
            Ok(())
        })
        .unwrap();
        let backup = beside(&exe, &format!(".old-{CURRENT_VERSION}"));
        assert_eq!(fs::read(&backup).unwrap(), b"old");
        assert_eq!(fs::read(&exe).unwrap(), b"new");

        // Another version or another copy of the app deletes nothing.
        let log = finish_update(&updates, &exe, version("9.9.8")).unwrap();
        assert!(log.contains("keeping the backup") && backup.exists());
        finish_update(&updates, &app.join("other.exe"), version("9.9.9")).unwrap();
        assert!(backup.exists() && staged.exe.exists());

        // The new version cannot delete the backup yet: tried again later.
        let busy = {
            use std::os::windows::fs::OpenOptionsExt;
            let mut options = fs::OpenOptions::new();
            options.read(true).share_mode(0).open(&backup).unwrap()
        };
        let log = finish_update(&updates, &exe, version("9.9.9")).unwrap();
        assert!(log.contains("tried again") && backup.exists());
        drop(busy);
        finish_update(&updates, &exe, version("9.9.9")).unwrap();
        assert_eq!(names(&app), before);
        assert!(names(&updates).is_empty());
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        assert_eq!(finish_update(&updates, &exe, version("9.9.9")), None);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_failed_update_leaves_the_old_executable() {
        let root = folder("rollback");
        let (app, updates) = (root.join("app"), root.join("updates"));
        let exe = app.join(PACKAGE_EXE);
        fs::write(&exe, b"old").unwrap();
        let unchanged = || {
            assert_eq!(names(&app), [PACKAGE_EXE]);
            assert_eq!(fs::read(&exe).unwrap(), b"old");
            assert!(!updates.join(PENDING_FILE).exists());
        };
        // The new version does not start.
        let ready = staged(&root, b"new");
        let result = install_with(&ready, &exe, &updates, |_| Err("no".into()));
        assert_eq!(result, Err(UpdateError::Restart("no".into())));
        unchanged();
        // For real: not a program at all.
        let result = install_and_start(&ready, &exe, &updates);
        assert!(matches!(result, Err(UpdateError::Restart(_))), "{result:?}");
        unchanged();
        // The staged file changed after it was verified.
        fs::write(&ready.exe, b"evil").unwrap();
        let result = install_with(&ready, &exe, &updates, |_| unreachable!());
        assert_eq!(result, Err(UpdateError::WrongChecksum));
        unchanged();
        // The second rename fails.
        let result = swap(&exe, &app.join("missing"), &app.join("backup"));
        assert!(matches!(result, Err(UpdateError::Install(_))));
        unchanged();
        // The folder does not exist, so it cannot be written to.
        let result = check_writable(&root.join("nowhere").join(PACKAGE_EXE));
        assert!(matches!(result, Err(UpdateError::NotWritable(_))));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_running_program_is_replaced_and_a_quick_exit_is_undone() {
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        let root = folder("running");
        let exe = root.join("app").join(PACKAGE_EXE);
        fs::copy(system.join("ping.exe"), &exe).unwrap();
        let old = fs::read(&exe).unwrap();
        assert!(is_windows_program(&old));
        let mut running = std::process::Command::new(&exe)
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        // Ends at once, without taking over.
        let ready = staged(&root, &fs::read(system.join("whoami.exe")).unwrap());
        let result = install_and_start(&ready, &exe, &root.join("updates"));
        assert!(matches!(result, Err(UpdateError::Restart(_))), "{result:?}");
        assert_eq!(fs::read(&exe).unwrap(), old);
        assert!(running.try_wait().unwrap().is_none(), "still running");
        install_with(&ready, &exe, &root.join("updates"), |_| Ok(())).unwrap();
        assert_ne!(fs::read(&exe).unwrap(), old);
        assert!(running.try_wait().unwrap().is_none(), "still running");
        running.kill().unwrap();
        running.wait().unwrap();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn leftovers_are_recognised_exactly() {
        for (name, leftover) in [
            ("weather_widget.exe.old-0.1.2", true),
            ("weather_widget.exe.old-0.1.2-3", true),
            ("weather_widget.exe.new-0.1.3", true),
            ("weather_widget.exe", false),
            ("weather_widget.exe.old-", false),
            ("weather_widget.exe.old-mine", false),
            ("weather_widget.exe.old-0.1.2-copy", false),
            ("weather_widget.exe.bak-0.1.2", false),
            ("other.exe.old-0.1.2", false),
        ] {
            assert_eq!(is_leftover(name, PACKAGE_EXE), leftover, "{name}");
        }
    }

    #[test]
    fn handoff_argument_is_found() {
        let find = |list: &[&str]| handoff_from(list.iter().map(|text| text.to_string()));
        assert_eq!(find(&["--after-update=1234"]), Some(1234));
        assert_eq!(find(&["x", "--after-update=7"]), Some(7));
        for list in [
            &[][..],
            &["--after-update="],
            &["--after-update=x"],
            &["1234"],
        ] {
            assert_eq!(find(list), None);
        }
    }

    fn offer() -> Update {
        let name = package_name(version("9.9.9"));
        parse(&release("v9.9.9", &[&name, &format!("{name}.sha256")]))
            .unwrap()
            .unwrap()
    }

    fn some_staged() -> Staged {
        Staged {
            version: version("9.9.9"),
            folder: "no such folder".into(),
            exe: "no such file".into(),
            hash: [0; 32],
        }
    }

    /// One `Updater` per phase except the errors, for the UI tests.
    pub fn updaters_in_every_phase() -> Vec<Updater> {
        let available = || {
            let mut updater = Updater::default();
            let request = updater.begin_check(true).unwrap();
            updater.checked(request, Ok(Some(offer())));
            updater
        };
        let downloading = |verifying: bool| {
            let mut updater = available();
            let (_, _, progress) = updater.begin_download().unwrap();
            progress.total.store(99_900_000, Ordering::SeqCst);
            progress.done.store(88_800_000, Ordering::SeqCst);
            progress.verifying.store(verifying, Ordering::SeqCst);
            updater
        };
        let mut checking = Updater::default();
        checking.begin_check(true);
        let mut current = Updater::default();
        let request = current.begin_check(true).unwrap();
        current.checked(request, Ok(None));
        let mut failed = available();
        let (request, ..) = failed.begin_download().unwrap();
        failed.downloaded(request, Err(UpdateError::NoChecksum));
        let ready = || {
            let mut updater = available();
            let (request, ..) = updater.begin_download().unwrap();
            updater.downloaded(request, Ok(some_staged()));
            updater
        };
        let mut restarting = ready();
        restarting.begin_restart().unwrap();
        vec![
            Updater::default(),
            checking,
            current,
            available(),
            downloading(false),
            downloading(true),
            failed,
            ready(),
            restarting,
        ]
    }

    pub fn every_error() -> Vec<UpdateError> {
        let detail = || "detail".to_owned();
        vec![
            UpdateError::Cancelled,
            UpdateError::Network(detail()),
            UpdateError::BadRelease(detail()),
            UpdateError::NoPackage,
            UpdateError::NoChecksum,
            UpdateError::WrongChecksum,
            UpdateError::BadPackage(detail()),
            UpdateError::NotWritable(detail()),
            UpdateError::Install(detail()),
            UpdateError::Restart(detail()),
        ]
    }

    #[test]
    fn repeated_clicks_do_nothing_twice() {
        let mut updater = Updater::default();
        let check = updater.begin_check(true).unwrap();
        assert!(updater.settling());
        assert_eq!(updater.begin_check(true), None);
        assert_eq!(updater.begin_check(false), None);
        assert!(updater.begin_download().is_none());
        updater.checked(check, Ok(Some(offer())));
        assert_eq!(updater.waiting(), Some((version("9.9.9"), false)));
        let (first, _, progress) = updater.begin_download().unwrap();
        assert!(updater.begin_download().is_none());
        assert_eq!(updater.begin_check(true), None);
        assert!(updater.begin_restart().is_none());

        // Cancelled: the late result of that download no longer counts.
        updater.cancel();
        assert!(progress.cancelled.load(Ordering::SeqCst));
        updater.downloaded(first, Ok(some_staged()));
        assert!(matches!(updater.phase(), Phase::Available));

        let (second, ..) = updater.begin_download().unwrap();
        updater.downloaded(first, Err(UpdateError::Cancelled));
        assert!(matches!(updater.phase(), Phase::Downloading(_)));
        updater.downloaded(second, Ok(some_staged()));
        assert_eq!(updater.waiting(), Some((version("9.9.9"), true)));
        assert!(updater.begin_download().is_none());
        assert!(updater.begin_restart().is_some());
        assert!(updater.begin_restart().is_none());
        // After a failure it can be tried again.
        updater.restart_failed(UpdateError::Restart("x".into()));
        assert!(updater.actions().contains(&UpdateAction::Install));
        assert!(updater.begin_download().is_some());
    }

    #[test]
    fn automatic_checks_are_quiet_and_daily() {
        let seconds = Duration::from_secs;
        let mut updater = Updater::default();
        let now = Instant::now();
        assert!(!updater.auto_check_due(now, seconds(5), true));
        assert!(!updater.auto_check_due(now, seconds(60), false));
        assert!(updater.auto_check_due(now, seconds(20), true));
        assert!(updater.auto_check_due(now, seconds(300), false));

        let check = updater.begin_check(false).unwrap();
        assert!(matches!(updater.phase(), Phase::Idle), "nothing to see");
        let now = Instant::now();
        assert!(!updater.auto_check_due(now, seconds(9_999), true));
        assert!(!updater.auto_check_due(now + seconds(23 * 3600), seconds(9_999), true));
        assert!(updater.auto_check_due(now + seconds(24 * 3600), seconds(9_999), true));
        // A failure is not shown.
        updater.checked(check, Err(UpdateError::Network("offline".into())));
        assert!(matches!(updater.phase(), Phase::Idle));

        // Asked by the user while an automatic check runs: that one answers.
        let check = updater.begin_check(false).unwrap();
        assert_eq!(updater.begin_check(true), None);
        assert!(matches!(updater.phase(), Phase::Checking));
        updater.checked(check, Err(UpdateError::Network("offline".into())));
        assert!(matches!(
            updater.phase(),
            Phase::Failed(UpdateError::Network(_))
        ));

        // "Later" silences this version, also when it is found again, but
        // the menu and About still have it.
        let check = updater.begin_check(false).unwrap();
        updater.checked(check, Ok(Some(offer())));
        assert!(updater.reminder().is_some());
        updater.remind_later();
        let check = updater.begin_check(false).unwrap();
        updater.checked(check, Ok(Some(offer())));
        assert!(updater.reminder().is_none() && updater.waiting().is_some());
        let check = updater.begin_check(false).unwrap();
        let mut newer = offer();
        newer.version = version("9.9.10");
        updater.checked(check, Ok(Some(newer)));
        assert!(updater.reminder().is_some());
    }

    #[test]
    #[ignore = "uses the network"]
    fn the_real_release_can_be_read() {
        let client = client().unwrap();
        let json = get(&client, LATEST_RELEASE_API, "application/vnd.github+json").unwrap();
        let json = read_response(json, 4 * 1024 * 1024, None).unwrap();
        let update = parse_release(&String::from_utf8_lossy(&json), Version(0, 0, 0))
            .unwrap()
            .unwrap();
        let package = update.package.expect("exact package name");
        let zip = read_response(
            get(&client, &package.url, "application/octet-stream").unwrap(),
            MAX_PACKAGE,
            None,
        )
        .unwrap();
        assert_eq!(zip.len() as u64, package.size);
        let digest = package.digest.expect("digest of GitHub");
        verify_package(&zip, &digest, Some(&digest)).unwrap();
        let exe = extract_exe(&zip).unwrap();
        assert!(is_windows_program(&exe));
        let root = folder("real");
        let path = root.join(PACKAGE_EXE);
        fs::write(&path, exe).unwrap();
        assert_eq!(file_version(&path), Some(update.version));
        let _ = fs::remove_dir_all(root);
        assert!(check().is_ok());
    }
}
