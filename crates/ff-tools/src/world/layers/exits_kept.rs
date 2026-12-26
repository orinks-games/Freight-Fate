//! `exit-keep-corrections`: keep an old exit record the exit tools dropped
//! or renumbered (`corrections/exits_kept.jsonl`).
//!
//! The map refresh keeps the old value of a flag no official source settles
//! (refresh gate plan, Part 4). For a speed limit or a restriction a ledger
//! line does that. An exit `osm-exits` no longer finds, or finds under a new
//! number nobody can confirm, needs its whole old record back: its mile, its
//! sign and its ramps. A record here holds that old record as it stood, and
//! names the exit the new read put in its place, if any.
//!
//! ```text
//! cargo tools exit-keep-corrections            # dry run: what would change
//! cargo tools exit-keep-corrections --write    # apply, then index-world
//! cargo tools exit-keep-corrections --check    # fail when a record does not hold
//! ```
//!
//! One JSON record per line, sorted by `leg` then the kept exit's mile:
//! `leg` ("from:to", as stored), `exit` (the whole interchange record as it
//! stood), `replaces` (the `exit_ref` the new read put at that spot, or
//! empty when it put nothing there), `source` (where the old record came
//! from) and `reason` (why no source settles it), and `ways` when the kept
//! exit is the drive back's (`reverse`); with no `ways` it is the forward
//! one, the leg's own direction. The kept record goes back signed for that
//! way. Applying removes the exit named by `replaces` within
//! [`REPLACES_MI`] of the kept record and signed for that way, then puts
//! the kept record in mile order. A `replaces` that matches nothing within
//! that reach is an error, the way `exit_signs.jsonl` treats a missing exit.
//! A kept record already in the tree holds.
//!
//! The refresh applies it after `osm-exits` and `osm-exit-routes`, and
//! before `exit_signs.jsonl`, so a sign pinned on a kept exit still goes on.

use ff_core::data::pavement::Ways;

use super::{corridor_mut, exit_holds, ledger_ways, leg_id, Run};
use crate::cli::{Args, Spec};
use crate::pyjson::{self, Value};
use crate::util::Result;

const USAGE: &str = "usage: exit-keep-corrections [--write | --check]";

/// The ledger, under the world source tree.
pub const LEDGER: &str = "corrections/exits_kept.jsonl";

/// How far from the kept record the exit it replaces may lie.
pub const REPLACES_MI: f64 = 1.0;

/// One kept exit.
#[derive(Debug, Clone, PartialEq)]
pub struct KeptRecord {
    pub leg: String,
    /// The interchange record as it stood before the read.
    pub exit: Value,
    pub at_mi: f64,
    pub replaces: String,
    pub source: String,
    pub reason: String,
    /// The way of travel the kept exit is signed for.
    pub ways: Ways,
}

/// The records of a ledger's text, in order. Blank lines are skipped.
pub fn parse(text: &str) -> Result<Vec<KeptRecord>> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let at = || format!("{LEDGER} line {}", n + 1);
        let value = pyjson::loads(line).map_err(|e| format!("{}: {e}", at()))?;
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
        let need = |key: &str| {
            text(key)
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| format!("{}: no {key}", at()))
        };
        let mut exit = value
            .get("exit")
            .filter(|e| e.as_object().is_some())
            .cloned()
            .ok_or_else(|| format!("{}: no exit record", at()))?;
        let ways = ledger_ways(&value, &at())?;
        if let Some(o) = exit.as_object_mut() {
            if o.get("ways").is_none() {
                o.insert("ways", Value::from(ways.name()));
            }
            // A record kept from before the carriageways were read apart
            // holds both ramps' facts; the other way's ramp is not this
            // record's.
            let other = if ways == Ways::Forward {
                "backward"
            } else {
                "forward"
            };
            for fact in ["ramp_advisory", "ramp_length_ft", "ramp_terminal"] {
                o.remove(&format!("{fact}_{other}"));
            }
        }
        let at_mi = exit
            .get("at_mi")
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("{}: the exit record has no at_mi", at()))?;
        out.push(KeptRecord {
            leg: need("leg")?,
            exit,
            at_mi,
            replaces: text("replaces").unwrap_or_default(),
            source: need("source")?,
            reason: need("reason")?,
            ways,
        });
    }
    Ok(out)
}

/// What applying the ledger found: exits put back, records already held,
/// and the records whose leg or replaced exit was not found.
#[derive(Debug, Default)]
pub struct Applied {
    pub changed: usize,
    pub held: usize,
    pub unmatched: Vec<String>,
}

fn exit_ref(x: &Value) -> &str {
    x.get("exit_ref").and_then(Value::as_str).unwrap_or("")
}

fn at_mi(x: &Value) -> f64 {
    x.get("at_mi").and_then(Value::as_f64).unwrap_or(0.0)
}

/// Put every kept record back on its leg.
pub fn apply(legs: &mut [Value], records: &[KeptRecord]) -> Result<Applied> {
    let mut applied = Applied::default();
    for record in records {
        let label = format!(
            "{} exit {} at mile {}",
            record.leg,
            exit_ref(&record.exit),
            record.at_mi
        );
        let Some(leg) = legs.iter_mut().find(|l| leg_id(l) == record.leg) else {
            applied.unmatched.push(format!("{label}: no such leg"));
            continue;
        };
        let corridor = corridor_mut(leg)?;
        if corridor.get("interchanges").is_none() {
            corridor.insert("interchanges", Value::Array(Vec::new()));
        }
        let Some(exits) = corridor
            .get_mut("interchanges")
            .and_then(Value::as_array_mut)
        else {
            applied
                .unmatched
                .push(format!("{label}: interchanges is not a list"));
            continue;
        };
        if exits.contains(&record.exit) {
            applied.held += 1;
            continue;
        }
        if !record.replaces.is_empty() {
            let nearest = exits
                .iter()
                .enumerate()
                .filter(|(_, x)| {
                    exit_ref(x) == record.replaces
                        && exit_holds(x, record.ways)
                        && (at_mi(x) - record.at_mi).abs() <= REPLACES_MI
                })
                .min_by(|a, b| {
                    (at_mi(a.1) - record.at_mi)
                        .abs()
                        .total_cmp(&(at_mi(b.1) - record.at_mi).abs())
                })
                .map(|(i, _)| i);
            let Some(i) = nearest else {
                applied.unmatched.push(format!(
                    "{label}: no exit {} within {REPLACES_MI} mile to replace",
                    record.replaces
                ));
                continue;
            };
            exits.remove(i);
        }
        let at = exits.partition_point(|x| at_mi(x) <= record.at_mi);
        exits.insert(at, record.exit.clone());
        applied.changed += 1;
    }
    Ok(applied)
}

/// Read the ledger, or no records when there is none.
pub fn load() -> Result<Vec<KeptRecord>> {
    let path = crate::world::source_root().join(LEDGER);
    match std::fs::read_to_string(&path) {
        Ok(text) => parse(&text),
        Err(_) => Ok(Vec::new()),
    }
}

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &[],
            flags: &["write", "check"],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let records = load()?;
    let mut run = Run::load()?;
    let applied = apply(run.legs_mut()?, &records)?;
    println!(
        "{} kept exits in {LEDGER}: {} put back, {} already in the map.",
        records.len(),
        applied.changed,
        applied.held
    );
    for missing in &applied.unmatched {
        println!("  {missing}");
    }
    if args.flag("check") {
        if applied.changed > 0 || !applied.unmatched.is_empty() {
            println!("The map does not hold every exit the ledger keeps.");
            return Ok(1);
        }
        return Ok(0);
    }
    if !applied.unmatched.is_empty() {
        return Err(format!(
            "{} records could not be applied",
            applied.unmatched.len()
        ));
    }
    run.finish(args.flag("write"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn legs() -> Vec<Value> {
        pyjson::loads(
            r#"[{"from": "binghamton_ny_us", "to": "albany_ny_us", "miles": 140.0, "corridor": {"interchanges": [
                {"at_mi": 10.0, "exit_ref": "2", "destinations": ["Windsor"], "via": "", "source": "read"},
                {"at_mi": 20.1, "exit_ref": "4", "destinations": ["Sanitaria Springs"], "via": "", "source": "read"},
                {"at_mi": 40.0, "exit_ref": "16", "destinations": ["Unadilla"], "via": "", "source": "read"}
            ]}}]"#,
        )
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
    }

    fn line(exit: &str, replaces: &str) -> String {
        format!(
            r#"{{"leg": "binghamton_ny_us:albany_ny_us", "exit": {exit}, "replaces": "{replaces}", "source": "the map before the 2026-12-14 refresh", "reason": "no agency list gives the new number"}}"#
        )
    }

    fn refs(legs: &[Value]) -> Vec<(String, f64)> {
        legs[0]
            .get("corridor")
            .and_then(|c| c.get("interchanges"))
            .and_then(Value::as_array)
            .unwrap()
            .iter()
            .map(|x| (exit_ref(x).to_string(), at_mi(x)))
            .collect()
    }

    #[test]
    fn a_kept_record_replaces_a_renumbered_exit_once() {
        let records = parse(&line(
            r#"{"at_mi": 20.0, "exit_ref": "3", "destinations": ["Sanitaria Springs"], "via": "", "source": "read"}"#,
            "4",
        ))
        .unwrap();
        let mut legs = legs();
        let first = apply(&mut legs, &records).unwrap();
        assert_eq!((first.changed, first.held), (1, 0));
        assert_eq!(
            refs(&legs),
            [
                ("2".to_string(), 10.0),
                ("3".to_string(), 20.0),
                ("16".to_string(), 40.0)
            ]
        );
        let again = apply(&mut legs, &records).unwrap();
        assert_eq!((again.changed, again.held), (0, 1));
    }

    #[test]
    fn a_kept_record_goes_in_where_the_read_left_nothing() {
        let records = parse(&line(
            r#"{"at_mi": 30.0, "exit_ref": "9", "destinations": ["Afton"], "via": "", "source": "read"}"#,
            "",
        ))
        .unwrap();
        let mut legs = legs();
        apply(&mut legs, &records).unwrap();
        let got: Vec<String> = refs(&legs).into_iter().map(|r| r.0).collect();
        assert_eq!(got, ["2", "4", "9", "16"]);
    }

    #[test]
    fn a_replaced_exit_that_is_not_there_is_an_error() {
        let records = parse(&line(
            r#"{"at_mi": 30.0, "exit_ref": "9", "destinations": [], "via": "", "source": "read"}"#,
            "10",
        ))
        .unwrap();
        let applied = apply(&mut legs(), &records).unwrap();
        assert_eq!(applied.changed, 0);
        assert_eq!(applied.unmatched.len(), 1);
        assert!(applied.unmatched[0].contains("no exit 10 within"));
    }

    #[test]
    fn the_check_fails_on_a_tree_that_lacks_a_kept_record() {
        let records = parse(&line(
            r#"{"at_mi": 30.0, "exit_ref": "9", "destinations": [], "via": "", "source": "read"}"#,
            "",
        ))
        .unwrap();
        // What --check reads: a change means the tree did not hold it.
        let applied = apply(&mut legs(), &records).unwrap();
        assert_eq!(applied.changed, 1);
    }

    #[test]
    fn a_record_without_a_reason_or_an_exit_is_refused() {
        assert!(parse(r#"{"leg": "a:b", "exit": {"at_mi": 1.0}, "source": "s"}"#).is_err());
        assert!(parse(r#"{"leg": "a:b", "source": "s", "reason": "r"}"#).is_err());
    }
}
