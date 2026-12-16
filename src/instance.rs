use async_channel::Receiver;
use sha2::{Digest, Sha256};
use std::collections::hash_map::DefaultHasher;
use std::ffi::{OsStr, OsString};
use std::hash::{Hash, Hasher};
use std::io;
use std::path::PathBuf;

const MAX_REQUEST: usize = 8 * 1024 * 1024;

fn profile_pipe_suffix(override_dir: Option<&OsStr>) -> String {
    match override_dir {
        Some(dir) => {
            let digest = Sha256::digest(dir.as_encoded_bytes());
            let mut hex = String::with_capacity(16);
            for b in &digest[..8] {
                use std::fmt::Write as _;
                let _ = write!(hex, "{b:02x}");
            }
            hex
        }
        None => {
            let mut profile = DefaultHasher::new();
            None::<OsString>.hash(&mut profile);
            format!("{:x}", profile.finish())
        }
    }
}

pub fn connect(
    paths: &[PathBuf],
    launch_updated: impl FnOnce() -> bool,
) -> io::Result<Option<Receiver<Vec<PathBuf>>>> {
    platform::connect(paths, launch_updated)
}

#[cfg(windows)]
mod platform {
    use super::{MAX_REQUEST, profile_pipe_suffix};
    use crate::i18n::tr;
    use async_channel::Receiver;
    use std::ffi::OsString;
    use std::fs::{File, OpenOptions};
    use std::io::{self, Read, Write};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use std::path::{Path, PathBuf};
    use std::thread;
    use std::time::{Duration, Instant};
    use windows::Win32::{
        Foundation::{ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE},
        Storage::FileSystem::{
            FILE_FLAG_FIRST_PIPE_INSTANCE, FlushFileBuffers, PIPE_ACCESS_DUPLEX,
            SECURITY_IDENTIFICATION,
        },
        System::{
            Pipes::{
                ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe,
                GetNamedPipeServerProcessId, PIPE_REJECT_REMOTE_CLIENTS,
            },
            RemoteDesktop::ProcessIdToSessionId,
        },
        UI::WindowsAndMessaging::AllowSetForegroundWindow,
    };
    use windows::core::HSTRING;

    // A named pipe elects the first reader and queues Explorer requests even while its window loads.
    pub fn connect(
        paths: &[PathBuf],
        launch_updated: impl FnOnce() -> bool,
    ) -> io::Result<Option<Receiver<Vec<PathBuf>>>> {
        let user = crate::preferences::current_user_sid().ok_or_else(io::Error::last_os_error)?;
        let mut session = 0;
        unsafe { ProcessIdToSessionId(std::process::id(), &mut session)? };
        // Keep one reader per profile even while an older release is still running.
        let suffix = profile_pipe_suffix(crate::preferences::data_dir_override().as_deref());
        let name = format!(r"\\.\pipe\PaperRipple.tabs.v1.{session}.{user}.{suffix}");
        connect_at(&name, paths, launch_updated)
    }

    pub(super) fn connect_at(
        name: &str,
        paths: &[PathBuf],
        launch_updated: impl FnOnce() -> bool,
    ) -> io::Result<Option<Receiver<Vec<PathBuf>>>> {
        let name_path = Path::new(name);
        let mut encoded: Option<Vec<u8>> = None;
        let deadline = Instant::now() + Duration::from_secs(6);
        loop {
            match forward_with_cache(name_path, paths, &mut encoded) {
                Ok(()) => return Ok(None),
                Err(e) if e.kind() == io::ErrorKind::NotFound => break,
                Err(e) if Instant::now() < deadline && retry_pipe(&e) => {
                    thread::sleep(Duration::from_millis(25));
                }
                Err(e) => return Err(e),
            }
        }
        // Leave election to the updated child. Concurrent cold launches use the
        // same pipe election below, including when no update can be launched.
        if launch_updated() {
            return Ok(None);
        }
        let wide = HSTRING::from(name);
        let deadline = Instant::now() + Duration::from_secs(6);
        loop {
            let handle = unsafe {
                CreateNamedPipeW(
                    &wide,
                    PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                    PIPE_REJECT_REMOTE_CLIENTS,
                    4,
                    256,
                    65536,
                    0,
                    None,
                )
            };
            if !handle.is_invalid() {
                let file = unsafe { File::from_raw_handle(handle.0) };
                let (tx, rx) = async_channel::unbounded();
                thread::Builder::new()
                    .name("document-requests".into())
                    .spawn(move || listen(file, tx))?;
                return Ok(Some(rx));
            }
            let error = io::Error::last_os_error();
            if !matches!(error.raw_os_error(), Some(n) if n == ERROR_ACCESS_DENIED.0 as i32 || n == ERROR_PIPE_BUSY.0 as i32)
            {
                return Err(error);
            }
            match forward_with_cache(name_path, paths, &mut encoded) {
                Ok(()) => return Ok(None),
                Err(e)
                    if Instant::now() < deadline
                        && (e.kind() == io::ErrorKind::NotFound || retry_pipe(&e)) =>
                {
                    thread::sleep(Duration::from_millis(25));
                }
                Err(e) => return Err(e),
            }
        }
    }

    pub(super) fn retry_pipe(e: &io::Error) -> bool {
        e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32)
            || matches!(
                e.kind(),
                io::ErrorKind::BrokenPipe
                    | io::ErrorKind::ConnectionReset
                    | io::ErrorKind::UnexpectedEof
            )
    }

    fn encode_paths(paths: &[PathBuf]) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        for path in paths {
            for unit in std::path::absolute(path)?
                .as_os_str()
                .encode_wide()
                .chain(Some(0))
            {
                bytes.extend_from_slice(&unit.to_le_bytes());
            }
        }
        if bytes.len() > MAX_REQUEST {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                tr("一次打开的文件路径过多"),
            ));
        }
        Ok(bytes)
    }

    fn forward_with_cache(
        name: &Path,
        paths: &[PathBuf],
        encoded: &mut Option<Vec<u8>>,
    ) -> io::Result<()> {
        let mut pipe = OpenOptions::new()
            .read(true)
            .write(true)
            .security_qos_flags(SECURITY_IDENTIFICATION.0)
            .open(name)?;
        let bytes = match encoded {
            Some(existing) => existing,
            None => encoded.insert(encode_paths(paths)?),
        };
        let mut pid = 0;
        unsafe {
            if GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &mut pid).is_ok() {
                let _ = AllowSetForegroundWindow(pid);
            }
        }
        pipe.write_all(&(bytes.len() as u32).to_le_bytes())?;
        pipe.write_all(bytes)?;
        let mut accepted = [0];
        pipe.read_exact(&mut accepted)?;
        if accepted != [1] {
            return Err(io::Error::other(tr("阅读器未接收文件列表")));
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn forward(name: &Path, paths: &[PathBuf]) -> io::Result<()> {
        forward_with_cache(name, paths, &mut None)
    }

    fn listen(mut pipe: File, tx: async_channel::Sender<Vec<PathBuf>>) {
        let handle = HANDLE(pipe.as_raw_handle());
        loop {
            let connected = unsafe { ConnectNamedPipe(handle, None) };
            if connected.is_ok()
                || connected.is_err_and(|e| e.code() == ERROR_PIPE_CONNECTED.to_hresult())
            {
                let ok = read_paths(&mut pipe).is_ok_and(|paths| tx.try_send(paths).is_ok());
                if pipe.write_all(&[u8::from(ok)]).is_ok() {
                    // Wait for the client's acknowledgement read before reusing this pipe instance.
                    let _ = unsafe { FlushFileBuffers(handle) };
                }
            }
            let _ = unsafe { DisconnectNamedPipe(handle) };
            if tx.is_closed() {
                break;
            }
        }
    }

    fn read_paths(pipe: &mut File) -> io::Result<Vec<PathBuf>> {
        let mut length = [0; 4];
        pipe.read_exact(&mut length)?;
        let length = u32::from_le_bytes(length) as usize;
        if length > MAX_REQUEST || !length.is_multiple_of(2) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut bytes = vec![0; length];
        pipe.read_exact(&mut bytes)?;
        let units: Vec<_> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&b| u16::from_le_bytes(b))
            .collect();
        if !units.is_empty() && units.last() != Some(&0) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(units
            .split(|&u| u == 0)
            .filter(|p| !p.is_empty())
            .map(|p| PathBuf::from(OsString::from_wide(p)))
            .collect())
    }
}

#[cfg(unix)]
mod platform {
    use super::{MAX_REQUEST, profile_pipe_suffix};
    use crate::i18n::tr;
    use async_channel::Receiver;
    use std::ffi::OsStr;
    use std::fs;
    use std::io::{self, Read, Write};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::thread;
    use std::time::{Duration, Instant};

    pub(super) fn socket_path() -> io::Result<PathBuf> {
        let uid = unsafe { libc::geteuid() };
        let suffix = profile_pipe_suffix(crate::preferences::data_dir_override().as_deref());
        let file_name = format!("t-{suffix}.sock");
        let dir = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .map(|p| p.join("ps"))
            .filter(|p| p.join(&file_name).as_os_str().as_bytes().len() <= 96)
            .unwrap_or_else(|| PathBuf::from(format!("/tmp/ps-{uid}")));
        fs::create_dir_all(&dir)?;
        let meta = fs::symlink_metadata(&dir)?;
        if !meta.is_dir() || meta.uid() != uid {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "runtime socket directory is not owned by current user",
            ));
        }
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
        Ok(dir.join(file_name))
    }

    pub fn connect(
        paths: &[PathBuf],
        launch_updated: impl FnOnce() -> bool,
    ) -> io::Result<Option<Receiver<Vec<PathBuf>>>> {
        let path = socket_path()?;
        connect_at(&path, paths, launch_updated)
    }

    pub(super) fn connect_at(
        socket_path: &Path,
        paths: &[PathBuf],
        launch_updated: impl FnOnce() -> bool,
    ) -> io::Result<Option<Receiver<Vec<PathBuf>>>> {
        let mut encoded: Option<Vec<u8>> = None;
        let deadline = Instant::now() + Duration::from_secs(6);
        loop {
            match forward_with_cache(socket_path, paths, &mut encoded) {
                Ok(()) => return Ok(None),
                Err(e) if e.kind() == io::ErrorKind::NotFound => break,
                Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => {
                    // Remove stale socket left behind by an abruptly killed process.
                    let _ = fs::remove_file(socket_path);
                    break;
                }
                Err(e) if Instant::now() < deadline && retry_socket(&e) => {
                    thread::sleep(Duration::from_millis(25));
                }
                Err(e) => return Err(e),
            }
        }

        if launch_updated() {
            return Ok(None);
        }

        if let Some(parent) = socket_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let deadline = Instant::now() + Duration::from_secs(6);
        loop {
            match UnixListener::bind(socket_path) {
                Ok(listener) => {
                    let _ = fs::set_permissions(socket_path, fs::Permissions::from_mode(0o600));
                    let (tx, rx) = async_channel::unbounded();
                    let bound_path = socket_path.to_path_buf();
                    thread::Builder::new()
                        .name("document-requests".into())
                        .spawn(move || listen(listener, bound_path, tx))?;
                    return Ok(Some(rx));
                }
                Err(e) if e.kind() == io::ErrorKind::AddrInUse => {
                    match forward_with_cache(socket_path, paths, &mut encoded) {
                        Ok(()) => return Ok(None),
                        Err(err) if err.kind() == io::ErrorKind::ConnectionRefused => {
                            let _ = fs::remove_file(socket_path);
                        }
                        Err(err)
                            if Instant::now() < deadline
                                && (err.kind() == io::ErrorKind::NotFound
                                    || retry_socket(&err)) =>
                        {
                            thread::sleep(Duration::from_millis(25));
                        }
                        Err(err) => return Err(err),
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }

    pub(super) fn retry_socket(e: &io::Error) -> bool {
        matches!(
            e.kind(),
            io::ErrorKind::BrokenPipe
                | io::ErrorKind::ConnectionReset
                | io::ErrorKind::UnexpectedEof
                | io::ErrorKind::WouldBlock
                | io::ErrorKind::TimedOut
        )
    }

    fn encode_paths(paths: &[PathBuf]) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        for path in paths {
            let abs = std::path::absolute(path)?;
            let raw = abs.as_os_str().as_bytes();
            let len = u32::try_from(raw.len()).map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidInput, tr("一次打开的文件路径过多"))
            })?;
            bytes.extend_from_slice(&len.to_le_bytes());
            bytes.extend_from_slice(raw);
        }
        if bytes.len() > MAX_REQUEST {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                tr("一次打开的文件路径过多"),
            ));
        }
        Ok(bytes)
    }

    fn forward_with_cache(
        socket_path: &Path,
        paths: &[PathBuf],
        encoded: &mut Option<Vec<u8>>,
    ) -> io::Result<()> {
        let mut stream = UnixStream::connect(socket_path)?;
        let bytes = match encoded {
            Some(existing) => existing,
            None => encoded.insert(encode_paths(paths)?),
        };
        stream.write_all(&(bytes.len() as u32).to_le_bytes())?;
        stream.write_all(bytes)?;
        stream.flush()?;
        let mut accepted = [0u8; 1];
        stream.read_exact(&mut accepted)?;
        if accepted != [1] {
            return Err(io::Error::other(tr("阅读器未接收文件列表")));
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn forward(socket_path: &Path, paths: &[PathBuf]) -> io::Result<()> {
        forward_with_cache(socket_path, paths, &mut None)
    }

    fn read_paths(stream: &mut UnixStream) -> io::Result<Vec<PathBuf>> {
        let mut length = [0u8; 4];
        stream.read_exact(&mut length)?;
        let length = u32::from_le_bytes(length) as usize;
        if length > MAX_REQUEST {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut bytes = vec![0u8; length];
        stream.read_exact(&mut bytes)?;
        let mut pos = 0usize;
        let mut out = Vec::new();
        while pos < bytes.len() {
            if pos + 4 > bytes.len() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let item_len = u32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
            pos += 4;
            if pos + item_len > bytes.len() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            out.push(PathBuf::from(OsStr::from_bytes(
                &bytes[pos..pos + item_len],
            )));
            pos += item_len;
        }
        Ok(out)
    }

    fn listen(
        listener: UnixListener,
        bound_path: PathBuf,
        tx: async_channel::Sender<Vec<PathBuf>>,
    ) {
        for incoming in listener.incoming() {
            match incoming {
                Ok(mut stream) => {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                    let ok = read_paths(&mut stream).is_ok_and(|paths| tx.try_send(paths).is_ok());
                    let _ = stream.write_all(&[u8::from(ok)]);
                    let _ = stream.flush();
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
            if tx.is_closed() {
                break;
            }
        }
        let _ = fs::remove_file(bound_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    use std::path::Path;

    #[test]
    fn warm_open_forwards_without_checking_the_update() {
        #[cfg(windows)]
        {
            let name = format!(r"\\.\pipe\PaperSail.forward-test.{}", std::process::id());
            assert!(platform::connect_at(&name, &[], || true).unwrap().is_none());
            let receiver = platform::connect_at(&name, &[], || false).unwrap().unwrap();
            let document = std::path::absolute("second document.pdf").unwrap();
            let forwarded = platform::connect_at(&name, std::slice::from_ref(&document), || {
                panic!("an existing instance must receive the request before cold-start checks")
            })
            .unwrap();
            assert!(forwarded.is_none());
            assert_eq!(receiver.recv_blocking().unwrap(), [document]);
            receiver.close();
            let _ = platform::forward(Path::new(&name), &[]);
        }
        #[cfg(unix)]
        {
            let dir = tempfile::tempdir().unwrap();
            let sock = dir.path().join("forward-test.sock");
            assert!(platform::connect_at(&sock, &[], || true).unwrap().is_none());
            let receiver = platform::connect_at(&sock, &[], || false).unwrap().unwrap();
            let document = std::path::absolute("second document.pdf").unwrap();
            let forwarded = platform::connect_at(&sock, std::slice::from_ref(&document), || {
                panic!("an existing instance must receive the request before cold-start checks")
            })
            .unwrap();
            assert!(forwarded.is_none());
            assert_eq!(receiver.recv_blocking().unwrap(), [document]);
            receiver.close();
            let _ = platform::forward(&sock, &[]);
        }
    }

    #[test]
    fn shutdown_retry_and_deterministic_profile_pipe_suffixes() {
        #[cfg(windows)]
        assert!(platform::retry_pipe(&io::Error::from(
            io::ErrorKind::ConnectionReset
        )));
        #[cfg(unix)]
        assert!(platform::retry_socket(&io::Error::from(
            io::ErrorKind::ConnectionReset
        )));
        let mut legacy = DefaultHasher::new();
        None::<OsString>.hash(&mut legacy);
        assert_eq!(profile_pipe_suffix(None), format!("{:x}", legacy.finish()));
        assert_eq!(
            profile_pipe_suffix(Some(OsStr::new("D:\\Profiles\\Work"))),
            profile_pipe_suffix(Some(OsStr::new("D:\\Profiles\\Work")))
        );
        assert_ne!(
            profile_pipe_suffix(Some(OsStr::new("D:\\Profiles\\Work"))),
            profile_pipe_suffix(Some(OsStr::new("D:\\Profiles\\Home")))
        );
    }

    #[cfg(unix)]
    #[test]
    fn unix_socket_path_fits_sun_path_limit() {
        let path = platform::socket_path().unwrap();
        assert!(
            std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).len() < 100,
            "socket path too long: {}",
            path.display()
        );
    }
}
