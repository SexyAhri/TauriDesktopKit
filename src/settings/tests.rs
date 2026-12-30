use super::*;
use serde::Deserialize;
use serde_json::json;

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Prefs {
    compact: bool,
    language: String,
}

fn file(path: &Path) -> SettingsFile<Prefs> {
    SettingsFile::new(
        path,
        &[
            |mut data| {
                data["compact"] = data.get("dense").cloned().ok_or("missing dense")?;
                data.as_object_mut().unwrap().remove("dense");
                Ok(data)
            },
            |mut data| {
                data["language"] = json!("system");
                Ok(data)
            },
        ],
    )
    .with_validation(|prefs: &Prefs| match prefs.language.as_str() {
        "" | "system" | "zh" | "en" => Ok(()),
        _ => Err("unsupported language"),
    })
}

fn english() -> Prefs {
    Prefs {
        language: "en".into(),
        compact: true,
    }
}

#[test]
fn migrates_in_memory_backs_up_original_and_can_undo_restore() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prefs.json");
    let file = file(&path);
    let missing = file.load().unwrap();
    assert_eq!(missing.source_version(), None);
    assert!(!path.exists());
    assert!(file.preview_restore().unwrap().is_none());
    let legacy = b"{ \"dense\": true }\r\n";
    fs::write(&path, legacy).unwrap();
    let old = file.load().unwrap();
    assert_eq!(old.source_version(), Some(0));
    assert_eq!(old.value().language, "system");
    assert!(old.value().compact);
    assert_eq!(fs::read(&path).unwrap(), legacy);
    assert!(!file.backup.exists());
    let written = file.save(&old, &english()).unwrap();
    assert_eq!(written.source_version(), Some(2));
    assert_eq!(fs::read(&file.backup).unwrap(), legacy);
    file.save(&written, &english()).unwrap();
    assert_eq!(fs::read(&file.backup).unwrap(), legacy);
    let point = file.preview_restore().unwrap().unwrap();
    assert!(!point.current_is_damaged());
    assert_eq!(point.backup().value(), old.value());
    let recovered = file.restore(&point).unwrap();
    assert!(recovered.preserved.is_none());
    assert_eq!(recovered.snapshot.value(), old.value());
    assert_eq!(file.load().unwrap().source_version(), Some(2));
    let reverse = file.preview_restore().unwrap().unwrap();
    file.restore(&reverse).unwrap();
    assert_eq!(*file.load().unwrap().value(), english());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn only_missing_steps_run_and_failures_preserve_both_files() {
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir.path().join("prefs.json"));
    fs::write(&file.path, r#"{"$kitVersion":1,"data":{"compact":true}}"#).unwrap();
    assert_eq!(file.load().unwrap().value().language, "system");
    fs::write(&file.backup, r#"{"dense":false}"#).unwrap();
    for (input, code) in [
        (r#"{"compact":true}"#, "settings.migration"),
        (r#"{"$kitVersion":3,"data":null}"#, "settings.newer"),
        (r#"{"$kitVersion":3}"#, "settings.newer"),
        (r#"{"$kitVersion":-1,"data":false}"#, "settings.format"),
        (
            r#"{"$kitVersion":2,"data":{"language":"zz","compact":true}}"#,
            "settings.validation",
        ),
        ("{", "settings.format"),
    ] {
        fs::write(&file.path, input).unwrap();
        assert_eq!(file.load().err().unwrap().code(), code);
        if matches!(code, "settings.newer" | "settings.migration") {
            assert_eq!(file.preview_restore().err().unwrap().code(), code);
        }
        assert_eq!(fs::read_to_string(&file.path).unwrap(), input);
        assert_eq!(
            fs::read_to_string(&file.backup).unwrap(),
            r#"{"dense":false}"#
        );
    }
}

#[test]
fn corrupt_original_is_preserved_and_bad_backup_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir.path().join("prefs.json"));
    fs::write(&file.path, [0xFF, 0x01]).unwrap();
    fs::write(&file.backup, "broken").unwrap();
    assert_eq!(
        file.preview_restore().err().unwrap().code(),
        "settings.format"
    );
    let good = r#"{"dense":true}"#;
    fs::write(&file.backup, good).unwrap();
    let point = file.preview_restore().unwrap().unwrap();
    assert!(point.current_is_damaged());
    let recovered = file.restore(&point).unwrap();
    assert_eq!(
        fs::read(recovered.preserved.unwrap()).unwrap(),
        [0xFF, 0x01]
    );
    assert!(file.load().unwrap().value().compact);
    assert_eq!(fs::read_to_string(&file.backup).unwrap(), good);
}

#[test]
fn failed_validation_and_external_changes_never_replace_unseen_data() {
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir.path().join("prefs.json"));
    let initial = file.load().unwrap();
    let mut bad = english();
    bad.language = "zz".into();
    assert!(matches!(
        file.save(&initial, &bad),
        Err(Error::Validation(_))
    ));
    assert!(!file.path.exists());
    let first = file.save(&initial, &english()).unwrap();
    assert!(matches!(
        file.save(&initial, &Prefs::default()),
        Err(Error::Changed)
    ));
    file.save(&first, &Prefs::default()).unwrap();
    let point = file.preview_restore().unwrap().unwrap();
    fs::write(&file.backup, r#"{"dense":true}"#).unwrap();
    assert!(matches!(file.restore(&point), Err(Error::Changed)));
    let point = file.preview_restore().unwrap().unwrap();
    fs::write(&file.path, "new external file").unwrap();
    assert!(matches!(file.restore(&point), Err(Error::Changed)));
    assert_eq!(fs::read_to_string(&file.path).unwrap(), "new external file");
}

#[test]
fn backup_write_failure_does_not_replace_current() {
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir.path().join("prefs.json"));
    let current = file.save(&file.load().unwrap(), &english()).unwrap();
    fs::create_dir(&file.backup).unwrap();
    assert!(matches!(
        file.save(&current, &Prefs::default()),
        Err(Error::Io(_))
    ));
    assert_eq!(*file.load().unwrap().value(), english());
}

#[cfg(windows)]
#[test]
fn a_locked_restore_destination_leaves_the_previewed_backup_intact() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir.path().join("prefs.json"));
    let first = file.save(&file.load().unwrap(), &english()).unwrap();
    file.save(&first, &Prefs::default()).unwrap();
    let point = file.preview_restore().unwrap().unwrap();
    let _locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&file.path)
        .unwrap();
    assert!(matches!(file.restore(&point), Err(Error::Io(_))));
    assert_eq!(*file.load().unwrap().value(), Prefs::default());
    assert_eq!(
        *file.preview_restore().unwrap().unwrap().backup().value(),
        english()
    );
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}
