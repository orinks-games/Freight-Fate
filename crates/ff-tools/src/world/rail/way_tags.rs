//! The OpenStreetMap `ref` and `name` tags of the ways the legs follow,
//! kept beside the export in `data/rail_export/osm-way-tags.json.gz` so a run
//! needs no network. `rail-layer --fetch-way-tags` refreshes them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::http;
use crate::util::{self, Result};

/// A way's road tags.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WayTags {
    pub reference: String,
    pub name: String,
    /// `oneway=yes`, `-1`, `true` or `1`: one carriageway of a divided road,
    /// or a one-way street.
    pub oneway: bool,
    /// Whether `oneway` was read: kept files from before 2026-12-30 hold
    /// only `ref` and `name`.
    pub oneway_read: bool,
    /// The `highway` tag: `motorway` marks a road with no crossing at
    /// grade (brief 04). Empty in kept files from before 2026-12-30.
    pub highway: String,
}

/// Whether a way's `oneway` tag makes it one-way.
pub fn is_oneway(tag: &str) -> bool {
    matches!(tag, "yes" | "-1" | "true" | "1")
}

/// The kept OpenStreetMap tags of the ways the legs near an export use,
/// beside the export: `{"source", "licence", "read", "ways": {id: {"ref",
/// "name"}}}`. In the repository, so `--check` needs no network.
pub fn default_way_tags() -> PathBuf {
    util::repo_root()
        .join("data")
        .join("rail_export")
        .join("osm-way-tags.json.gz")
}

/// The text of a kept file, gunzipped when its name ends in `.gz`.
pub(crate) fn read_kept(path: &Path) -> Option<String> {
    if path.extension().is_some_and(|e| e == "gz") {
        let bytes = std::fs::read(path).ok()?;
        let mut text = String::new();
        std::io::Read::read_to_string(
            &mut flate2::read::GzDecoder::new(bytes.as_slice()),
            &mut text,
        )
        .ok()?;
        Some(text.replace("\r\n", "\n"))
    } else {
        util::read_text_lf(path)
    }
}

/// Write a kept file, gzipped when its name ends in `.gz` (no time in the
/// header, so the same tags give the same bytes).
pub(crate) fn write_kept(path: &Path, text: &str) -> Result<()> {
    if path.extension().is_some_and(|e| e == "gz") {
        use std::io::Write;
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        gz.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        let bytes = gz.finish().map_err(|e| e.to_string())?;
        std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
    } else {
        util::write_text(path, text)
    }
}

pub const WAY_TAGS_SOURCE: &str =
    "OpenStreetMap API /api/0.6/ways.json: the ref, name, oneway and highway tags of \
    each way a leg's lane segments name, for the legs that pass through the export's area";
const WAY_TAGS_LICENCE: &str = "ODbL-1.0, © OpenStreetMap contributors";

pub fn load_way_tags(path: &Path) -> BTreeMap<i64, WayTags> {
    let Some(text) = read_kept(path) else {
        return BTreeMap::new();
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    // The kept file holds the ways under "ways"; an older cache is the map
    // itself.
    let v = v.get("ways").cloned().unwrap_or(v);
    if let Some(m) = v.as_object() {
        for (k, t) in m {
            if let Ok(id) = k.parse::<i64>() {
                let s = |key: &str| {
                    t.get(key)
                        .and_then(|x| x.as_str())
                        .unwrap_or_default()
                        .to_string()
                };
                out.insert(
                    id,
                    WayTags {
                        reference: s("ref"),
                        name: s("name"),
                        oneway: t.get("oneway").and_then(|x| x.as_bool()).unwrap_or(false),
                        oneway_read: t.get("oneway").is_some(),
                        highway: s("highway"),
                    },
                );
            }
        }
    }
    out
}

/// The date a kept way-tags file says its tags were read.
pub fn way_tags_read(path: &Path) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(&read_kept(path)?).ok()?;
    v.get("read")?.as_str().map(String::from)
}

/// Write the tags of `keep` only, one way to a line.
pub fn save_way_tags(
    path: &Path,
    tags: &BTreeMap<i64, WayTags>,
    keep: &BTreeSet<i64>,
    read: &str,
    source: &str,
) -> Result<()> {
    let mut lines = Vec::new();
    for (id, t) in tags.iter().filter(|(id, _)| keep.contains(id)) {
        let v = serde_json::json!({"ref": t.reference, "name": t.name, "oneway": t.oneway,
                                   "highway": t.highway});
        lines.push(format!("    \"{id}\": {v}"));
    }
    let head = serde_json::json!({"source": source, "licence": WAY_TAGS_LICENCE, "read": read});
    let head = head.to_string();
    let text = format!(
        "{},\n  \"ways\": {{\n{}\n  }}\n}}\n",
        &head[..head.len() - 1],
        lines.join(",\n")
    );
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    write_kept(path, &text)
}

/// Fetch the tags of `ids` from the OpenStreetMap API, 100 at a time. A way
/// that has been deleted is stored with no tags.
pub fn fetch_way_tags(ids: &[i64], into: &mut BTreeMap<i64, WayTags>) -> Result<usize> {
    let agent = http::agent(Some(Duration::from_secs(90)));
    let mut fetched = 0;
    let get = |list: &[i64]| -> Result<Option<serde_json::Value>> {
        let ids: Vec<String> = list.iter().map(i64::to_string).collect();
        let url = format!(
            "https://api.openstreetmap.org/api/0.6/ways.json?ways={}",
            ids.join(",")
        );
        let r = http::request(
            &agent,
            "GET",
            &url,
            &[("User-Agent", "ff-tools rail-layer")],
            None,
        )?;
        match r.status {
            200 => serde_json::from_slice(&r.body)
                .map(Some)
                .map_err(|e| e.to_string()),
            404 | 410 => Ok(None),
            s => Err(format!("the OpenStreetMap API answered {s}")),
        }
    };
    for chunk in ids.chunks(100) {
        let answers = match get(chunk)? {
            Some(v) => vec![v],
            // One deleted way fails the whole list: ask one by one.
            None => {
                let mut each = Vec::new();
                for &id in chunk {
                    match get(&[id])? {
                        Some(v) => each.push(v),
                        None => {
                            into.insert(
                                id,
                                WayTags {
                                    oneway_read: true,
                                    ..WayTags::default()
                                },
                            );
                        }
                    }
                }
                each
            }
        };
        for v in answers {
            for el in v["elements"].as_array().into_iter().flatten() {
                let Some(id) = el["id"].as_i64() else {
                    continue;
                };
                let tag = |k: &str| el["tags"][k].as_str().unwrap_or_default().to_string();
                into.insert(
                    id,
                    WayTags {
                        reference: tag("ref"),
                        name: tag("name"),
                        oneway: is_oneway(&tag("oneway")),
                        oneway_read: true,
                        highway: tag("highway"),
                    },
                );
                fetched += 1;
            }
        }
    }
    Ok(fetched)
}
