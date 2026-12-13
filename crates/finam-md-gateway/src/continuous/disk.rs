//! The same retained flock fences run, crash recovery and manual maintenance.
//! Atomic files are bounded, fsynced, reread and never silently recreated.
use crate::{config::Config, digest, Error, Result};
use serde::{de::DeserializeOwned, Serialize};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    },
    path::{Path, PathBuf},
    sync::Mutex,
};

const LIMIT: u64 = 1024 * 1024;
fn limit(name: &str) -> u64 {
    if name.starts_with("archive-") || name.starts_with("export-") {
        128 * 1024 * 1024
    } else {
        LIMIT
    }
}
pub(crate) struct Disk {
    pub root: PathBuf,
    pub binding: String,
    _lock: File,
    writes: Mutex<()>,
    readonly: bool,
    max_bytes: u64,
    #[cfg(test)]
    pub(super) fail_hold_rename_once: std::sync::atomic::AtomicBool,
}
fn ancestors(path: &Path) -> Result<()> {
    let uid = unsafe { libc::geteuid() };
    for p in path.ancestors() {
        let m = p.symlink_metadata().map_err(|_| Error::InputFile)?;
        if m.file_type().is_symlink() || m.mode() & 0o022 != 0 || ![0, uid].contains(&m.uid()) {
            return Err(Error::InputFile);
        }
    }
    Ok(())
}
fn metadata(p: &Path, max: u64) -> Result<()> {
    ancestors(p)?;
    let m = p.symlink_metadata().map_err(|_| Error::InputFile)?;
    if !m.is_file()
        || m.uid() != unsafe { libc::geteuid() }
        || m.mode() & 0o777 != 0o600
        || m.nlink() != 1
        || m.len() > max
    {
        return Err(Error::InputFile);
    }
    Ok(())
}
impl Disk {
    pub fn lock(c: &Config, initialize: bool) -> Result<Self> {
        let k = c.continuous.as_ref().ok_or(Error::Config)?;
        if !k.state_dir.exists() && initialize {
            ancestors(k.state_dir.parent().ok_or(Error::InputFile)?)?;
            std::fs::create_dir(&k.state_dir).map_err(|_| Error::InputFile)?;
            std::fs::set_permissions(&k.state_dir, std::fs::Permissions::from_mode(0o700))
                .map_err(|_| Error::InputFile)?;
        }
        ancestors(&k.state_dir)?;
        let root = k
            .state_dir
            .symlink_metadata()
            .map_err(|_| Error::InputFile)?;
        if !root.is_dir()
            || root.uid() != unsafe { libc::geteuid() }
            || root.mode() & 0o777 != 0o700
        {
            return Err(Error::InputFile);
        }
        let path = k.state_dir.join("writer.lock");
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
            .open(&path)
            .map_err(|_| Error::InputFile)?;
        metadata(&path, 0)?;
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err(Error::LifecycleHold);
        }
        let a = file.metadata().map_err(|_| Error::InputFile)?;
        let b = path.symlink_metadata().map_err(|_| Error::InputFile)?;
        if a.ino() != b.ino() || a.dev() != b.dev() {
            return Err(Error::InputFile);
        }
        Ok(Self {
            root: k.state_dir.clone(),
            binding: c.dataset_binding()?,
            _lock: file,
            writes: Mutex::new(()),
            readonly: false,
            max_bytes: k.capacity.archive_max_bytes,
            #[cfg(test)]
            fail_hold_rename_once: std::sync::atomic::AtomicBool::new(false),
        })
    }
    pub fn reader(c: &Config) -> Result<Self> {
        let k = c.continuous.as_ref().ok_or(Error::Config)?;
        ancestors(&k.state_dir)?;
        let path = k.state_dir.join("writer.lock");
        metadata(&path, 0)?;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(path)
            .map_err(|_| Error::InputFile)?;
        Ok(Self {
            root: k.state_dir.clone(),
            binding: c.dataset_binding()?,
            _lock: file,
            writes: Mutex::new(()),
            readonly: true,
            max_bytes: k.capacity.archive_max_bytes,
            #[cfg(test)]
            fail_hold_rename_once: std::sync::atomic::AtomicBool::new(false),
        })
    }
    /// Validate that no writer owns the existing state, without creating or
    /// altering any local file. The actual START still takes its own lock.
    pub(super) fn exclusive_reader(c: &Config) -> Result<Self> {
        let d = Self::reader(c)?;
        let m = d.root.symlink_metadata().map_err(|_| Error::InputFile)?;
        if !m.is_dir() || m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o777 != 0o700 {
            return Err(Error::InputFile);
        }
        if unsafe { libc::flock(d._lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err(Error::LifecycleHold);
        }
        let held = d._lock.metadata().map_err(|_| Error::InputFile)?;
        let named = d
            .root
            .join("writer.lock")
            .symlink_metadata()
            .map_err(|_| Error::InputFile)?;
        if (held.dev(), held.ino()) != (named.dev(), named.ino()) {
            return Err(Error::InputFile);
        }
        Ok(d)
    }
    fn path(&self, name: &str) -> Result<PathBuf> {
        if name.is_empty()
            || name.len() > 100
            || !name
                .bytes()
                .all(|v| v.is_ascii_alphanumeric() || b"-_.".contains(&v))
            || name.starts_with('.')
        {
            return Err(Error::InputFile);
        }
        Ok(self.root.join(name))
    }
    pub fn exists(&self, name: &str) -> Result<bool> {
        let p = self.path(name)?;
        match p.symlink_metadata() {
            Ok(_) => {
                metadata(&p, limit(name))?;
                Ok(true)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(_) => Err(Error::InputFile),
        }
    }
    pub fn read<T: DeserializeOwned>(&self, name: &str) -> Result<T> {
        let p = self.path(name)?;
        let cap = limit(name);
        metadata(&p, cap)?;
        let mut f = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&p)
            .map_err(|_| Error::InputFile)?;
        let before = f.metadata().map_err(|_| Error::InputFile)?;
        let mut raw = Vec::new();
        (&mut f)
            .take(cap + 1)
            .read_to_end(&mut raw)
            .map_err(|_| Error::InputFile)?;
        let after = f.metadata().map_err(|_| Error::InputFile)?;
        let named = p.symlink_metadata().map_err(|_| Error::InputFile)?;
        if raw.len() as u64 != before.len()
            || before.ino() != named.ino()
            || before.ctime() != after.ctime()
            || before.ctime_nsec() != after.ctime_nsec()
        {
            return Err(Error::InputFile);
        }
        let value = crate::protocol::strict::parse(
            std::str::from_utf8(&raw).map_err(|_| Error::InputFile)?,
        )
        .map_err(|_| Error::LifecycleHold)?;
        let body = value.get("body").ok_or(Error::LifecycleHold)?;
        let binding = value.get("binding").and_then(|v| v.as_str());
        let hash = digest(&serde_json::to_vec(body).map_err(|_| Error::LifecycleHold)?);
        if value.as_object().map(|v| v.len()) != Some(3)
            || binding != Some(self.binding.as_str())
            || value.get("sha256").and_then(|v| v.as_str()) != Some(hash.as_str())
        {
            return Err(Error::LifecycleHold);
        }
        serde_json::from_value(body.clone()).map_err(|_| Error::LifecycleHold)
    }
    pub fn write<T: Serialize>(&self, name: &str, value: &T, replace: bool) -> Result<()> {
        if self.readonly {
            return Err(Error::LifecycleHold);
        }
        let _write = self.writes.lock().map_err(|_| Error::LifecycleHold)?;
        let path = self.path(name)?;
        if self.exists(name)? && !replace {
            return Err(Error::LifecycleHold);
        }
        let body = serde_json::to_value(value).map_err(|_| Error::LifecycleHold)?;
        let envelope = serde_json::json!({"binding":self.binding,
            "sha256":digest(&serde_json::to_vec(&body).map_err(|_| Error::LifecycleHold)?),"body":body});
        let raw = serde_json::to_vec(&envelope).map_err(|_| Error::LifecycleHold)?;
        if raw.len() as u64 > limit(name) {
            return Err(Error::Capacity);
        }
        let mut size = 0u64;
        let mut count = 0usize;
        for entry in std::fs::read_dir(&self.root).map_err(|_| Error::InputFile)? {
            let entry = entry.map_err(|_| Error::InputFile)?;
            let meta = entry
                .path()
                .symlink_metadata()
                .map_err(|_| Error::InputFile)?;
            count += 1;
            if count > 4096
                || !meta.is_file()
                || meta.uid() != unsafe { libc::geteuid() }
                || meta.nlink() != 1
                || meta.mode() & 0o777 != 0o600
            {
                return Err(Error::InputFile);
            }
            size = size.checked_add(meta.len()).ok_or(Error::Capacity)?;
        }
        // Include archives, exports, control records and any crash-left staging
        // files. Reserve the complete new temporary file, not only the delta.
        if size.saturating_add(raw.len() as u64) > self.max_bytes {
            return Err(Error::Capacity);
        }
        let temporary = self.root.join(format!(
            ".pending-{}-{}",
            std::process::id(),
            chrono::Utc::now()
                .timestamp_nanos_opt()
                .ok_or(Error::Clock)?
        ));
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&temporary)
            .map_err(|_| Error::InputFile)?;
        f.write_all(&raw)
            .and_then(|_| f.sync_all())
            .map_err(|_| Error::InputFile)?;
        #[cfg(test)]
        if name == "holds.json"
            && self
                .fail_hold_rename_once
                .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            return Err(Error::InputFile);
        }
        std::fs::rename(&temporary, &path).map_err(|_| Error::InputFile)?;
        File::open(&self.root)
            .and_then(|v| v.sync_all())
            .map_err(|_| Error::InputFile)?;
        metadata(&path, limit(name))?;
        if std::fs::read(&path).map_err(|_| Error::InputFile)? != raw {
            return Err(Error::InputFile);
        }
        Ok(())
    }
    pub fn raw_hash(&self, name: &str) -> Result<String> {
        let p = self.path(name)?;
        metadata(&p, limit(name))?;
        Ok(digest(&std::fs::read(p).map_err(|_| Error::InputFile)?))
    }
    // libc count widths differ on Darwin/Linux; keep both operands explicitly u64.
    #[allow(clippy::unnecessary_cast)]
    pub fn free_bytes(&self) -> Result<u64> {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        let name = CString::new(self.root.as_os_str().as_bytes()).map_err(|_| Error::InputFile)?;
        let mut s = std::mem::MaybeUninit::<libc::statvfs>::uninit();
        if unsafe { libc::statvfs(name.as_ptr(), s.as_mut_ptr()) } != 0 {
            return Err(Error::InputFile);
        }
        let s = unsafe { s.assume_init() };
        (s.f_bavail as u64)
            .checked_mul(s.f_frsize as u64)
            .ok_or(Error::Capacity)
    }
}
