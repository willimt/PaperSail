use super::*;
use std::{
    io::{BufRead, BufReader},
    net::TcpListener,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

struct Feed {
    url: String,
    replies: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Feed {
    fn local() -> Self {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        socket.set_nonblocking(true).unwrap();
        let url = format!("http://{}/manifest.json", socket.local_addr().unwrap());
        let replies = Arc::new(Mutex::new(HashMap::<String, Vec<u8>>::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (table, done) = (replies.clone(), stop.clone());
        let worker = thread::spawn(move || {
            while !done.load(Ordering::Relaxed) {
                let Ok((mut stream, _)) = socket.accept() else {
                    thread::sleep(Duration::from_millis(2));
                    continue;
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut line = String::new();
                let mut reader = BufReader::new(&stream);
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                let body = line
                    .split_whitespace()
                    .nth(1)
                    .and_then(|p| table.lock().unwrap().get(p).cloned());
                while !line.trim().is_empty() {
                    line.clear();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        break;
                    }
                }
                let (code, data) = match body {
                    Some(data) => (200, data),
                    None => (404, vec![]),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {code} Response\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    data.len()
                );
                let _ = stream.write_all(&data);
            }
        });
        Self {
            url,
            replies,
            stop,
            worker: Some(worker),
        }
    }
    fn publish(
        &self,
        layout: &ReleaseLayout,
        version: &str,
        files: &[(String, Vec<u8>)],
        format: u32,
    ) {
        let mut table = self.replies.lock().unwrap();
        table.clear();
        let files = files
            .iter()
            .map(|(path, bytes)| {
                let blocks = bytes
                    .chunks(BLOCK)
                    .map(|b| {
                        let digest = hash(b);
                        if format == 2 {
                            let mut encoder = flate2::write::GzEncoder::new(
                                Vec::new(),
                                flate2::Compression::fast(),
                            );
                            encoder.write_all(b).unwrap();
                            table.insert(format!("/blocks/{digest}.gz"), encoder.finish().unwrap());
                        } else {
                            table.insert(format!("/blocks/{digest}"), b.to_vec());
                        }
                        digest
                    })
                    .collect();
                ReleaseFile {
                    path: path.clone(),
                    size: bytes.len() as u64,
                    sha256: hash(bytes),
                    blocks,
                }
            })
            .collect();
        let m = Manifest {
            format,
            product: layout.product.into(),
            target: "windows-x64".into(),
            version: version.into(),
            block_size: BLOCK,
            files,
        };
        table.insert("/manifest.json".into(), serde_json::to_vec(&m).unwrap());
    }
}
impl Drop for Feed {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.worker.take().unwrap().join().unwrap();
    }
}

#[test]
fn direct_retry_only_applies_to_connection_failures_on_official_feeds() {
    use windows::Win32::Networking::WinHttp::{
        ERROR_WINHTTP_CANNOT_CONNECT, ERROR_WINHTTP_SECURE_FAILURE,
    };
    use windows::core::{Error, HRESULT};

    let failure = |code| CheckError::from(Error::from_hresult(HRESULT::from_win32(code)));
    assert!(failure(ERROR_WINHTTP_CANNOT_CONNECT).can_retry_direct());
    assert!(!failure(ERROR_WINHTTP_SECURE_FAILURE).can_retry_direct());
    let feed = Feed::local();
    let denied = check_with_route(&feed.url, "1.0.0", Route::Direct)
        .err()
        .unwrap();
    assert!(!denied.can_retry_direct());
    let missing = check_with_route(&feed.url, "1.0.0", Route::System)
        .err()
        .unwrap();
    assert!(missing.to_string().contains("404"));
    assert!(!missing.can_retry_direct());
}

#[test]
fn unpublished_papersail_feed_can_confirm_but_not_install_a_folio_release() {
    let feed = Feed::local();
    let files = [
        (FOLIO.executable.into(), vec![]),
        (FOLIO.marker.into(), vec![]),
        ("pdfium.dll".into(), vec![]),
        ("vcruntime140.dll".into(), vec![]),
    ];
    feed.publish(&FOLIO, "1.5.0", &files, 2);
    let bytes = feed.replies.lock().unwrap()["/manifest.json"].clone();
    let check = |url, current| {
        read_release(feed_url(url).unwrap(), current, Route::System, |url| {
            if url.as_str() == FOLIO.feed {
                return Ok(bytes.clone());
            }
            Err(CheckError {
                message: "missing".into(),
                retry_direct: false,
                http_status: Some(404),
            })
        })
    };
    assert!(check(CURRENT.feed, "1.5.0").unwrap().is_none());
    assert!(check(CURRENT.feed, "1.4.0").is_err());
    assert!(check("https://example.com/papersail.json", "1.5.0").is_err());
}

#[test]
fn reinstall_repairs_cached_metadata_and_payloads() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    fs::write(root.join("PaperSail.portable"), []).unwrap();
    let feed = Feed::local();
    let files = vec![
        ("PaperSail.exe".into(), vec![12; BLOCK + 3]),
        ("pdfium.dll".into(), vec![33; 150]),
        ("vcruntime140.dll".into(), vec![41; 80]),
        ("PaperSail.portable".into(), vec![]),
    ];
    feed.publish(&CURRENT, "1.1.0", &files, 1);
    let release = || {
        check_with_route(&feed.url, "1.0.0", Route::System)
            .unwrap()
            .unwrap()
    };
    install(release(), root).unwrap();
    let (dir, _) = active_version(root).unwrap();
    let manifest = dir.join("release.json");
    fs::write(&manifest, b"{").unwrap();
    assert!(active_version(root).is_err());
    assert_eq!(install(release(), root).unwrap().1, 0);
    let (_, m) = active_version(root).unwrap();
    verify(&dir, &m).unwrap();

    let dll = dir.join("pdfium.dll");
    fs::remove_file(&dll).unwrap();
    let key = format!("/blocks/{}", hash(&files[1].1));
    feed.replies.lock().unwrap().remove(&key);
    assert!(install(release(), root).is_err());
    assert_eq!(fs::read(dir.join("PaperSail.exe")).unwrap(), files[0].1);
    assert!(!dll.exists());
    feed.publish(&CURRENT, "1.1.0", &files, 1);
    assert_eq!(install(release(), root).unwrap().1, files[1].1.len() as u64);
    let (restored, m) = active_version(root).unwrap();
    assert_eq!(restored, dir);
    verify(&restored, &m).unwrap();
}

#[test]
fn http_update_reuses_blocks_and_bad_download_keeps_the_working_release() {
    let root = tempfile::tempdir().unwrap();
    let feed = Feed::local();
    let mut files = vec![
        ("PaperSail.exe".into(), vec![42; BLOCK + 128]),
        ("pdfium.dll".into(), vec![55; BLOCK]),
        ("vcruntime140.dll".into(), vec![13; 500]),
        ("PaperSail.portable".into(), vec![]),
    ];
    for (path, b) in &files {
        fs::write(root.path().join(path), b).unwrap();
    }
    files[0].1[BLOCK] = 43;
    feed.publish(&CURRENT, "1.1.0", &files, 1);
    assert!(
        check_with_route(&feed.url, "1.1.0", Route::System)
            .unwrap()
            .is_none()
    );
    let release = check_with_route(&feed.url, "1.0.0", Route::System)
        .unwrap()
        .unwrap();
    let stale = check_with_route(&feed.url, "1.0.0", Route::System)
        .unwrap()
        .unwrap();
    let (_, downloaded) = install(release, root.path()).unwrap();
    assert_eq!(downloaded, 128);
    let (dir, m) = active_version(root.path()).unwrap();
    verify(&dir, &m).unwrap();
    assert_eq!(install_root(&dir), root.path());
    assert_eq!(fs::read(dir.join("PaperSail.exe")).unwrap(), files[0].1);
    files[1].1[0] = 56;
    feed.publish(&CURRENT, "1.2.0", &files, 2);
    feed.replies
        .lock()
        .unwrap()
        .insert(format!("/blocks/{}.gz", hash(&files[1].1)), vec![0; BLOCK]);
    assert!(
        install(
            check_with_route(&feed.url, "1.1.0", Route::System)
                .unwrap()
                .unwrap(),
            &dir
        )
        .is_err()
    );
    let (still_active, m) = active_version(root.path()).unwrap();
    assert_eq!(dir, still_active);
    verify(&dir, &m).unwrap();
    feed.publish(&CURRENT, "1.2.0", &files, 2);
    let (_, delta) = install(
        check_with_route(&feed.url, "1.1.0", Route::System)
            .unwrap()
            .unwrap(),
        &dir,
    )
    .unwrap();
    assert!(delta > 0 && delta < BLOCK as u64 / 10);
    let (upgraded, m) = active_version(root.path()).unwrap();
    verify(&upgraded, &m).unwrap();
    assert_eq!(install(stale, root.path()).unwrap(), ("1.2.0".into(), 0));
    assert_eq!(active_version(root.path()).unwrap().0, upgraded);
    assert_eq!(
        fs::read(root.path().join("PaperSail.exe")).unwrap()[BLOCK],
        42
    );
    for bad in [
        "../PaperSail.exe",
        "licenses/../evil.dll",
        "licenses/CON.txt",
        "licenses/file:other",
        "PaperSailData/preferences.json",
    ] {
        assert!(!allowed_path(bad, &CURRENT));
    }
    assert!(feed_url("http://example.com/update.json").is_err());
}

#[test]
fn an_old_launcher_keeps_receiving_compatible_updates_until_reinstalled() {
    for layout in [&FOLIO, &LEGACY] {
        check_previous_launcher(layout);
    }
}

fn check_previous_launcher(layout: &ReleaseLayout) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let feed = Feed::local();
    let legacy_files = [
        (layout.executable.into(), vec![17; 128]),
        (layout.marker.into(), vec![]),
        ("pdfium.dll".into(), vec![12; 128]),
        ("vcruntime140.dll".into(), vec![4; 12]),
    ];
    fs::write(root.join(layout.marker), []).unwrap();
    feed.publish(layout, "1.4.0", &legacy_files, 2);
    let release = || {
        check_with_route(&feed.url, "1.3.3", Route::System)
            .unwrap()
            .unwrap()
    };
    install(release(), root).unwrap();
    let (active, manifest) = active_version(root).unwrap();
    assert!(active.starts_with(root.join(layout.store)));
    assert_eq!(manifest.product, layout.product);
    assert_eq!(install_root(&active), root);
    assert_eq!(launcher_at(root).unwrap(), root.join(layout.executable));
    verify(&active, &manifest).unwrap();

    fs::write(root.join(CURRENT.marker), []).unwrap();
    assert_eq!(launcher_at(root).unwrap(), root.join(CURRENT.executable));
    assert!(install(release(), root).is_err());
    assert!(!root.join(CURRENT.store).exists());
}

#[test]
fn prunes_old_versions_and_uses_fast_launch_verification_with_fallback() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    fs::write(root.join("PaperSail.portable"), []).unwrap();
    let feed = Feed::local();

    for (ver, byte) in [("1.1.0", 1u8), ("1.2.0", 2), ("1.3.0", 3), ("1.4.0", 4)] {
        let files = vec![
            ("PaperSail.exe".into(), vec![byte; 256]),
            ("pdfium.dll".into(), vec![33; 128]),
            ("vcruntime140.dll".into(), vec![41; 64]),
            ("PaperSail.portable".into(), vec![]),
        ];
        feed.publish(&CURRENT, ver, &files, 2);
        let rel = check_with_route(&feed.url, "1.0.0", Route::System)
            .unwrap()
            .unwrap();
        install(rel, root).unwrap();
        std::thread::sleep(Duration::from_millis(15));
    }

    let store = root.join(CURRENT.store);
    let kept: Vec<_> = fs::read_dir(&store)
        .unwrap()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .collect();
    // Active (1.4.0) + at most 1 rollback copy (1.3.0) remain.
    assert_eq!(kept.len(), 2);

    let (active_dir, manifest) = active_version(root).unwrap();
    assert_eq!(manifest.version, "1.4.0");
    let rev = active_dir.file_name().unwrap().to_str().unwrap();
    assert!(fast_verify(&active_dir, rev, &manifest));

    // Deleting the stamp falls back to full SHA-256 verification and regenerates it.
    fs::remove_file(active_dir.join(".verified")).unwrap();
    assert!(!fast_verify(&active_dir, rev, &manifest));
    verify_for_launch(&active_dir, rev, &manifest).unwrap();
    assert!(fast_verify(&active_dir, rev, &manifest));

    // Tampering with a binary invalidates fast_verify and fails verify_for_launch.
    let exe = active_dir.join("PaperSail.exe");
    let mut bytes = fs::read(&exe).unwrap();
    bytes[0] ^= 0xff;
    fs::write(&exe, bytes).unwrap();
    assert!(verify_for_launch(&active_dir, rev, &manifest).is_err());
}

#[test]
fn concurrent_install_reports_progress_and_honors_cancellation() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    fs::write(root.join("PaperSail.portable"), []).unwrap();
    let feed = Feed::local();
    let mut exe = vec![0u8; BLOCK * 3 + 17];
    for (i, chunk) in exe.chunks_mut(BLOCK).enumerate() {
        chunk.fill((i + 1) as u8);
    }
    let files = vec![
        ("PaperSail.exe".into(), exe),
        ("pdfium.dll".into(), vec![55; 128]),
        ("vcruntime140.dll".into(), vec![66; 64]),
        ("PaperSail.portable".into(), vec![]),
    ];
    feed.publish(&CURRENT, "1.1.0", &files, 2);

    let rel = check_with_route(&feed.url, "1.0.0", Route::System)
        .unwrap()
        .unwrap();
    let cancel = AtomicBool::new(false);
    let mut updates = Vec::new();
    let (ver, downloaded) = install_with_progress(rel, root, &cancel, |p| updates.push(p)).unwrap();
    assert_eq!(ver, "1.1.0");
    assert!(downloaded > 0);
    assert!(updates.len() >= 2);
    assert_eq!(
        updates.last().unwrap().completed_blocks,
        updates.last().unwrap().total_blocks
    );

    // Pre-canceled install aborts cleanly without activating a new version.
    feed.publish(
        &CURRENT,
        "1.2.0",
        &[
            ("PaperSail.exe".into(), vec![99; BLOCK + 10]),
            ("pdfium.dll".into(), vec![55; 128]),
            ("vcruntime140.dll".into(), vec![66; 64]),
            ("PaperSail.portable".into(), vec![]),
        ],
        2,
    );
    let rel2 = check_with_route(&feed.url, "1.1.0", Route::System)
        .unwrap()
        .unwrap();
    let cancel2 = AtomicBool::new(true);
    assert!(install_with_progress(rel2, root, &cancel2, |_| {}).is_err());
    assert_eq!(active_version(root).unwrap().1.version, "1.1.0");
}

#[test]
fn signed_release_requires_valid_detached_signature() {
    use windows::Win32::Security::Cryptography::{
        BCRYPT_ALG_HANDLE, BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_P256_ALGORITHM, BCRYPT_FLAGS,
        BCRYPT_KEY_HANDLE, BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS, BCryptCloseAlgorithmProvider,
        BCryptDestroyKey, BCryptExportKey, BCryptFinalizeKeyPair, BCryptGenerateKeyPair,
        BCryptOpenAlgorithmProvider, BCryptSignHash,
    };
    use windows::core::PCWSTR;

    let feed = Feed::local();
    let files = [
        ("PaperSail.exe".into(), vec![1; 64]),
        ("pdfium.dll".into(), vec![2; 64]),
        ("vcruntime140.dll".into(), vec![3; 64]),
        ("PaperSail.portable".into(), vec![]),
    ];
    feed.publish(&CURRENT, "1.6.0", &files, 2);
    let manifest_bytes = feed.replies.lock().unwrap()["/manifest.json"].clone();

    let mut alg = BCRYPT_ALG_HANDLE::default();
    unsafe {
        BCryptOpenAlgorithmProvider(
            &mut alg,
            BCRYPT_ECDSA_P256_ALGORITHM,
            PCWSTR::null(),
            BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
        )
        .ok()
        .unwrap();
    }
    let mut key = BCRYPT_KEY_HANDLE::default();
    unsafe {
        BCryptGenerateKeyPair(alg, &mut key, 256, 0).ok().unwrap();
        BCryptFinalizeKeyPair(key, 0).ok().unwrap();
    }
    let mut blob = [0u8; 72];
    let mut exported = 0u32;
    unsafe {
        BCryptExportKey(
            key,
            None,
            BCRYPT_ECCPUBLIC_BLOB,
            Some(&mut blob),
            &mut exported,
            0,
        )
        .ok()
        .unwrap();
    }
    let mut sec1 = [0u8; 65];
    sec1[0] = 0x04;
    sec1[1..].copy_from_slice(&blob[8..]);

    let digest = Sha256::digest(&manifest_bytes);
    let mut sig = [0u8; 64];
    let mut sig_len = 0u32;
    unsafe {
        BCryptSignHash(
            key,
            None,
            &digest,
            Some(&mut sig),
            &mut sig_len,
            BCRYPT_FLAGS(0),
        )
        .ok()
        .unwrap();
        let _ = BCryptDestroyKey(key);
        let _ = BCryptCloseAlgorithmProvider(alg, 0);
    }

    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let b64 = |data: &[u8]| -> String {
        let mut s = String::new();
        for c in data.chunks(3) {
            let n = (u32::from(c[0]) << 16)
                | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
                | u32::from(*c.get(2).unwrap_or(&0));
            s.push(TABLE[((n >> 18) & 63) as usize] as char);
            s.push(TABLE[((n >> 12) & 63) as usize] as char);
            s.push(if c.len() > 1 {
                TABLE[((n >> 6) & 63) as usize] as char
            } else {
                '='
            });
            s.push(if c.len() > 2 {
                TABLE[(n & 63) as usize] as char
            } else {
                '='
            });
        }
        s
    };
    let pub_b64 = b64(&sec1);
    let sig_b64 = b64(&sig);
    let url = feed_url(&feed.url).unwrap();

    // Missing .sig fails when public key is required.
    assert!(
        read_release_with_key(url.clone(), "1.5.0", Route::System, Some(&pub_b64), |u| {
            feed.replies
                .lock()
                .unwrap()
                .get(u.path())
                .cloned()
                .ok_or_else(|| CheckError {
                    message: "404".into(),
                    retry_direct: false,
                    http_status: Some(404),
                })
        })
        .is_err()
    );

    // Valid .sig succeeds.
    feed.replies
        .lock()
        .unwrap()
        .insert("/manifest.json.sig".into(), sig_b64.into_bytes());
    let ok = read_release_with_key(url, "1.5.0", Route::System, Some(&pub_b64), |u| {
        feed.replies
            .lock()
            .unwrap()
            .get(u.path())
            .cloned()
            .ok_or_else(|| CheckError {
                message: "404".into(),
                retry_direct: false,
                http_status: Some(404),
            })
    })
    .unwrap();
    assert_eq!(ok.unwrap().version(), "1.6.0");
}

#[test]
fn versioned_launchers_redirect_to_newer_active_without_relaunch_loop() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let feed = Feed::local();
    let mut files = vec![
        ("PaperSail.exe".into(), vec![10; 128]),
        ("pdfium.dll".into(), vec![20; 128]),
        ("vcruntime140.dll".into(), vec![30; 64]),
        ("PaperSail.portable".into(), vec![]),
    ];
    for (path, bytes) in &files {
        fs::write(root.join(path), bytes).unwrap();
    }

    feed.publish(&CURRENT, "1.1.0", &files, 2);
    let r1 = check_with_route(&feed.url, "1.0.0", Route::System)
        .unwrap()
        .unwrap();
    install(r1, root).unwrap();
    let (v1_dir, _) = active_version(root).unwrap();

    files[0].1[0] = 11;
    feed.publish(&CURRENT, "1.2.0", &files, 2);
    let r2 = check_with_route(&feed.url, "1.1.0", Route::System)
        .unwrap()
        .unwrap();
    install(r2, &v1_dir).unwrap();
    let (v2_dir, _) = active_version(root).unwrap();
    let expected = v2_dir.join("PaperSail.exe");

    // Launching either the stable root exe or a stale pinned versioned exe redirects to v2.
    assert_eq!(
        active_launch_target(&root.join("PaperSail.exe"), "1.0.0").as_deref(),
        Some(expected.as_path())
    );
    assert_eq!(
        active_launch_target(&v1_dir.join("PaperSail.exe"), "1.1.0").as_deref(),
        Some(expected.as_path())
    );

    // Already running inside the active directory never relaunches itself.
    assert_eq!(
        active_launch_target(&v2_dir.join("PaperSail.exe"), "1.1.0"),
        None
    );
    assert_eq!(
        active_launch_target(&v2_dir.join("PaperSail.exe"), "1.2.0"),
        None
    );
}

#[test]
fn taskbar_identity_targets_the_root_launcher_even_from_versioned_executables() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let root_exe = root.join("PaperSail.exe");
    let versioned_dir = root.join("PaperSailVersions").join("a".repeat(64));
    fs::create_dir_all(&versioned_dir).unwrap();
    let versioned_exe = versioned_dir.join("PaperSail.exe");
    fs::write(&versioned_exe, []).unwrap();

    // Missing marker or root exe yields no packaged taskbar identity.
    assert_eq!(taskbar_identity_for(&root_exe), None);
    fs::write(root.join("PaperSail.portable"), []).unwrap();
    assert_eq!(taskbar_identity_for(&versioned_exe), None);

    fs::write(&root_exe, []).unwrap();
    let expected = TaskbarIdentity {
        app_id: "willimt.PaperSail".into(),
        relaunch_command: format!("\"{}\"", root_exe.display()),
        display_name: "PaperSail".into(),
        icon_resource: format!("{},0", root_exe.display()),
    };
    assert_eq!(taskbar_identity_for(&root_exe).as_ref(), Some(&expected));
    assert_eq!(
        taskbar_identity_for(&versioned_exe).as_ref(),
        Some(&expected)
    );
}

#[test]
fn check_rejects_mismatched_product_and_malformed_pubkey_and_client_checks_origin() {
    let feed = Feed::local();
    let files = [
        (FOLIO.executable.into(), vec![]),
        (FOLIO.marker.into(), vec![]),
        ("pdfium.dll".into(), vec![]),
        ("vcruntime140.dll".into(), vec![]),
    ];
    feed.publish(&FOLIO, "2.0.0", &files, 2);
    let url = feed_url(&feed.url).unwrap();
    let client = http::Client::new(&url, Route::System).unwrap();

    // Product mismatch rejected right during release check when expected product is specified.
    let mismatch = read_release_for_product(
        url.clone(),
        "1.0.0",
        Route::System,
        None,
        Some(CURRENT.product),
        |u| client.get(u, MANIFEST_LIMIT),
    );
    assert!(mismatch.is_err());

    // Malformed public key fails closed before signature fetch.
    feed.publish(
        &CURRENT,
        "2.0.0",
        &[
            (CURRENT.executable.into(), vec![]),
            (CURRENT.marker.into(), vec![]),
            ("pdfium.dll".into(), vec![]),
            ("vcruntime140.dll".into(), vec![]),
        ],
        2,
    );
    let bad_pub = read_release_for_product(
        url.clone(),
        "1.0.0",
        Route::System,
        Some("malformed-base64!"),
        Some(CURRENT.product),
        |u| client.get(u, MANIFEST_LIMIT),
    );
    assert!(bad_pub.is_err());

    // Origin mismatch on chunk client is rejected.
    let other_origin = Url::parse("https://evil.example.com/blocks/abc").unwrap();
    assert!(!client.matches_origin(&other_origin));
    assert!(client.get(&other_origin, 1024).is_err());
}

#[test]
fn rollback_falls_back_when_active_dir_is_corrupt_and_wait_env_round_trips() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    fs::write(root.join("PaperSail.exe"), []).unwrap();
    fs::write(root.join("PaperSail.portable"), []).unwrap();

    let feed = Feed::local();
    let make_files = |tag: &[u8]| {
        vec![
            ("PaperSail.exe".into(), tag.to_vec()),
            ("PaperSail.portable".into(), vec![]),
            ("pdfium.dll".into(), b"pdfium".to_vec()),
            ("vcruntime140.dll".into(), b"vcrt".to_vec()),
        ]
    };

    feed.publish(&CURRENT, "1.1.0", &make_files(b"v1.1"), 2);
    let r1 = check_with_route(&feed.url, "1.0.0", Route::System)
        .unwrap()
        .unwrap();
    install(r1, root).unwrap();
    let (v1_dir, _) = active_version(root).unwrap();

    feed.publish(&CURRENT, "1.2.0", &make_files(b"v1.2"), 2);
    let r2 = check_with_route(&feed.url, "1.1.0", Route::System)
        .unwrap()
        .unwrap();
    install(r2, root).unwrap();
    let (v2_dir, _) = active_version(root).unwrap();

    // Corrupt active v1.2 payload so verification fails; launcher must fall back to v1.1.
    fs::write(v2_dir.join("PaperSail.exe"), b"tampered").unwrap();
    assert_eq!(
        active_launch_target(&root.join("PaperSail.exe"), "1.0.0").as_deref(),
        Some(v1_dir.join("PaperSail.exe").as_path())
    );

    let encoded = encode_wait_env_value(4242, Some(123456789));
    assert_eq!(
        parse_wait_env_value(&encoded),
        Some((4242, Some(123456789)))
    );
    assert_eq!(parse_wait_env_value("4242"), Some((4242, None)));
}
