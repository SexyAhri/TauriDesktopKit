use super::*;
use serde_json::{json, Value};
use tauri::test::{mock_app, mock_builder, mock_context, noop_assets};

// Tauri CLI 签名的纯文本样本，仅保留公钥和签名。取消测试仅访问本机回环地址，不运行安装器。
const CONTENT: &[u8] = b"Desktop Kit signed test content";

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
#[test]
#[ignore = "requires a locally built and signed Windows release"]
fn release_bundle() {
    use std::{env, fs, path::PathBuf};

    let root = PathBuf::from(env::var_os("DESKTOP_KIT_UPDATE_DIST").unwrap());
    let pubkey = env::var("DESKTOP_KIT_UPDATE_PUBLIC_KEY").unwrap();
    let manifest: Value =
        serde_json::from_slice(&fs::read(root.join("latest.json")).unwrap()).unwrap();
    let mut context = mock_context(noop_assets());
    context.package_info_mut().version = "0.0.0".parse().unwrap();
    context.config_mut().plugins.0.insert(
        "updater".into(),
        json!({
            "endpoints": ["https://github.com/example/check/releases/latest/download/latest.json"],
            "pubkey": pubkey.trim(),
            "requireSignedVersion": true
        }),
    );
    let app = mock_builder().build(context).unwrap();
    let session = UpdateSession::register(app.handle()).unwrap().unwrap();
    let update = session.updater.restore_update(manifest).unwrap().unwrap();
    assert!(session.transport.accepts(&update.download_url));
    let path = root.join(format!(
        "DesktopKit-v{}-windows-x64-setup.exe",
        update.version
    ));
    let mut bytes = fs::read(path).unwrap();
    update.verify(&bytes).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    assert!(update.verify(&bytes).is_err());
}

fn fixture() -> (UpdateSession, Value) {
    fixture_at("https://updates.example.invalid")
}

fn fixture_at(origin: &str) -> (UpdateSession, Value) {
    let signed: Value = serde_json::from_str(include_str!("test-signature.json")).unwrap();
    let mut context = mock_context(noop_assets());
    context.package_info_mut().version = "0.1.0".parse().unwrap();
    context.config_mut().plugins.0.insert(
        "updater".into(),
        json!({
            "endpoints": [format!("{origin}/latest")],
            "pubkey": signed["pubkey"],
            "requireSignedVersion": true
        }),
    );
    let app = mock_builder().build(context).unwrap();
    let session = UpdateSession::register(app.handle()).unwrap().unwrap();
    let manifest = json!({
        "version": signed["version"],
        "url": format!("{origin}/package"),
        "signature": signed["signature"],
    });
    (session, manifest)
}

#[cfg(debug_assertions)]
#[test]
fn dropping_check_or_download_releases_the_session() {
    use std::{future::Future, net::TcpListener, task::Poll};
    // A local, intentionally unanswered endpoint keeps each operation pending.
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let (session, manifest) = fixture_at(&format!("http://{}", server.local_addr().unwrap()));
    tauri::async_runtime::block_on(async {
        async fn abort(future: impl Future) {
            let mut future = std::pin::pin!(future);
            std::future::poll_fn(|cx| {
                assert!(future.as_mut().poll(cx).is_pending());
                Poll::Ready(())
            })
            .await;
        }
        abort(session.check()).await;
        assert_eq!(session.status().phase, Phase::Cancelled);
        abort(session.check()).await;
        let update = session.updater.restore_update(manifest).unwrap().unwrap();
        *session.state() = State::Available(Box::new(update));
        abort(session.download()).await;
        assert_eq!(session.status().phase, Phase::Cancelled);
        abort(session.check()).await;
    });
}

#[test]
fn absent_config_is_inactive() {
    let app = mock_app();
    assert!(UpdateSession::register(app.handle()).unwrap().is_none());
}

#[test]
fn requires_secure_endpoints_and_version_policy() {
    let mut config = Config {
        endpoints: vec!["https://updates.example.invalid/latest".parse().unwrap()],
        pubkey: "key".into(),
        require_signed_version: true,
        ..Default::default()
    };
    assert_eq!(Transport::validate(&config), Ok(Transport::Https));
    for url in [
        "http://example.invalid/data",
        "https://user@example.invalid/data",
        "file:///update",
    ] {
        assert!(!Transport::Https.accepts(&url.parse().unwrap()));
    }
    config.require_signed_version = false;
    assert_eq!(Transport::validate(&config), Err(Error::Configuration));
    config.require_signed_version = true;
    config.allow_downgrades = true;
    assert_eq!(Transport::validate(&config), Err(Error::Configuration));
    config.allow_downgrades = false;
    config.dangerous_accept_invalid_certs = true;
    assert_eq!(Transport::validate(&config), Err(Error::Configuration));
    config.dangerous_accept_invalid_certs = false;
    config
        .endpoints
        .push("http://example.invalid/latest".parse().unwrap());
    assert_eq!(Transport::validate(&config), Err(Error::Transport));
}

#[test]
fn local_development_never_allows_arbitrary_http_sources() {
    let config = Config {
        endpoints: vec!["http://127.0.0.1:43001/latest".parse().unwrap()],
        pubkey: "key".into(),
        require_signed_version: true,
        ..Default::default()
    };
    #[cfg(debug_assertions)]
    {
        let local = Transport::validate(&config).unwrap();
        assert!(local.accepts(&"http://127.0.0.1:43001/test".parse().unwrap()));
        assert!(!local.accepts(&"http://127.0.0.1:43002/test".parse().unwrap()));
        assert!(!local.accepts(&"http://example.invalid:43001/test".parse().unwrap()));
    }
    #[cfg(not(debug_assertions))]
    assert_eq!(Transport::validate(&config), Err(Error::Transport));
}

#[test]
fn cancelling_blocks_a_late_result_and_allows_retry() {
    let mut state = State::Idle;
    let mut receiver = state.start_check().unwrap();
    assert!(matches!(state.start_check(), Err(Error::InvalidState)));
    state.cancel().unwrap();
    assert_eq!(receiver.try_recv(), Ok(()));
    state.finish(Ok(State::Current)).unwrap();
    assert_eq!(state.status().phase, Phase::Cancelled);
    let _retry = state.start_check().unwrap();
    assert_eq!(state.finish(Err(Error::Check)), Err(Error::Check));
    assert_eq!(state.status().error, Some(Error::Check));
    assert!(state.start_check().is_ok());
    assert_eq!(State::Installing.cancel(), Err(Error::InvalidState));
}

#[test]
fn signed_content_and_announced_version_must_both_match() {
    let (session, mut manifest) = fixture();
    let update = session
        .updater
        .restore_update(manifest.clone())
        .unwrap()
        .unwrap();
    update.verify(CONTENT).unwrap();
    assert_eq!(
        download_error(update.verify(b"altered").unwrap_err()),
        Error::Signature
    );
    manifest["version"] = json!("0.3.2");
    let wrong_version = session
        .updater
        .restore_update(manifest.clone())
        .unwrap()
        .unwrap();
    assert_eq!(
        download_error(wrong_version.verify(CONTENT).unwrap_err()),
        Error::Signature
    );
    manifest["version"] = json!("0.0.1");
    assert!(session.updater.restore_update(manifest).unwrap().is_none());
}

#[test]
fn unsaved_work_preserves_verified_bytes_until_discarded() {
    let (session, manifest) = fixture();
    let update = session.updater.restore_update(manifest).unwrap().unwrap();
    update.verify(CONTENT).unwrap();
    *session.state() = State::Ready(Box::new(update), Arc::new(CONTENT.to_vec()));
    assert_eq!(session.install(|| false), Err(Error::Unsaved));
    assert_eq!(session.status().phase, Phase::Ready);
    assert_eq!(session.status().downloaded, CONTENT.len() as u64);
    session.discard().unwrap();
    assert_eq!(session.status().phase, Phase::Idle);
    assert_eq!(session.status().downloaded, 0);
    assert_eq!(session.discard(), Err(Error::InvalidState));
}

fn ready_session() -> UpdateSession {
    let (session, mut manifest) = fixture();
    manifest["notes"] = json!("online only");
    let update = session.updater.restore_update(manifest).unwrap().unwrap();
    update.verify(CONTENT).unwrap();
    *session.state() = State::Ready(Box::new(update), Arc::new(CONTENT.to_vec()));
    session
}

#[test]
fn installer_failure_keeps_verified_bytes_for_explicit_retry() {
    let session = ready_session();
    let result = session.handoff(
        || true,
        |update, bytes| {
            update.verify(bytes).unwrap();
            assert_eq!(session.status().phase, Phase::Installing);
            Err(Error::Install)
        },
    );
    assert_eq!(result, Err(Error::Install));
    assert_eq!(session.status().phase, Phase::Ready);
    session
        .handoff(
            || true,
            |_, bytes| {
                assert_eq!(bytes, CONTENT);
                Ok(())
            },
        )
        .unwrap();
    assert_eq!(session.status().phase, Phase::Installed);
}

#[cfg(feature = "update-cache")]
#[test]
fn restart_verifies_cached_bytes_version_and_origin_without_network() {
    use std::fs;
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("update.bin");
    let cache = UpdateCache::new(&path);
    let (session, _) = fixture();
    assert!(!cache.restore(&session).unwrap());
    assert!(matches!(cache.save(&session), Err(CacheError::State)));
    cache.save(&ready_session()).unwrap();
    let valid = fs::read(&path).unwrap();
    assert!(cache.restore(&session).unwrap());
    assert_eq!(session.status().phase, Phase::Ready);
    assert!(session.status().notes.is_none());
    assert!(matches!(cache.restore(&session), Err(CacheError::State)));
    tauri::async_runtime::block_on(session.on_launch(LaunchPolicy::Download)).unwrap();
    assert_eq!(session.status().phase, Phase::Ready);
    cache.discard(&session).unwrap();
    assert!(!path.exists());
    assert_eq!(session.status().phase, Phase::Idle);
    let mut tampered = valid.clone();
    *tampered.last_mut().unwrap() ^= 1;
    fs::write(&path, &tampered).unwrap();
    assert!(matches!(
        cache.restore(&session),
        Err(CacheError::Signature)
    ));
    assert_eq!(session.status().phase, Phase::Idle);
    let mut changed = valid.clone();
    let pos = changed.windows(5).position(|v| v == b"0.3.1").unwrap();
    changed[pos..pos + 5].copy_from_slice(b"0.3.2");
    fs::write(&path, &changed).unwrap();
    assert!(matches!(
        cache.restore(&session),
        Err(CacheError::Signature)
    ));
    changed[pos..pos + 5].copy_from_slice(b"0.0.1");
    fs::write(&path, &changed).unwrap();
    assert!(!cache.restore(&session).unwrap());
    assert!(!path.exists());
    let mut bad_url = valid.clone();
    let pos = bad_url.windows(8).position(|v| v == b"https://").unwrap();
    bad_url[pos..pos + 8].copy_from_slice(b"http://a");
    fs::write(&path, &bad_url).unwrap();
    assert!(matches!(
        cache.restore(&session),
        Err(CacheError::Transport)
    ));
    let mut bad_header = valid[..16].to_vec();
    bad_header[8..].copy_from_slice(&u64::MAX.to_le_bytes());
    fs::write(&path, bad_header).unwrap();
    assert!(matches!(cache.restore(&session), Err(CacheError::Format)));
    fs::write(&path, &valid[..8]).unwrap();
    assert!(matches!(cache.restore(&session), Err(CacheError::Format)));
    cache.clear().unwrap();
    cache.clear().unwrap();
}

#[cfg(debug_assertions)]
#[test]
fn launch_modes_only_check_or_download_once_and_never_install() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };
    for (policy, expected, requests) in [
        (LaunchPolicy::Manual, Phase::Idle, 0),
        (LaunchPolicy::Check, Phase::Available, 1),
        (LaunchPolicy::Download, Phase::Ready, 2),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let (session, manifest) = fixture_at(&format!("http://{}", listener.local_addr().unwrap()));
        let serve = thread::spawn(move || {
            let body = serde_json::to_vec(&manifest).unwrap();
            for i in 0..requests {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut data = [0; 4096];
                assert!(stream.read(&mut data).unwrap() > 0);
                let payload = if i == 0 { &body[..] } else { CONTENT };
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", payload.len()).unwrap();
                stream.write_all(payload).unwrap();
            }
        });
        tauri::async_runtime::block_on(session.on_launch(policy)).unwrap();
        serve.join().unwrap();
        assert_eq!(session.status().phase, expected);
        tauri::async_runtime::block_on(session.on_launch(policy)).unwrap();
        assert_eq!(session.status().phase, expected);
    }
}
