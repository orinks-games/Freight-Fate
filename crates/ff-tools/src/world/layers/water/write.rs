//! Writing the layer: merging a leg's water records, the pinned name
//! corrections, and the calibration table's rows.

use std::collections::BTreeMap;

use ff_core::data::water_names::crossing_line;

use super::names::water_name;
use super::{Candidate, Catalog, Verdict, OWNED};
use crate::pyjson::{Object, Value};
use crate::util::Result;
use crate::world::layers::landmarks::clean_name;

/// Whether a landmark record is one this tool wrote.
fn written_here(lm: &Value) -> bool {
    lm.get("source")
        .and_then(Value::as_str)
        .is_some_and(|s| s.contains("read from the OpenStreetMap tags of"))
}

/// Replace a leg's water records, keeping every other landmark. A river
/// record an earlier tool placed (`osm-landmarks`) whose name this run never
/// met on the leg (`judged`: every candidate's name, any verdict) stays as
/// it was: the water cut holds no line for it, so this run has nothing to
/// say against it. Returns whether the leg changed and how many such
/// records stayed.
pub fn merge(
    corridor: &mut Object,
    water: Vec<Value>,
    judged: &std::collections::BTreeSet<String>,
) -> (bool, usize) {
    let name_of = |lm: &Value| {
        water_name(&clean_name(
            lm.get("name").and_then(Value::as_str).unwrap_or(""),
        ))
    };
    let mut kept = 0;
    let mut rows: Vec<Value> = corridor
        .get("landmarks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|lm| {
            let cat = lm.get("category").and_then(Value::as_str);
            if cat.is_none_or(|c| !OWNED.contains(&c)) {
                return true;
            }
            let stays = cat == Some("river")
                && !written_here(lm)
                && !judged.contains(&name_of(lm))
                && !water.iter().any(|w| name_of(w) == name_of(lm));
            if stays {
                kept += 1;
            }
            stays
        })
        .cloned()
        .collect();
    rows.extend(water);
    let at = |v: &Value| v.get("at_mi").and_then(Value::as_f64).unwrap_or(0.0);
    rows.sort_by(|a, b| at(a).total_cmp(&at(b)));
    let rows = Value::Array(rows);
    if corridor.get("landmarks") == Some(&rows) {
        return (false, kept);
    }
    corridor.insert("landmarks", rows);
    (true, kept)
}

/// The pinned name corrections, under the world source tree.
pub const NAME_LEDGER: &str = "corrections/landmark_names.jsonl";

/// Rename every water element whose mapped `name` a ledger record pins
/// (`osm_name` to `name`), and note the record's source on it. A record
/// whose name OpenStreetMap has since fixed matches nothing.
pub fn apply_name_corrections(catalog: &mut Catalog) -> Result<usize> {
    let path = crate::world::source_root().join(NAME_LEDGER);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Ok(0);
    };
    let mut fixes: BTreeMap<String, (String, String)> = BTreeMap::new();
    for (n, line) in text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
    {
        let row: serde_json::Value =
            serde_json::from_str(line).map_err(|e| format!("{}:{}: {e}", path.display(), n + 1))?;
        let get = |k: &str| {
            row.get(k)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string()
        };
        let (from, to) = (get("osm_name"), get("name"));
        if from.is_empty() || to.is_empty() {
            return Err(format!(
                "{}:{}: needs osm_name and name",
                path.display(),
                n + 1
            ));
        }
        let source = format!("{}, {} ({})", get("agency"), get("dataset"), get("url"));
        fixes.insert(from, (to, source));
    }
    let mut count = 0;
    for f in &mut catalog.water {
        if let Some((to, source)) = fixes.get(&f.raw_name) {
            f.name = to.clone();
            f.corrected = Some(source.clone());
            count += 1;
        }
    }
    Ok(count)
}

pub(super) fn table_row(id: &str, cat: &Catalog, c: &Candidate, v: &Verdict) -> String {
    let f = &cat.water[c.water];
    let field = |s: &str| format!("\"{}\"", s.replace('"', "'"));
    let spoken = crossing_line(&f.name, f.kind).unwrap_or_default();
    format!(
        "{},{},{},{},{},{},{},{},{:.3},{:.3},{:.3},{:.2},{:.2},{:.2},{:.3},{},{},{},{},{},{:.5},{:.5}\n",
        field(id),
        f.kind,
        f.class().name(),
        field(&f.name),
        field(&f.raw_name),
        field(&f.name_en),
        f.osm,
        c.how,
        c.from_mi,
        c.to_mi,
        c.len_mi(),
        c.shore_ratio.min(999.0),
        c.structure_share,
        c.both_sides,
        c.width_mi,
        v.key(),
        field(match v {
            Verdict::Replaced(n) | Verdict::SpanOf(n) => n,
            _ => "",
        }),
        f.kind_assumed,
        f.intermittent,
        field(&spoken),
        c.lat,
        c.lon,
    )
}

pub const TABLE_HEADER: &str = "leg,kind,class,name,raw_name,name_en,osm,how,from_mi,to_mi,len_mi,\
                                shore_ratio,structure_share,both_sides,width_mi,verdict,other,kind_assumed,\
                                intermittent,spoken,lat,lon\n";
