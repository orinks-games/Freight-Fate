//! Spacing a leg's exits for speech, an interchange at a time.

use ff_core::data::pavement::Ways;

use super::discover::{ExitNodes, MIN_EXIT_SPACING_MI};
use std::collections::HashSet;

use super::record::{bare_ref, ours, str_of, terminal_node, ways_of, EXIT_SOURCES};
use crate::pyjson::{Object, Value};

/// A numbered junction read as signed both ways (a node where the two
/// carriageways meet, or one on a two-way stretch) beside a junction of the
/// same number on one carriageway is the other way's exit; beside one on
/// each carriageway it is neither's, and goes. Otherwise a driver going the
/// directed junction's way would hear the exit twice (I-40 exit 447 by
/// Hartford, Tennessee).
pub(super) fn settle_both_ways(exits: Vec<ExitNodes>) -> Vec<ExitNodes> {
    let directed: Vec<(String, f64, Ways)> = exits
        .iter()
        .filter(|e| e.ways != Ways::Both && !e.exit_ref.is_empty())
        .map(|e| (e.exit_ref.clone(), e.at_mi, e.ways))
        .collect();
    exits
        .into_iter()
        .filter_map(|mut e| {
            if e.ways != Ways::Both || e.exit_ref.is_empty() {
                return Some(e);
            }
            let near = |w: Ways| {
                directed.iter().any(|(r, mi, dw)| {
                    *dw == w && *r == e.exit_ref && (mi - e.at_mi).abs() < MIN_EXIT_SPACING_MI
                })
            };
            match (near(Ways::Forward), near(Ways::Reverse)) {
                (true, true) => None,
                (true, false) => {
                    e.ways = Ways::Reverse;
                    Some(e)
                }
                (false, true) => {
                    e.ways = Ways::Forward;
                    Some(e)
                }
                (false, false) => Some(e),
            }
        })
        .collect()
}

/// A numbered exit [`super::record::read_leg`] read and then dropped, and why, for the
/// junction audit.
#[derive(Debug, Clone)]
pub struct Dropped {
    pub exit_ref: String,
    pub ways: Ways,
    pub at_mi: f64,
    pub why: &'static str,
}

impl Dropped {
    pub(super) fn from_record(record: &Object, at_mi: f64, why: &'static str) -> Self {
        Self {
            exit_ref: bare_ref(record),
            ways: ways_of(record),
            at_mi,
            why,
        }
    }

    pub(super) fn of(e: &ExitNodes, why: &'static str) -> Self {
        Self {
            exit_ref: e.exit_ref.clone(),
            ways: e.ways,
            at_mi: e.at_mi,
            why,
        }
    }
}

pub const NO_RAMP: &str = "no ramp leaves it this way";
pub const BY_HAND_SET: &str = "within two miles of an exit set by hand";
pub const BY_KEPT_OLD: &str =
    "within two miles of an old exit kept for a road stop, a street chain or its number";
pub const SPACED: &str = "spaced out for an exit within two miles";

/// Two sides of one interchange carry its number this near each other at
/// most: the carriageways' junctions of a wide diamond sit up to a mile
/// apart along the line (I-75 exit 310 by Calhoun, 24.2 and 25.2).
/// Assumed, the [`MIN_EXIT_SPACING_MI`].
pub const SIDES_APART_MI: f64 = MIN_EXIT_SPACING_MI;

/// Space a leg's exits once, an interchange at a time, so a kept
/// interchange keeps both its sides. Each numbered exit is paired with the
/// nearest exit of the same number for the other way (within
/// [`SIDES_APART_MI`]); an unnumbered exit stands alone. The interchanges
/// are spaced greedily, the richest first, with the richer side's
/// richness, but two crowd each other only where they share a way of
/// travel. An interchange stands at the mile `anchor` gives one of its
/// sides (the leg's old exit of that number, so two exits the old spacing
/// kept apart stay apart), else at the mean mile of its sides. Returns the
/// kept interchanges, each the indices of its sides in `exits`.
pub fn space_interchanges<T>(
    exits: &[(ExitNodes, T, String)],
    richness: impl Fn(&(ExitNodes, T, String)) -> usize,
    anchor: impl Fn(&(ExitNodes, T, String)) -> Option<f64>,
) -> Vec<Vec<usize>> {
    let mut units: Vec<Vec<usize>> = Vec::new();
    let mut taken = vec![false; exits.len()];
    // Nearest pairs first, so a side pairs with its own interchange's
    // other side rather than a neighbour reusing the number.
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for (a, ea) in exits.iter().enumerate() {
        for (b, eb) in exits.iter().enumerate().skip(a + 1) {
            let (ea, eb) = (&ea.0, &eb.0);
            let gap = (ea.at_mi - eb.at_mi).abs();
            let other_way = matches!(
                (ea.ways, eb.ways),
                (Ways::Forward, Ways::Reverse) | (Ways::Reverse, Ways::Forward)
            );
            if other_way
                && !ea.exit_ref.is_empty()
                && ea.exit_ref == eb.exit_ref
                && gap <= SIDES_APART_MI
            {
                pairs.push((gap, a, b));
            }
        }
    }
    pairs.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
    for (_, a, b) in pairs {
        if !taken[a] && !taken[b] {
            taken[a] = true;
            taken[b] = true;
            units.push(vec![a, b]);
        }
    }
    for (i, t) in taken.iter().enumerate() {
        if !t {
            units.push(vec![i]);
        }
    }
    let at = |u: &Vec<usize>| {
        u.iter()
            .find_map(|&i| anchor(&exits[i]))
            .unwrap_or_else(|| u.iter().map(|&i| exits[i].0.at_mi).sum::<f64>() / u.len() as f64)
    };
    let rich = |u: &Vec<usize>| u.iter().map(|&i| richness(&exits[i])).max().unwrap_or(0);
    // Two interchanges crowd each other only where a side of one and a side
    // of the other serve the same way and stand under two miles apart, by
    // their own places and by the interchanges' places alike: an old mile
    // keeps an interchange where it was, but never drops a side the driver
    // passes with no exit that way within two miles (Riverside to
    // Valencia's exit 30 eastbound, 1.8 miles from exit 32's old mile and
    // 2.1 from its eastbound side).
    // Two interchanges the leg already had, each at its own old mile, stay
    // as the leg had them (Kernersville's 227B and 224, 1.9 miles apart).
    let old_at = |u: &Vec<usize>| u.iter().find_map(|&i| anchor(&exits[i]));
    let crowds = |a: &Vec<usize>, b: &Vec<usize>| {
        let both_old = matches!((old_at(a), old_at(b)), (Some(x), Some(y)) if (x - y).abs() > 0.05);
        !both_old
            && (at(a) - at(b)).abs() < MIN_EXIT_SPACING_MI
            && a.iter().any(|&i| {
                b.iter().any(|&j| {
                    let (x, y) = (&exits[i].0, &exits[j].0);
                    (x.ways == Ways::Both || y.ways == Ways::Both || x.ways == y.ways)
                        && (x.at_mi - y.at_mi).abs() < MIN_EXIT_SPACING_MI
                })
            })
    };
    let mut order: Vec<usize> = (0..units.len()).collect();
    order.sort_by(|&a, &b| {
        rich(&units[b])
            .cmp(&rich(&units[a]))
            .then(at(&units[a]).total_cmp(&at(&units[b])))
    });
    // An interchange that loses on one way still serves the other way when
    // nothing kept crowds that side (I-205's exit 9 westbound on I-84, whose
    // eastbound side is within two miles of exit 7). That side keeps its
    // interchange's place in the order, ahead of poorer rivals (I-205's own
    // 21B on its ramp onto I-84 westbound).
    let mut keep: Vec<Vec<usize>> = Vec::new();
    for u in order {
        if keep.iter().all(|k| !crowds(&units[u], k)) {
            keep.push(units[u].clone());
        } else if units[u].len() > 1 {
            for &side in &units[u] {
                let alone = vec![side];
                if keep.iter().all(|k| !crowds(&alone, k)) {
                    keep.push(alone);
                }
            }
        }
    }
    keep.sort_by(|a, b| at(a).total_cmp(&at(b)));
    keep
}

/// Whether a record serves each way `ways` holds within two miles of
/// `at_mi` (a twentieth over, for records' miles rounded to a tenth).
pub fn serves_near(records: &[crate::pyjson::Value], ways: Ways, at_mi: f64) -> bool {
    let near = |forward: bool| {
        records
            .iter()
            .filter_map(crate::pyjson::Value::as_object)
            .any(|o| {
                super::record::ways_of(o).holds(forward)
                    && o.get("at_mi")
                        .and_then(crate::pyjson::Value::as_f64)
                        .is_some_and(|m| (m - at_mi).abs() <= MIN_EXIT_SPACING_MI + 0.05)
            })
    };
    [true, false]
        .into_iter()
        .filter(|f| ways.holds(*f))
        .all(near)
}

/// A leg's old numbered exits read by this tool or the Python, as
/// (number, mile, weight), for [`super::record::read_leg`]. Weight 2 when a road stop
/// links to the exit (`stop_miles`) or a street chain starts at one of its
/// ramp ends.
pub fn known_exits(
    old: &[Value],
    stop_miles: &[f64],
    chain_terminals: &HashSet<i64>,
) -> Vec<(String, f64, usize)> {
    old.iter()
        .filter_map(Value::as_object)
        .filter(|o| ours(&str_of(o, "source"), EXIT_SOURCES))
        .filter_map(|o| {
            let mi = o.get("at_mi")?.as_f64()?;
            let keyed = stop_miles.iter().any(|s| (s - mi).abs() <= 1e-6)
                || ["backward", "forward"]
                    .iter()
                    .any(|d| terminal_node(o, d).is_some_and(|n| chain_terminals.contains(&n)));
            Some((bare_ref(o), mi, 1 + usize::from(keyed)))
        })
        .filter(|(r, _, _)| !r.is_empty())
        .collect()
}

/// Whether two exit numbers name one interchange: they share a number once
/// letters and lists are set aside, so the old 647 is the 647A and 647B
/// of one side, 4A is the other side's 4, and 426 is in "426;428".
pub fn same_base(a: &str, b: &str) -> bool {
    let bases = |r: &str| -> Vec<String> {
        r.split(';')
            .map(|p| {
                p.trim()
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect::<String>()
            })
            .filter(|n| !n.is_empty())
            .collect()
    };
    let (a, b) = (bases(a), bases(b));
    a.iter().any(|n| b.contains(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exit 7 eastbound crowds exit 9's eastbound side out; westbound has
    /// no exit 7, so exit 9 stays for that way (I-84 east of Portland).
    #[test]
    fn a_side_with_no_rival_on_its_way_stays() {
        let exits = [
            side(8.4, "7", Ways::Forward),
            side(9.25, "9", Ways::Forward),
            side(9.85, "9", Ways::Reverse),
        ];
        let kept = space_interchanges(&exits, |e| usize::from(e.0.exit_ref == "7") * 100, |_| None);
        assert_eq!(kept, vec![vec![0], vec![2]]);
    }

    /// Exit 32's old both-ways mile is 49.4, but its eastbound side is at
    /// 49.14: exit 30 eastbound at 51.22 is 2.1 miles from any eastbound
    /// exit and stays (I-210, Riverside to Valencia).
    #[test]
    fn spacing_measures_a_side_from_its_own_place() {
        let exits = [
            side(49.14, "32", Ways::Forward),
            side(49.58, "32", Ways::Reverse),
            side(51.22, "30", Ways::Forward),
        ];
        let old = |e: &(ExitNodes, usize, String)| (e.0.exit_ref == "32").then_some(49.4);
        let kept = space_interchanges(&exits, |e| usize::from(e.0.exit_ref == "32") * 100, old);
        assert_eq!(kept, vec![vec![0, 1], vec![2]]);
    }

    fn side(at_mi: f64, exit_ref: &str, ways: Ways) -> (ExitNodes, usize, String) {
        (
            ExitNodes {
                at_mi,
                exit_ref: exit_ref.into(),
                name: String::new(),
                ways,
                nodes: Vec::new(),
            },
            0,
            String::new(),
        )
    }

    /// I-75 by Calhoun: 312 southbound sits 1.8 miles from 310's
    /// southbound side, which a road stop makes the heavier. Spaced a side
    /// at a time, 312 lost that side; spaced as interchanges (22.7 and
    /// 24.7), both keep both sides.
    #[test]
    fn a_kept_interchange_keeps_both_its_sides() {
        let exits = vec![
            side(22.43, "312", Ways::Forward),
            side(22.89, "312", Ways::Reverse),
            side(24.23, "310", Ways::Forward),
            side(25.15, "310", Ways::Reverse),
        ];
        let rich = |e: &(ExitNodes, usize, String)| if e.0.exit_ref == "310" { 200 } else { 100 };
        let kept = space_interchanges(&exits, rich, |_| None);
        assert_eq!(kept, vec![vec![0, 1], vec![2, 3]]);
    }

    /// Exits crowd each other only where they share a way of travel: a
    /// rest area on one side does not push out the other side's exit.
    #[test]
    fn exits_crowd_only_their_own_way() {
        let exits = vec![
            side(10.0, "", Ways::Forward),
            side(10.5, "12", Ways::Reverse),
            side(11.0, "13", Ways::Reverse),
        ];
        let kept = space_interchanges(&exits, |e| usize::from(!e.0.exit_ref.is_empty()), |_| None);
        assert_eq!(kept, vec![vec![0], vec![1]]);
    }

    /// I-35 north of Waco: the old 353 and 355 stood 2.2 miles apart, but
    /// their re-read sides average 1.9 apart. Placed at their old miles,
    /// the spacing keeps both, as it did before.
    #[test]
    fn old_exits_keep_the_spacing_they_had() {
        let exits = vec![
            side(19.0, "353", Ways::Forward),
            side(19.7, "353", Ways::Reverse),
            side(20.4, "355", Ways::Forward),
            side(22.1, "355", Ways::Reverse),
        ];
        let old = |e: &(ExitNodes, usize, String)| match e.0.exit_ref.as_str() {
            "353" => Some(18.7),
            "355" => Some(20.9),
            _ => None,
        };
        // Without them, 355 keeps only its southbound side, which has no
        // rival that way.
        assert_eq!(
            space_interchanges(&exits, |_| 1, |_| None),
            vec![vec![0, 1], vec![3]]
        );
        assert_eq!(
            space_interchanges(&exits, |_| 1, old),
            vec![vec![0, 1], vec![2, 3]]
        );
    }

    #[test]
    fn two_old_exits_under_two_miles_apart_both_stay() {
        let exits = vec![
            side(6.8, "227A", Ways::Forward),
            side(7.3, "227B", Ways::Forward),
            side(9.2, "224", Ways::Forward),
        ];
        let old = |e: &(ExitNodes, usize, String)| match e.0.exit_ref.as_str() {
            "227A" | "227B" => Some(7.5),
            "224" => Some(9.4),
            _ => None,
        };
        let rich = |e: &(ExitNodes, usize, String)| match e.0.exit_ref.as_str() {
            "227A" => 1,
            _ => 2,
        };
        assert_eq!(
            space_interchanges(&exits, rich, old),
            vec![vec![1], vec![2]]
        );
    }
}
