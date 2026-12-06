use crate::i18n::tr;
use async_channel::Receiver;
use sha2::{Digest, Sha256};
use std::collections::hash_map::DefaultHasher;
use std::ffi::{OsStr, OsString};
use std::fs::{File, OpenOptions};
use std::hash::{Hash, Hasher};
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
            ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeServerProcessId,
            PIPE_REJECT_REMOTE_CLIENTS,
        },
        RemoteDesktop::ProcessIdToSessionId,
    },
    UI::WindowsAndMessaging::AllowSetForegroundWindow,
};
use windows::core::HSTRING;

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

fn connect_at(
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

fn retry_pipe(e: &io::Error) -> bool {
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
fn forward(name: &Path, paths: &[PathBuf]) -> io::Result<()> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warm_open_forwards_without_checking_the_update() {
        let name = format!(r"\\.\pipe\PaperSail.forward-test.{}", std::process::id());
        assert!(connect_at(&name, &[], || true).unwrap().is_none());
        let receiver = connect_at(&name, &[], || false).unwrap().unwrap();
        let document = std::path::absolute("second document.pdf").unwrap();
        let forwarded = connect_at(&name, std::slice::from_ref(&document), || {
            panic!("an existing instance must receive the request before cold-start checks")
        })
        .unwrap();
        assert!(forwarded.is_none());
        assert_eq!(receiver.recv_blocking().unwrap(), [document]);
        receiver.close();
        let _ = forward(Path::new(&name), &[]);
    }

    #[test]
    fn shutdown_retry_and_deterministic_profile_pipe_suffixes() {
        assert!(retry_pipe(&io::Error::from(io::ErrorKind::ConnectionReset)));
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
}
