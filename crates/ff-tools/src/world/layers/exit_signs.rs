//! `exit-sign-corrections`: pin what an exit's sign says where the exit
//! tools read it wrong (`corrections/exit_signs.jsonl`).
//!
//! `osm-exits` reads an exit's sign from its ramp's `destination` and
//! `destination:ref` tags, and `osm-exit-routes` names each bare number by
//! the road route relation or road way of that number near the exit. Ontario
//! signs often carry a number no nearby road answers to (Toronto's 2 on
//! Lake Shore Boulevard, 450 on Fifty Road), and the street the sign names
//! sits in `destination:street`, which neither tool reads. A record here
//! sets the exit's `via` and `destinations` to what the sign says, read from
//! the ramp's own tags; where no source names the number's road, the number
//! is dropped and the street or town the sign also names is kept.
//!
//! ```text
//! cargo tools exit-sign-corrections            # dry run: what would change
//! cargo tools exit-sign-corrections --write    # apply, then index-world
//! cargo tools exit-sign-corrections --check    # fail when a record does not hold
//! ```
//!
//! One JSON record per line, sorted by `leg` then `exit_ref`:
//! `leg` ("from:to", as stored), `exit_ref`, `via` (the road the exit is
//! for, or empty), `destinations` (the places and streets it signs) and
//! `source` (what was read, and where), and `ways` when it pins the sign
//! for the drive back (`reverse`). With no `ways` the record pins the
//! forward sign, the leg's own direction, as every record did before the
//! exit tool read the two carriageways apart. A record that matches no exit
//! on its leg is an error: the exit was renumbered or the leg rebuilt, and
//! the record needs a look.

use ff_core::data::pavement::Ways;

use super::{corridor_mut, exit_holds, ledger_ways, leg_id, Run};
use crate::cli::{Args, Spec};
use crate::pyjson::{self, Value};
use crate::util::Result;

const USAGE: &str = "usage: exit-sign-corrections [--write | --check]";

/// The ledger, under the world source tree.
pub const LEDGER: &str = "corrections/exit_signs.jsonl";

/// What a corrected exit's `source` gains, once.
const NOTE_MARK: &str = "Sign corrected in corrections/exit_signs.jsonl";

/// One pinned exit sign.
#[derive(Debug, Clone, PartialEq)]
pub struct SignRecord {
    pub leg: String,
    pub exit_ref: String,
    pub via: String,
    pub destinations: Vec<String>,
    pub source: String,
    /// The way of travel the sign is pinned for.
    pub ways: Ways,
}

/// The records of a ledger's text, in order. Blank lines are skipped.
pub fn parse(text: &str) -> Result<Vec<SignRecord>> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let value = pyjson::loads(line).map_err(|e| format!("{LEDGER} line {}: {e}", n + 1))?;
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
        let need = |key: &str| {
            text(key)
                .filter(|v| key == "via" || !v.trim().is_empty())
                .ok_or_else(|| format!("{LEDGER} line {}: no {key}", n + 1))
        };
        let destinations = value
            .get("destinations")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("{LEDGER} line {}: no destinations", n + 1))?
            .iter()
            .map(|d| d.as_str().map(str::to_string))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| format!("{LEDGER} line {}: a destination is not text", n + 1))?;
        out.push(SignRecord {
            leg: need("leg")?,
            exit_ref: need("exit_ref")?,
            via: need("via")?,
            destinations,
            source: need("source")?,
            ways: ledger_ways(&value, &format!("{LEDGER} line {}", n + 1))?,
        });
    }
    Ok(out)
}

/// Whether the exit already says what the record pins.
fn holds(exit: &Value, record: &SignRecord) -> bool {
    let via = exit.get("via").and_then(Value::as_str).unwrap_or("");
    let dests: Vec<&str> = exit
        .get("destinations")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    via == record.via
        && dests.len() == record.destinations.len()
        && dests.iter().zip(&record.destinations).all(|(a, b)| a == b)
}

/// What applying the ledger found: exits changed, exits already right, and
/// the records that matched no exit.
#[derive(Debug, Default)]
pub struct Applied {
    pub changed: usize,
    pub held: usize,
    pub unmatched: Vec<String>,
}

/// Set every exit a record names to the record's sign.
pub fn apply(legs: &mut [Value], records: &[SignRecord]) -> Result<Applied> {
    let mut applied = Applied::default();
    for record in records {
        let mut matched = false;
        for leg in legs.iter_mut() {
            if leg_id(leg) != record.leg {
                continue;
            }
            let corridor = corridor_mut(leg)?;
            let Some(exits) = corridor
                .get_mut("interchanges")
                .and_then(Value::as_array_mut)
            else {
                continue;
            };
            for exit in exits.iter_mut() {
                let exit_ref = exit.get("exit_ref").and_then(Value::as_str).unwrap_or("");
                if exit_ref != record.exit_ref || !exit_holds(exit, record.ways) {
                    continue;
                }
                matched = true;
                if holds(exit, record) {
                    applied.held += 1;
                    continue;
                }
                let Some(obj) = exit.as_object_mut() else {
                    continue;
                };
                obj.insert("via", Value::from(record.via.clone()));
                obj.insert(
                    "destinations",
                    Value::Array(
                        record
                            .destinations
                            .iter()
                            .map(|d| Value::from(d.clone()))
                            .collect(),
                    ),
                );
                let source = obj
                    .get("source")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if !source.contains(NOTE_MARK) {
                    obj.insert(
                        "source",
                        Value::from(format!("{source} {NOTE_MARK}: {}", record.source)),
                    );
                }
                applied.changed += 1;
            }
        }
        if !matched {
            applied.unmatched.push(format!(
                "{} exit {} ({})",
                record.leg,
                record.exit_ref,
                record.ways.name()
            ));
        }
    }
    Ok(applied)
}

/// Read the ledger, or no records when there is none.
pub fn load() -> Result<Vec<SignRecord>> {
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
        "{} exit signs in {LEDGER}: {} exits changed, {} already as signed.",
        records.len(),
        applied.changed,
        applied.held
    );
    for missing in &applied.unmatched {
        println!("  no such exit: {missing}");
    }
    if args.flag("check") {
        if applied.changed > 0 || !applied.unmatched.is_empty() {
            println!("The map does not say what the ledger pins.");
            return Ok(1);
        }
        return Ok(0);
    }
    if !applied.unmatched.is_empty() {
        return Err(format!("{} records match no exit", applied.unmatched.len()));
    }
    run.finish(args.flag("write"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn legs() -> Vec<Value> {
        pyjson::loads(
            r#"[{"from": "a", "to": "b", "miles": 10.0, "corridor": {"interchanges": [
                {"at_mi": 5.0, "exit_ref": "78", "via": "450", "destinations": [], "source": "read"}
            ]}}]"#,
        )
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
    }

    #[test]
    fn a_record_sets_the_sign_once_and_then_holds() {
        let records = parse(
            r#"{"leg": "a:b", "exit_ref": "78", "via": "", "destinations": ["Fifty Road"], "source": "read from the ramp"}"#,
        )
        .unwrap();
        let mut legs = legs();
        let first = apply(&mut legs, &records).unwrap();
        assert_eq!((first.changed, first.held), (1, 0));
        let exit = &legs[0]
            .get("corridor")
            .unwrap()
            .get("interchanges")
            .unwrap()
            .as_array()
            .unwrap()[0];
        assert_eq!(exit.get("via").and_then(Value::as_str), Some(""));
        assert!(exit
            .get("source")
            .and_then(Value::as_str)
            .unwrap()
            .ends_with("read from the ramp"));
        let again = apply(&mut legs, &records).unwrap();
        assert_eq!((again.changed, again.held), (0, 1));
    }

    #[test]
    fn a_record_for_a_missing_exit_is_reported() {
        let records = parse(
            r#"{"leg": "a:b", "exit_ref": "79", "via": "", "destinations": ["Fifty Road"], "source": "read"}"#,
        )
        .unwrap();
        let applied = apply(&mut legs(), &records).unwrap();
        assert_eq!(applied.unmatched, vec!["a:b exit 79 (forward)".to_string()]);
    }

    #[test]
    fn a_record_without_a_source_is_refused() {
        assert!(
            parse(r#"{"leg": "a:b", "exit_ref": "78", "via": "", "destinations": []}"#).is_err()
        );
    }
}
