use super::*;
use serde_json::{json, Value};
use tauri::test::{mock_app, mock_builder, mock_context, noop_assets};

// Tauri CLI 签名的纯文本样本，仅保留公钥和签名。测试不发请求，不运行安装器。
const CONTENT: &[u8] = b"Desktop Kit signed test content";

fn fixture() -> (UpdateSession, Value) {
    let signed: Value = serde_json::from_str(include_str!("test-signature.json")).unwrap();
    let mut context = mock_context(noop_assets());
    context.config_mut().plugins.0.insert(
        "updater".into(),
        json!({
            "endpoints": ["https://updates.example.invalid/latest"],
            "pubkey": signed["pubkey"],
            "requireSignedVersion": true
        }),
    );
    let app = mock_builder().build(context).unwrap();
    let session = UpdateSession::register(app.handle()).unwrap().unwrap();
    let manifest = json!({
        "version": signed["version"],
        "url": "https://updates.example.invalid/package",
        "signature": signed["signature"],
    });
    (session, manifest)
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
    *session.state() = State::Ready(Box::new(update), CONTENT.to_vec());
    assert_eq!(session.install(|| false), Err(Error::Unsaved));
    assert_eq!(session.status().phase, Phase::Ready);
    assert_eq!(session.status().downloaded, CONTENT.len() as u64);
    session.discard().unwrap();
    assert_eq!(session.status().phase, Phase::Idle);
    assert_eq!(session.status().downloaded, 0);
    assert_eq!(session.discard(), Err(Error::InvalidState));
}
