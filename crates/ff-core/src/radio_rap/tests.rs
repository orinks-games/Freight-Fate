use super::*;

// -- the manifest -------------------------------------------------------------

#[test]
fn the_shipped_manifest_reads_and_names_the_station_and_pack() {
    assert_eq!(MANIFEST.pack, RAP_PACK_NAME);
    assert_eq!(MANIFEST.station, RAP_STATION_ID);
    assert!(!RAP_TRACKS.is_empty());
    for clip in &MANIFEST.clips {
        assert!(clip.key.starts_with(CLIP_KEY_PREFIX), "{}", clip.key);
        assert!(clip.seconds > 1.0, "{} has no length", clip.key);
        assert_eq!(clip.sha256.len(), 64, "{}", clip.key);
        assert!(clip.bytes > 0, "{}", clip.key);
    }
}

#[test]
fn the_shipped_manifest_has_34_songs_8_host_breaks_and_7_ids() {
    let count = |kind| MANIFEST.clips.iter().filter(|c| c.kind == kind).count();
    assert_eq!(count(ClipKind::Song), 34);
    assert_eq!(count(ClipKind::Host), 8);
    assert_eq!(count(ClipKind::Id), 7);
    assert_eq!(RAP_HOST_SEGMENTS.len(), 8);
    assert!(RAP_HOST_SEGMENTS
        .iter()
        .all(|t| t.key.starts_with("rap/host_sticky_")));
}

#[test]
fn a_manifest_with_a_key_outside_rap_or_used_twice_is_refused() {
    let clip = |key: &str| {
        format!(
            r#"{{"key":"{key}","kind":"song","title":"T","seconds":3.0,"bytes":1,"sha256":"x"}}"#
        )
    };
    let doc = |clips: &[String]| {
        format!(
            r#"{{"pack":"radio-rap.pak","station":"wstk-sticky","clips":[{}]}}"#,
            clips.join(",")
        )
    };
    assert!(parse_manifest(&doc(&[clip("rap/one")])).is_ok());
    assert_eq!(
        parse_manifest(&doc(&[clip("music/one")])),
        Err(ManifestError::BadKey("music/one".into()))
    );
    assert_eq!(
        parse_manifest(&doc(&[clip("rap/a/b")])),
        Err(ManifestError::BadKey("rap/a/b".into()))
    );
    assert_eq!(
        parse_manifest(&doc(&[clip("rap/one"), clip("rap/one")])),
        Err(ManifestError::BadKey("rap/one".into()))
    );
    let ids_only = doc(&[clip("rap/id_sticky_01").replace("song", "id")]);
    assert_eq!(parse_manifest(&ids_only), Err(ManifestError::NoSongs));
}

#[test]
fn manifest_kinds_are_song_host_and_id() {
    let doc = r#"{"pack":"radio-rap.pak","station":"wstk-sticky","clips":[
        {"key":"rap/one","kind":"song","title":"One","seconds":200.0,"bytes":1,"sha256":"x"},
        {"key":"rap/host_sticky_01","kind":"host","title":"Host 1","seconds":7.0,"bytes":1,"sha256":"z"},
        {"key":"rap/id_sticky_01","kind":"id","title":"ID 1","seconds":6.0,"bytes":1,"sha256":"y"}]}"#;
    let manifest = parse_manifest(doc).unwrap();
    let kinds: Vec<ClipKind> = manifest.clips.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, vec![ClipKind::Song, ClipKind::Host, ClipKind::Id]);
    assert_eq!(manifest.clips[2].pack_entry(), "rap/id_sticky_01.opus");
}

#[test]
fn the_pin_names_the_published_file_and_is_a_digest() {
    assert_eq!(PACK_SHA256.len(), 64);
    assert!(PACK_SHA256.bytes().all(|b| b.is_ascii_hexdigit()));
    assert!(PACK_URL.ends_with(&published_name(PACK_SHA256)));
    assert_eq!(
        published_name("ABCDEF0123456789"),
        "radio-rap-abcdef01.pak".to_string()
    );
}
