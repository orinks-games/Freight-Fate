//! What `ff-rail-export` 1.3.0 added, read for the trucking map: a
//! crossing road's route numbers (`ref`, `routes`) and OpenStreetMap ways,
//! and on a level crossing its node, warning-device tags and crossing
//! numbers (Locomotive's `docs/ff-rail-export.md`, "Road numbers and way
//! ids" and "Warning devices and crossing numbers").
//!
//! Rules (director, 2026-12-30):
//!
//! - Road identity: a record is on the leg's road when its ways meet the
//!   leg's own ways, or its `ref` or `routes` name the leg's route. Ways are
//!   tried first.
//! - Warning tags are read where mapped. A key nobody mapped is unknown,
//!   never "passive"; only `no` says a device is absent. The whole `group`
//!   is read, since a road over two tracks has a node for each and often
//!   only one carries the tags.
//! - The US DOT number links a level crossing to the federal row; it is
//!   under `ref:fra_crossing` and a few other keys, and in the United
//!   States sometimes under `ref`. Values are not checked upstream, so only
//!   six digits and a letter count.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer};

/// `null`, a string, or a list of strings, as a list.
pub fn str_or_list<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Either {
        One(String),
        Many(Vec<String>),
    }
    Ok(match Option::<Either>::deserialize(d)? {
        None => Vec::new(),
        Some(Either::One(s)) => vec![s],
        Some(Either::Many(v)) => v,
    })
}

/// `null` or a list, as a list.
pub fn null_list<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Option::<Vec<T>>::deserialize(d)?.unwrap_or_default())
}

/// A numbered route relation over the road: `{"network": "US:US", "ref":
/// "30"}`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct RouteRel {
    #[serde(default)]
    pub network: Option<String>,
    #[serde(default, rename = "ref")]
    pub reference: Option<String>,
}

/// A route relation written the way [`super::roads::parse_refs`] reads a
/// ref: `US:US` 30 is "US 30", `US:I` 80 is "I 80", `US:NE` 92 is "NE 92",
/// a Canadian province's is "Hwy 16". County and local networks
/// (`US:NE:Hall`), tours and networks with no country are left out.
pub fn route_text(r: &RouteRel) -> Option<String> {
    let number = r.reference.as_deref()?.trim();
    let network = r.network.as_deref()?;
    let parts: Vec<&str> = network.split(':').collect();
    let text = match parts.as_slice() {
        ["US", "I"] => format!("I {number}"),
        ["US", "US"] => format!("US {number}"),
        ["US", state] if state.len() == 2 => format!("{state} {number}"),
        ["CA", prov] if prov.len() == 2 => format!("Hwy {number}"),
        _ => return None,
    };
    Some(text)
}

/// A road's route text: its `ref` list and its route relations, joined by
/// `;` the way a way's ref tag is.
pub fn ref_text(refs: &[String], routes: &[RouteRel]) -> Option<String> {
    let mut all: Vec<String> = refs
        .iter()
        .map(|r| r.trim().to_string())
        .filter(|r| !r.is_empty())
        .collect();
    all.extend(routes.iter().filter_map(route_text));
    all.dedup();
    (!all.is_empty()).then(|| all.join(";"))
}

/// Keys that hold a US DOT crossing number, most used first.
const DOT_KEYS: &[&str] = &[
    "ref:fra_crossing",
    "railway:fra_crossing",
    "crossing:fra_ref",
    "ref:fra",
    "usdot:ref",
    "ref:USDOT",
    "ref",
];

/// A US DOT crossing number: six digits and a letter, upper case.
pub fn dot_number(text: &str) -> Option<String> {
    let t: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect::<String>()
        .to_ascii_uppercase();
    let b = t.as_bytes();
    (b.len() == 7 && b[..6].iter().all(u8::is_ascii_digit) && b[6].is_ascii_alphabetic())
        .then_some(t)
}

/// The DOT number in a level crossing's `number_tags`, if one is mapped.
/// A value with two numbers in it gives none.
pub fn dot_of(tags: &BTreeMap<String, String>) -> Option<String> {
    DOT_KEYS
        .iter()
        .filter_map(|k| tags.get(*k))
        .find_map(|v| dot_number(v))
}

/// What the mapped warning tags say about the crossing's warning, in the
/// words `warning_of` gives a federal record: `gates`, `lights` or
/// `passive`. `None` where the tags leave it open.
pub fn warning_level(tags: &BTreeMap<String, String>) -> Option<&'static str> {
    let get = |k: &str| tags.get(k).map(|v| v.trim().to_ascii_lowercase());
    let barrier = get("crossing:barrier");
    let yes = |k: &str| get(k).is_some_and(|v| v == "yes");
    let no = |k: &str| get(k).is_some_and(|v| v == "no");
    match barrier.as_deref() {
        Some("full" | "half" | "double_half" | "yes") => Some("gates"),
        Some("no") if yes("crossing:light") || yes("crossing:bell") => Some("lights"),
        Some("no") if no("crossing:light") => Some("passive"),
        _ => None,
    }
}

/// Every group's warning tags merged: a key mapped on any member counts for
/// the whole group, and a `yes` or a device wins over `no` where members
/// disagree.
pub fn merge_group_tags(
    members: impl IntoIterator<Item = (String, BTreeMap<String, String>)>,
) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut out: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for (group, tags) in members {
        let g = out.entry(group).or_default();
        for (k, v) in tags {
            let keep = g.get(&k).is_some_and(|old| old != "no");
            if !keep {
                g.insert(k, v);
            }
        }
    }
    out
}

/// A tag map from the export: values that are not text are left out.
pub fn tag_map(v: &Option<BTreeMap<String, serde_json::Value>>) -> BTreeMap<String, String> {
    v.iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn route_relations_read_as_route_numbers() {
        let r = |n: &str, x: &str| RouteRel {
            network: Some(n.into()),
            reference: Some(x.into()),
        };
        assert_eq!(route_text(&r("US:US", "30")).as_deref(), Some("US 30"));
        assert_eq!(route_text(&r("US:I", "80")).as_deref(), Some("I 80"));
        assert_eq!(route_text(&r("US:NE", "92")).as_deref(), Some("NE 92"));
        assert_eq!(route_text(&r("US:NE:Hall", "12")), None);
        assert_eq!(route_text(&r("GLCT", "1")), None);
        assert_eq!(
            ref_text(&["US 30".into()], &[r("US:US", "30"), r("US:NE", "2")]).as_deref(),
            Some("US 30;NE 2")
        );
    }

    #[test]
    fn a_dot_number_is_six_digits_and_a_letter() {
        assert_eq!(dot_number("813785h").as_deref(), Some("813785H"));
        assert_eq!(dot_number("813785H;813786P"), None);
        assert_eq!(dot_number("12345"), None);
        let t = tags(&[("ref", "x"), ("ref:fra_crossing", "074 617K")]);
        assert_eq!(dot_of(&t).as_deref(), Some("074617K"));
    }

    #[test]
    fn a_tag_nobody_mapped_is_unknown_never_passive() {
        assert_eq!(warning_level(&tags(&[])), None);
        assert_eq!(warning_level(&tags(&[("crossing:light", "yes")])), None);
        assert_eq!(warning_level(&tags(&[("crossing:barrier", "no")])), None);
        assert_eq!(
            warning_level(&tags(&[("crossing:barrier", "full")])),
            Some("gates")
        );
        assert_eq!(
            warning_level(&tags(&[
                ("crossing:barrier", "no"),
                ("crossing:light", "yes")
            ])),
            Some("lights")
        );
        assert_eq!(
            warning_level(&tags(&[
                ("crossing:barrier", "no"),
                ("crossing:light", "no")
            ])),
            Some("passive")
        );
    }

    #[test]
    fn a_group_is_read_whole() {
        let g = merge_group_tags([
            ("g".to_string(), tags(&[("crossing:barrier", "no")])),
            ("g".to_string(), tags(&[("crossing:barrier", "full")])),
        ]);
        assert_eq!(warning_level(&g["g"]), Some("gates"));
    }
}
