//! Local encryption surrounds the existing signed save container. Cloud payloads
//! stay portable JSON and retain their independent server verification.
use hearken_seal::{Opened, Tamper, Vault};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

fn name(path: &Path) -> io::Result<&str> {
    path.file_name().and_then(|n| n.to_str()).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "The career has no valid file name.",
        )
    })
}

fn vault(path: &Path) -> Vault {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    #[cfg(test)]
    let key = TEST_KEY
        .with(|k| k.borrow().clone())
        .or_else(hearken_seal::build_key);
    #[cfg(not(test))]
    let key = hearken_seal::build_key();
    Vault::with_key(parent, key).with_witnesses(vec![parent.join(".freight-fate-sealed")])
}

/// Read without moving or rewriting a locked, forged, or inaccessible career.
/// A genuine legacy container still passes the existing HMAC checks before import.
pub fn read(path: &Path) -> io::Result<(Vec<u8>, bool)> {
    match vault(path).read(name(path)?) {
        Opened::Sealed(bytes) | Opened::Plain(bytes) => Ok((bytes, false)),
        Opened::Legacy(bytes) => Ok((bytes, true)),
        Opened::Missing => Err(io::Error::new(io::ErrorKind::NotFound, "Career not found.")),
        Opened::Locked => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "This copy of the game cannot open this career. Use a released version of Freight Fate.",
        )),
        Opened::Tampered(reason) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            refusal(reason),
        )),
        Opened::Failed(error) => {
            log::warn!("Could not read career {}: {error}", path.display());
            Err(io::Error::new(error.kind(), "The career file was left unchanged. Try again; if it still fails, use Report a problem."))
        },
    }
}

/// The spoken refusal of a career the seal will not vouch for, one full line
/// per reason so each can be translated whole.
///
/// `Unsealed` is a plain file in a folder this game has already sealed: most
/// often a career made by 1.9.5 or earlier, copied in after an upgrade, which
/// cannot be told from a hand-edited one.
fn refusal(reason: Tamper) -> &'static str {
    match reason {
        Tamper::Unsealed => {
            "This career was saved by version 1.9.5 or earlier, or was edited, \
             and cannot be verified. Under Online, restore a cloud backup."
        }
        Tamper::Forged => {
            "This career file does not match what the game saved and cannot be \
             verified. Under Online, restore a cloud backup."
        }
    }
}

/// Check before a cloud restore moves an existing file out of the way.
pub fn ensure_writable(path: &Path) -> io::Result<()> {
    if matches!(vault(path).read(name(path)?), Opened::Locked) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "This build cannot replace a sealed career. Use the released game.",
        ));
    }
    Ok(())
}

/// Delete only through the same key-aware storage boundary as writing.
pub fn remove(path: &Path) -> io::Result<()> {
    vault(path).remove(name(path)?)
}

/// Vault writes atomically, keeps a legacy backup, and refuses unsealed developer
/// builds permission to overwrite a release's sealed career.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    vault(path).write(name(path)?, bytes)
}

/// What a save scan renames a career it cannot decode to: `X.ffsave.invalid`,
/// then `.invalid1`, `.invalid2` ([`super::signing::quarantine`]).
const SET_ASIDE: &str = ".invalid";
/// The first bytes of every sealed file.
const SEALED_MAGIC: &[u8; 4] = b"HKSL";

fn starts_sealed(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 4];
    std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut head))
        .is_ok()
        && &head == SEALED_MAGIC
}

/// Bring back sealed careers that an older release set aside.
///
/// A release from before sealing (1.9.5 and earlier) cannot decode a sealed
/// career, so its save scan renames the file to `X.ffsave.invalid`. One start
/// of such a release on this saves folder would leave this build with no
/// careers to list. A set-aside sealed file goes back under its own name when
/// no career holds that name and the file opens there; anything else stays
/// exactly where it is. Returns how many came back.
pub fn restore_set_aside(dir: &Path) -> usize {
    let mut restored = 0;
    for (career, aside) in set_aside_candidates(dir) {
        let home = dir.join(&career);
        if let Err(e) = std::fs::rename(&aside, &home) {
            log::warn!("Could not bring back {}: {e}", aside.display());
            continue;
        }
        // The seal covers the file's name, so it can only be judged in place.
        let opens = read(&home).is_ok_and(|(bytes, _)| super::decode_save_bytes(&bytes).is_ok());
        if opens {
            log::info!(
                "Brought back {career}, which an older version had set aside as {}",
                aside.display()
            );
            restored += 1;
        } else if let Err(e) = std::fs::rename(&home, &aside) {
            log::warn!("Could not put {} back aside: {e}", home.display());
        }
    }
    restored
}

pub(super) fn set_aside_candidates(dir: &Path) -> Vec<(String, PathBuf)> {
    if !vault(&dir.join("career")).is_sealing() {
        // A build without the key could not open one, so it moves nothing.
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    // The newest set-aside copy of each career file name.
    let mut newest: HashMap<String, (SystemTime, PathBuf)> = HashMap::new();
    for aside in entries.flatten().map(|entry| entry.path()) {
        let Some(file_name) = aside.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some((career, counter)) = file_name.rsplit_once(SET_ASIDE) else {
            continue;
        };
        if !career.ends_with(super::SAVE_SUFFIX)
            || !counter.bytes().all(|b| b.is_ascii_digit())
            || dir.join(career).exists()
            || !starts_sealed(&aside)
        {
            continue;
        }
        let modified = aside
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        if newest.get(career).is_none_or(|(seen, _)| modified > *seen) {
            newest.insert(career.to_string(), (modified, aside));
        }
    }
    newest
        .into_iter()
        .map(|(career, (_, aside))| (career, aside))
        .collect()
}

#[cfg(test)]
thread_local! {
    static TEST_KEY: std::cell::RefCell<Option<hearken_seal::Key>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::profile::{decode_save_bytes, encode_save_bytes, origin, Profile};
    struct KeyGuard;
    impl Drop for KeyGuard {
        fn drop(&mut self) {
            TEST_KEY.with(|k| *k.borrow_mut() = None);
        }
    }
    fn sealing() -> KeyGuard {
        TEST_KEY.with(|k| *k.borrow_mut() = Some(hearken_seal::Key::from_bytes([37; 32])));
        KeyGuard
    }

    fn old_sealed(name: &str, spent: f64) -> (PathBuf, Profile) {
        let mut profile = Profile::named(name);
        profile.created_line = "1.9".into();
        profile.spend(spent);
        let dir = super::super::data_dir().join("profiles");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{name}.ffsave"));
        write(&path, &encode_save_bytes(&profile.to_dict())).unwrap();
        (path, profile)
    }

    #[test]
    fn recoverable_set_aside_copies_the_newest_without_changing_the_sources() {
        use crate::models::profile::{copy_forward_1_9_careers, find_save_path};
        crate::models::profile::tests::with_data_dir(|root| {
            let _key = sealing();
            let (home, _) = old_sealed("Recovered", 123.0);
            let first = home.with_extension("ffsave.invalid");
            std::fs::rename(&home, &first).unwrap();
            let (_, expected) = old_sealed("Recovered", 456.0);
            let newest = home.with_extension("ffsave.invalid2");
            std::fs::rename(&home, &newest).unwrap();
            std::fs::File::options()
                .write(true)
                .open(&first)
                .unwrap()
                .set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(100))
                .unwrap();
            let original_names = [&first, &newest];
            let before: Vec<_> = original_names
                .iter()
                .map(|p| std::fs::read(p).unwrap())
                .collect();
            let witness = root.join("profiles/.freight-fate-sealed");
            let witness_before = std::fs::read(&witness).unwrap();
            assert_eq!(copy_forward_1_9_careers().unwrap(), 1);
            let imported = find_save_path("Recovered").unwrap();
            let loaded = Profile::load(&imported).unwrap();
            assert_eq!(loaded.created_line, "2.0");
            assert_eq!(loaded.money(), expected.money());
            assert_eq!(
                imported.metadata().unwrap().modified().unwrap(),
                newest.metadata().unwrap().modified().unwrap()
            );
            assert_eq!(copy_forward_1_9_careers().unwrap(), 0);
            loaded.delete();
            assert_eq!(copy_forward_1_9_careers().unwrap(), 0);
            for (path, bytes) in original_names.into_iter().zip(before) {
                assert_eq!(std::fs::read(path).unwrap(), bytes);
            }
            assert!(!home.exists());
            assert_eq!(std::fs::read(&witness).unwrap(), witness_before);
            assert_eq!(std::fs::read_dir(root.join("profiles")).unwrap().count(), 3);
        });
    }

    #[test]
    fn set_aside_files_that_would_not_recover_are_not_copied() {
        use crate::models::profile::{copy_forward_1_9_careers, find_save_path};
        for case in [
            "Plain",
            "Tampered",
            "WrongName",
            "Undecodable",
            "NoKey",
            "BadSuffix",
            "NewestBad",
        ] {
            crate::models::profile::tests::with_data_dir(|root| {
                let _key = sealing();
                let (home, profile) = old_sealed(case, 123.0);
                let aside = if case == "WrongName" {
                    home.with_file_name("Other.ffsave.invalid")
                } else if case == "BadSuffix" {
                    home.with_extension("ffsave.invalidx")
                } else {
                    home.with_extension("ffsave.invalid")
                };
                std::fs::rename(&home, &aside).unwrap();
                match case {
                    "Plain" => {
                        std::fs::write(&aside, encode_save_bytes(&profile.to_dict())).unwrap()
                    }
                    "Tampered" => {
                        let mut bytes = std::fs::read(&aside).unwrap();
                        *bytes.last_mut().unwrap() ^= 1;
                        std::fs::write(&aside, bytes).unwrap();
                    }
                    "Undecodable" => {
                        write(&home, b"not a save").unwrap();
                        std::fs::rename(&home, &aside).unwrap();
                    }
                    "NoKey" => TEST_KEY.with(|k| *k.borrow_mut() = None),
                    "NewestBad" => {
                        std::fs::File::options()
                            .write(true)
                            .open(&aside)
                            .unwrap()
                            .set_modified(
                                SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(100),
                            )
                            .unwrap();
                        let bad = home.with_extension("ffsave.invalid1");
                        std::fs::write(bad, b"HKSLbroken").unwrap();
                    }
                    _ => {}
                }
                let originals: Vec<_> = std::fs::read_dir(root.join("profiles"))
                    .unwrap()
                    .map(|entry| {
                        let path = entry.unwrap().path();
                        let bytes = std::fs::read(&path).unwrap();
                        (path, bytes)
                    })
                    .collect();
                assert_eq!(copy_forward_1_9_careers().unwrap(), 0, "{case}");
                assert!(find_save_path(case).is_none(), "{case}");
                assert!(!home.exists(), "{case}");
                for (path, bytes) in originals {
                    assert_eq!(std::fs::read(path).unwrap(), bytes, "{case}");
                }
            });
        }
    }

    #[test]
    fn normal_career_takes_precedence_over_a_set_aside_copy() {
        use crate::models::profile::{copy_forward_1_9_careers, find_save_path};
        crate::models::profile::tests::with_data_dir(|_| {
            let _key = sealing();
            let (home, _) = old_sealed("Normal", 123.0);
            let aside = home.with_extension("ffsave.invalid");
            std::fs::rename(&home, &aside).unwrap();
            let (_, expected) = old_sealed("Normal", 456.0);
            let before = std::fs::read(&aside).unwrap();
            let normal_before = std::fs::read(&home).unwrap();
            assert_eq!(copy_forward_1_9_careers().unwrap(), 1);
            let loaded = Profile::load(&find_save_path("Normal").unwrap()).unwrap();
            assert_eq!(loaded.money(), expected.money());
            assert_eq!(std::fs::read(&aside).unwrap(), before);
            assert_eq!(std::fs::read(&home).unwrap(), normal_before);
        });
    }

    #[test]
    fn sealed_1_9_7_copies_forward_once_and_the_original_still_verifies() {
        use crate::models::profile::{
            copy_forward_1_9_careers, find_save_path, is_signature_valid, SAVE_VERSION,
        };
        crate::models::profile::tests::with_data_dir(|root| {
            let _key = sealing();
            let mut original = Profile::named("Old Driver");
            original.created_line = "1.9".into();
            original.spend(321.0);
            original.achievements = vec!["first_delivery".into()];
            let data = original.to_dict();
            assert_eq!(SAVE_VERSION, 11);
            assert_eq!(data["version"], 11);
            let dir = root.join("profiles");
            std::fs::create_dir_all(&dir).unwrap();
            let old = dir.join("Old Driver.ffsave");
            write(&old, &encode_save_bytes(&data)).unwrap();
            let before = std::fs::read(&old).unwrap();
            let witness = std::fs::read(dir.join(".freight-fate-sealed")).unwrap();
            assert!(before.starts_with(b"HKSL"));
            assert_eq!(copy_forward_1_9_careers().unwrap(), 1);
            let new = find_save_path("Old Driver").unwrap();
            assert_eq!(new, root.join("2.0/profiles/Old Driver.ffsave"));
            let bytes = std::fs::read(&new).unwrap();
            assert!(bytes.starts_with(b"HKSL"));
            assert!(new.parent().unwrap().join(".freight-fate-sealed").exists());
            let mut loaded = Profile::load(&new).unwrap();
            assert_eq!(loaded.created_line, "2.0");
            assert_eq!(loaded.money(), original.money());
            assert_eq!(loaded.achievements, original.achievements);
            loaded.spend(50.0);
            loaded.save().unwrap();
            let newer = std::fs::read(&new).unwrap();
            assert_eq!(copy_forward_1_9_careers().unwrap(), 0);
            assert_eq!(std::fs::read(&new).unwrap(), newer);
            loaded.delete();
            assert_eq!(copy_forward_1_9_careers().unwrap(), 0);
            assert!(find_save_path("Old Driver").is_none());
            assert_eq!(std::fs::read(&old).unwrap(), before);
            assert_eq!(
                std::fs::read(dir.join(".freight-fate-sealed")).unwrap(),
                witness
            );
            let (raw, _) = read(&old).unwrap();
            let (untouched, _) = decode_save_bytes(&raw).unwrap();
            assert_eq!(untouched["created_line"], "1.9");
            assert!(is_signature_valid(&untouched));
            assert_eq!(untouched, data);
        });
    }
    #[test]
    fn a_sealed_newer_career_is_refused_without_rewriting_or_setting_it_aside() {
        crate::models::profile::tests::with_data_dir(|_| {
            let _key = sealing();
            let p = Profile::named("Future Driver");
            let mut data = p.to_dict();
            data.insert("created_line".into(), serde_json::json!("2.1"));
            data.insert("_signature".into(), serde_json::json!("invalid"));
            let path = p.path();
            write(&path, &encode_save_bytes(&data)).unwrap();
            let before = std::fs::read(&path).unwrap();
            assert!(before.starts_with(b"HKSL"));
            let count = std::fs::read_dir(path.parent().unwrap()).unwrap().count();
            for frozen in [false, true] {
                let Err(crate::models::profile::LoadError::NewerCareer(err)) =
                    Profile::load_with(&path, frozen)
                else {
                    panic!("expected a newer-career refusal");
                };
                assert_eq!(err.name, "Future Driver");
                assert_eq!(err.line, "2.1");
                assert_eq!(err.path.as_deref(), Some(path.as_path()));
                assert!(crate::models::profile::newer_career_file(&path).is_some());
                let other_case =
                    path.with_file_name(path.file_name().unwrap().to_string_lossy().to_uppercase());
                assert_ne!(other_case, path);
                assert!(crate::models::profile::newer_career_file(&other_case).is_some());
                assert!(Profile::list_saves().contains(&path));
                assert_eq!(std::fs::read(&path).unwrap(), before);
                assert_eq!(
                    std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
                    count
                );
            }
        });
    }
    #[test]
    fn sealed_profile_round_trip_preserves_board_payload_and_integrity() {
        crate::models::profile::tests::with_data_dir(|_| {
            let _key = sealing();
            let mut p = Profile::new();
            p.name = "José Driver 東京".into();
            let before = origin::cloud_content(&serde_json::Value::Object(p.to_dict()));
            let path = p.save().unwrap();
            assert!(std::fs::read(&path).unwrap().starts_with(b"HKSL"));
            let back = Profile::load_with(&path, true).unwrap();
            assert!(!back.integrity_modified);
            assert_eq!(
                origin::cloud_content(&serde_json::Value::Object(back.to_dict())),
                before
            );
        });
    }
    #[test]
    fn legacy_import_keeps_backup_and_rejects_a_plain_replacement() {
        crate::models::profile::tests::with_data_dir(|_| {
            let p = Profile::new();
            let path = p.save().unwrap();
            let original = std::fs::read(&path).unwrap();
            let _key = sealing();
            assert!(!Profile::load_with(&path, true).unwrap().integrity_modified);
            assert!(std::fs::read(&path).unwrap().starts_with(b"HKSL"));
            assert_eq!(
                std::fs::read(path.with_file_name(format!(
                    "{}.plain-backup",
                    path.file_name().unwrap().to_str().unwrap()
                )))
                .unwrap(),
                original
            );
            std::fs::write(&path, original).unwrap();
            assert!(read(&path).is_err());
        });
    }
    #[test]
    fn an_old_plain_career_in_a_sealed_folder_is_refused_saying_why() {
        crate::models::profile::tests::with_data_dir(|_| {
            let _key = sealing();
            // A release has sealed here, so the folder holds the marker.
            Profile::named("Current").save().unwrap();
            // Then a career written by 1.9.5 or earlier is copied in.
            let mut old = Profile::named("Copied");
            old.created_line = "1.9".into();
            let path = old.path();
            let plain = encode_save_bytes(&old.to_dict());
            std::fs::write(&path, &plain).unwrap();
            let err = read(&path).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidData);
            assert_eq!(
                err.to_string(),
                "This career was saved by version 1.9.5 or earlier, or was edited, \
                 and cannot be verified. Under Online, restore a cloud backup."
            );
            assert_eq!(std::fs::read(&path).unwrap(), plain);
        });
    }
    #[test]
    fn a_sealed_career_that_was_changed_is_refused() {
        crate::models::profile::tests::with_data_dir(|_| {
            let _key = sealing();
            let path = Profile::new().save().unwrap();
            let mut bad = std::fs::read(&path).unwrap();
            let last = bad.len() - 1;
            bad[last] ^= 1;
            std::fs::write(&path, &bad).unwrap();
            assert_eq!(
                read(&path).unwrap_err().to_string(),
                "This career file does not match what the game saved and cannot be \
                 verified. Under Online, restore a cloud backup."
            );
        });
    }
    #[test]
    fn forged_and_locked_saves_are_preserved() {
        crate::models::profile::tests::with_data_dir(|_| {
            let key = sealing();
            let p = Profile::new();
            let path = p.save().unwrap();
            let original = std::fs::read(&path).unwrap();
            drop(key);
            assert!(Profile::load_with(&path, false).is_err());
            assert!(p.save().is_err());
            assert!(ensure_writable(&path).is_err());
            origin::record_origin(&p.name, "verified-cloud-origin");
            p.delete();
            assert_eq!(
                origin::origin_for(&p.name).as_deref(),
                Some("verified-cloud-origin")
            );
            assert_eq!(std::fs::read(&path).unwrap(), original);
            let _key = sealing();
            let mut bad = original;
            let last = bad.len() - 1;
            bad[last] ^= 1;
            std::fs::write(&path, &bad).unwrap();
            assert!(Profile::load_with(&path, true).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), bad);
        });
    }
    /// What 1.9.5's save scan does to a career it cannot decode.
    fn set_aside_like_an_older_release(path: &Path) -> PathBuf {
        crate::models::profile::signing::quarantine(path).unwrap()
    }
    #[test]
    fn a_sealed_career_an_older_release_set_aside_comes_back() {
        crate::models::profile::tests::with_data_dir(|_| {
            let _key = sealing();
            let path = Profile::new().save().unwrap();
            let sealed = std::fs::read(&path).unwrap();
            let aside = set_aside_like_an_older_release(&path);
            assert!(!path.exists());
            assert_eq!(Profile::list_saves(), vec![path.clone()]);
            assert!(!aside.exists());
            assert_eq!(std::fs::read(&path).unwrap(), sealed);
            assert!(!Profile::load_with(&path, true).unwrap().integrity_modified);
        });
    }
    #[test]
    fn the_newest_set_aside_copy_is_the_one_that_comes_back() {
        crate::models::profile::tests::with_data_dir(|_| {
            let _key = sealing();
            let mut p = Profile::new();
            let path = p.save().unwrap();
            let older = set_aside_like_an_older_release(&path);
            p.spend(250.0);
            p.save().unwrap();
            let newer = set_aside_like_an_older_release(&path);
            let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
            std::fs::File::options()
                .write(true)
                .open(&newer)
                .unwrap()
                .set_modified(later)
                .unwrap();
            assert_eq!(restore_set_aside(path.parent().unwrap()), 1);
            assert!(older.exists());
            assert!(!newer.exists());
            assert_eq!(Profile::load_with(&path, true).unwrap().money(), p.money());
        });
    }
    #[test]
    fn a_set_aside_file_that_would_not_open_stays_aside() {
        crate::models::profile::tests::with_data_dir(|_| {
            let _key = sealing();
            let path = Profile::new().save().unwrap();
            let dir = path.parent().unwrap().to_path_buf();
            // A sealed file damaged on disk.
            let mut bad = std::fs::read(&path).unwrap();
            let last = bad.len() - 1;
            bad[last] ^= 1;
            std::fs::write(&path, &bad).unwrap();
            let aside = set_aside_like_an_older_release(&path);
            // A plain file this build set aside itself.
            let plain = dir.join("Other.ffsave.invalid");
            std::fs::write(&plain, b"FFSAVE1\0not a career").unwrap();
            assert_eq!(restore_set_aside(&dir), 0);
            assert!(Profile::list_saves().is_empty());
            assert_eq!(std::fs::read(&aside).unwrap(), bad);
            assert!(plain.exists());
            assert!(!path.exists());
        });
    }
    #[test]
    fn a_set_aside_copy_never_replaces_a_career_that_is_there() {
        crate::models::profile::tests::with_data_dir(|_| {
            let _key = sealing();
            let mut p = Profile::new();
            let path = p.save().unwrap();
            let aside = set_aside_like_an_older_release(&path);
            p.spend(250.0);
            p.save().unwrap();
            let current = std::fs::read(&path).unwrap();
            assert_eq!(restore_set_aside(path.parent().unwrap()), 0);
            assert!(aside.exists());
            assert_eq!(std::fs::read(&path).unwrap(), current);
        });
    }
    #[test]
    fn a_build_without_the_key_leaves_set_aside_careers_alone() {
        crate::models::profile::tests::with_data_dir(|_| {
            let key = sealing();
            let path = Profile::new().save().unwrap();
            let aside = set_aside_like_an_older_release(&path);
            drop(key);
            assert!(Profile::list_saves().is_empty());
            assert!(aside.exists());
        });
    }
    #[test]
    fn restored_portable_payload_is_signed_locally_then_sealed() {
        crate::models::profile::tests::with_data_dir(|_| {
            let _key = sealing();
            let p = Profile::new();
            let payload = p.to_dict();
            let path = p.path();
            write(&path, &encode_save_bytes(&payload)).unwrap();
            let (bytes, legacy) = read(&path).unwrap();
            assert!(!legacy);
            assert_eq!(decode_save_bytes(&bytes).unwrap().0, payload);
            assert!(!Profile::load_with(&path, true).unwrap().integrity_modified);
        });
    }
}
