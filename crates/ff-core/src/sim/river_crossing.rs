//! The water under the truck and its name, in one state.
//!
//! Water is every river, lake, reservoir, bay, sound, strait, harbour and
//! the like the road crosses (the `river` and `water` landmarks). A river is
//! a point; a lake or bay is a span from shore to shore, and the water plays
//! the whole span. The name is said once, where the truck reaches the water.
//! Water the map cannot name in English is kept with no line
//! ([`Withheld::NoLine`]): the sound plays, nothing is said.
//!
//! A player heard the river under the truck with no name at 11 of 18
//! crossings (2026-11-27): the water played at every river, but the name was
//! thinned like scenery, by the chatter budget and the town spacing. The
//! ruling is one water sound, one name. So the name is no longer a roadside
//! callout of its own: it comes from the same transition that starts the
//! water, and the two cannot disagree.
//!
//! `Trip` resolves the route's water once ([`RouteRiver`]) and moves
//! [`RiverCrossing`] every tick. Its `water` is the [`Water`] state the
//! river bed follows; `river` is the water that sound is for. "Near" water
//! `i` means within [`RIVER_SPAN_MI`] of its span.
//!
//! | from                  | event                       | to                    | says |
//! |-----------------------|-----------------------------|-----------------------|------|
//! | `Away`                | `Tick` near river `i`       | `Over`, river `i`     | `i`'s name, unless a named bridge covers `i` |
//! | `Away`                | `Tick` near lake or bay `i` | `Over`, water `i`     | `i`'s name, unless a named bridge covers `i` |
//! | `Away`                | `Tick` near water `i` with no line | `Over`, water `i` | nothing (logged as no line) |
//! | `Over`, water `i`     | `Tick` inside `i`'s span    | `Over`, water `i`     | nothing: the water lasts the span |
//! | `Away`                | `Tick` on a water bridge    | `Over`, no river      | nothing (the bridge says its own line) |
//! | `Away`                | `Tick`, near nothing        | `Away`                | nothing |
//! | `Over`, river `i`     | `Tick` near `i`             | `Over`, river `i`     | nothing |
//! | `Over`, river `i`     | `Tick` near river `j`       | `Over`, river `j`     | nothing: the water runs on as one sound |
//! | `Over`, no name said yet | `Tick` near water `j` with a line | `Over`, water `j` | `j`'s name: the first name the water has |
//! | `Over`                | `Tick`, hold runs out       | `Away`                | nothing |
//! | any                   | `Placed`                    | `Over` or `Away`      | nothing (a staged or resumed drive) |
//!
//! Every river whose name is not said is reported as [`RiverCall::Withheld`]
//! with the reason, so a log settles the next report.

use crate::sim::outside::{Water, WaterEvent, RIVER_HOLD_S, RIVER_SPAN_MI};

/// One water crossing on the route in route miles, resolved for the trip's
/// direction.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RouteRiver {
    /// Where the truck reaches the water.
    pub at_mi: f64,
    /// Where it leaves: `at_mi` for a river point, the far shore for a span.
    pub to_mi: f64,
    /// The water's name as the map writes it ("Chalk River", "Tampa Bay").
    pub name: String,
    /// The kind of water: "river", "lake", "reservoir", "bay"...
    pub kind: String,
    /// The line with a full stop ("Crossing Tampa Bay."), or empty when the
    /// name is not said.
    pub spoken: String,
    /// A named bridge spans this crossing, so the bridge's line (or the
    /// toll line that named it) is the crossing's one name.
    pub under_bridge: bool,
}

/// Why a river's name was not said at its water.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Withheld {
    /// A named bridge spans the crossing.
    Bridge,
    /// The water from the river before it was still playing.
    MergedWater,
    /// The water has no line: no name, or water already named on the leg.
    NoLine,
}

impl Withheld {
    /// The reason's key, as the agent server or a test names it:
    /// `named_bridge` (a named bridge covers the crossing) or `merged_water`
    /// (its water ran on from the river before).
    pub fn key(self) -> &'static str {
        match self {
            Withheld::Bridge => "named_bridge",
            Withheld::MergedWater => "merged_water",
            Withheld::NoLine => "no_line",
        }
    }
}

/// What a transition asks for, by index into the route's rivers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RiverCall {
    Say(usize),
    Withheld(usize, Withheld),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RiverEvent {
    /// Real time passed with the truck at `at_mi`; `water_bridge` is whether
    /// it is on a named bridge over water, which is water its whole length.
    Tick {
        dt_real_s: f64,
        at_mi: f64,
        water_bridge: bool,
    },
    /// The truck was put at `at_mi`: the state follows and nothing is said.
    Placed { at_mi: f64, water_bridge: bool },
}

/// The water under the truck, the crossing it is for, and the last one named.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RiverCrossing {
    pub water: Water,
    /// The river the water playing now (or last) was for.
    pub river: Option<usize>,
    /// The last river whose name was said.
    pub last_named: Option<usize>,
    /// A name (or a bridge's own line) has been said since the water came
    /// on. Water that starts with no line, then runs into a named lake,
    /// says the lake (director, 2026-12-09: Lake Pontchartrain westbound at
    /// LaPlace, after an unnamed pond).
    pub named_over: bool,
}

/// The water whose span lies within [`RIVER_SPAN_MI`] of `at_mi`, nearest
/// first (inside a span is distance 0; a tie goes to the one reached first).
/// `rivers` is sorted by `at_mi`.
pub fn river_near(rivers: &[RouteRiver], at_mi: f64) -> Option<usize> {
    let gap = |r: &RouteRiver| {
        if at_mi < r.at_mi {
            r.at_mi - at_mi
        } else {
            (at_mi - r.to_mi.max(r.at_mi)).max(0.0)
        }
    };
    rivers
        .iter()
        .enumerate()
        .take_while(|(_, r)| r.at_mi <= at_mi + RIVER_SPAN_MI)
        .filter(|(_, r)| gap(r) <= RIVER_SPAN_MI)
        .min_by(|(_, a), (_, b)| gap(a).total_cmp(&gap(b)))
        .map(|(i, _)| i)
}

impl RiverCrossing {
    /// The state after `event`, and what it asks for. The only place the
    /// water and the river's name move.
    pub fn next(
        self,
        event: RiverEvent,
        rivers: &[RouteRiver],
    ) -> (RiverCrossing, Option<RiverCall>) {
        match event {
            RiverEvent::Placed {
                at_mi,
                water_bridge,
            } => {
                let near = river_near(rivers, at_mi);
                let water = if near.is_some() || water_bridge {
                    Water::Over {
                        hold_s: RIVER_HOLD_S,
                    }
                } else {
                    Water::Away
                };
                let state = RiverCrossing {
                    water,
                    river: near.or(self.river),
                    last_named: self.last_named,
                    // A staged or resumed drive in the water says nothing.
                    named_over: water.is_over(),
                };
                (state, None)
            }
            RiverEvent::Tick {
                dt_real_s,
                at_mi,
                water_bridge,
            } => {
                let near = river_near(rivers, at_mi);
                let water = self.water.next(WaterEvent::Tick {
                    dt_real_s,
                    near: near.is_some() || water_bridge,
                });
                let mut state = RiverCrossing { water, ..self };
                if !water.is_over() {
                    state.named_over = false;
                } else if !self.water.is_over() && near.is_none() {
                    // Onto a water bridge: the bridge says its own line.
                    state.named_over = true;
                }
                let Some(i) = near else {
                    return (state, None);
                };
                if self.river == Some(i) {
                    return (state, None);
                }
                state.river = Some(i);
                let call = if rivers[i].under_bridge {
                    state.named_over = true;
                    RiverCall::Withheld(i, Withheld::Bridge)
                } else if self.water.is_over() && self.named_over {
                    RiverCall::Withheld(i, Withheld::MergedWater)
                } else if rivers[i].spoken.is_empty() {
                    RiverCall::Withheld(i, Withheld::NoLine)
                } else {
                    state.last_named = Some(i);
                    state.named_over = true;
                    RiverCall::Say(i)
                };
                (state, Some(call))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn river(at: f64, name: &str, under_bridge: bool) -> RouteRiver {
        RouteRiver {
            at_mi: at,
            to_mi: at,
            name: name.into(),
            kind: "river".into(),
            spoken: format!("{name}."),
            under_bridge,
        }
    }

    fn lake(at: f64, to: f64, name: &str, spoken: &str) -> RouteRiver {
        RouteRiver {
            at_mi: at,
            to_mi: to,
            name: name.into(),
            kind: "lake".into(),
            spoken: spoken.into(),
            under_bridge: false,
        }
    }

    fn tick(dt: f64, at: f64) -> RiverEvent {
        RiverEvent::Tick {
            dt_real_s: dt,
            at_mi: at,
            water_bridge: false,
        }
    }

    #[test]
    fn the_transition_table() {
        let rivers = vec![
            river(10.0, "Chalk River", false),
            river(10.5, "Indian River", false),
            river(20.0, "Saint Lawrence River", true),
            river(30.0, "Seine River", false),
        ];
        let s = RiverCrossing::default();

        // Away, near nothing: nothing.
        let (s, call) = s.next(tick(0.1, 5.0), &rivers);
        assert_eq!(s.water, Water::Away);
        assert_eq!(call, None);

        // Away to Over at a river: its name.
        let (s, call) = s.next(tick(0.1, 10.0), &rivers);
        assert!(s.water.is_over());
        assert_eq!(call, Some(RiverCall::Say(0)));
        assert_eq!(s.last_named, Some(0));

        // Over to Over at the same river: nothing.
        let (s, call) = s.next(tick(0.1, 10.1), &rivers);
        assert!(s.water.is_over());
        assert_eq!(call, None);

        // A second river inside the first's hold: one water, the first name.
        let (s, call) = s.next(tick(1.0, 10.5), &rivers);
        assert!(s.water.is_over());
        assert_eq!(call, Some(RiverCall::Withheld(1, Withheld::MergedWater)));
        assert_eq!(s.last_named, Some(0));
        let (s, call) = s.next(tick(0.1, 10.55), &rivers);
        assert_eq!(call, None, "reported once");

        // The hold runs out: Away, nothing said.
        let (s, call) = s.next(tick(RIVER_HOLD_S + 0.1, 12.0), &rivers);
        assert_eq!(s.water, Water::Away);
        assert_eq!(call, None);

        // A river a named bridge spans: the water, and the bridge's line.
        let (s, call) = s.next(tick(0.1, 20.0), &rivers);
        assert!(s.water.is_over());
        assert_eq!(call, Some(RiverCall::Withheld(2, Withheld::Bridge)));
        let (s, _) = s.next(tick(RIVER_HOLD_S + 0.1, 22.0), &rivers);
        assert_eq!(s.water, Water::Away);

        // A water bridge with no river point: water, no river name.
        let (s, call) = s.next(
            RiverEvent::Tick {
                dt_real_s: 0.1,
                at_mi: 25.0,
                water_bridge: true,
            },
            &rivers,
        );
        assert!(s.water.is_over());
        assert_eq!(call, None);
        let (s, _) = s.next(tick(RIVER_HOLD_S + 0.1, 26.0), &rivers);

        // Placed on a river: the water, no name.
        let (s, call) = s.next(
            RiverEvent::Placed {
                at_mi: 30.0,
                water_bridge: false,
            },
            &rivers,
        );
        assert!(s.water.is_over());
        assert_eq!(call, None);
        assert_eq!(s.river, Some(3));
        // And the next tick on it says nothing either.
        let (_, call) = s.next(tick(0.1, 30.05), &rivers);
        assert_eq!(call, None);
    }

    #[test]
    fn two_separate_water_sounds_get_two_names() {
        let rivers = vec![
            river(10.0, "Muskrat River", false),
            river(13.0, "Petawawa River", false),
        ];
        let s = RiverCrossing::default();
        let (s, a) = s.next(tick(0.1, 10.0), &rivers);
        let (s, _) = s.next(tick(RIVER_HOLD_S + 0.1, 12.0), &rivers);
        let (_, b) = s.next(tick(0.1, 13.0), &rivers);
        assert_eq!((a, b), (Some(RiverCall::Say(0)), Some(RiverCall::Say(1))));
    }

    #[test]
    fn the_nearest_river_in_the_span_is_the_one_under_the_truck() {
        let rivers = vec![river(10.0, "A", false), river(10.2, "B", false)];
        assert_eq!(river_near(&rivers, 10.05), Some(0));
        assert_eq!(river_near(&rivers, 10.15), Some(1));
        assert_eq!(river_near(&rivers, 10.5), None);
        assert_eq!(river_near(&[], 10.0), None);
    }

    #[test]
    fn a_lake_is_named_once_and_plays_its_whole_span() {
        let water = vec![
            lake(
                10.0,
                15.5,
                "Lake Pontchartrain",
                "Crossing Lake Pontchartrain.",
            ),
            lake(20.0, 20.4, "Turnagain Arm", ""),
            river(30.0, "Pearl River", false),
        ];
        let s = RiverCrossing::default();

        // Away to Over at the near shore: the lake's name.
        let (mut s, call) = s.next(tick(0.1, 9.9), &water);
        assert_eq!(call, Some(RiverCall::Say(0)));
        // Over the whole span, ticks far apart in real time: still Over,
        // nothing more said.
        let mut at = 10.0;
        while at <= 15.5 {
            let (next, call) = s.next(tick(RIVER_HOLD_S * 2.0, at), &water);
            assert!(next.water.is_over(), "water stops at {at}");
            assert_eq!(call, None, "said again at {at}");
            s = next;
            at += 0.25;
        }
        // Past the far shore the hold runs out.
        let (s, _) = s.next(tick(RIVER_HOLD_S + 0.1, 16.0), &water);
        assert_eq!(s.water, Water::Away);

        // Water with no line: the sound, nothing said, the last named kept.
        let (s, call) = s.next(tick(0.1, 20.1), &water);
        assert!(s.water.is_over());
        assert_eq!(call, Some(RiverCall::Withheld(1, Withheld::NoLine)));
        assert_eq!(s.last_named, Some(0));
        let (s, _) = s.next(tick(RIVER_HOLD_S + 0.1, 25.0), &water);

        // A river after it is said as before.
        let (s, call) = s.next(tick(0.1, 30.0), &water);
        assert_eq!(call, Some(RiverCall::Say(2)));
        assert_eq!(s.last_named, Some(2));
    }

    #[test]
    fn placed_inside_a_lake_plays_the_water_and_says_nothing() {
        let water = vec![lake(
            10.0,
            15.5,
            "Lake Pontchartrain",
            "Crossing Lake Pontchartrain.",
        )];
        let (s, call) = RiverCrossing::default().next(
            RiverEvent::Placed {
                at_mi: 12.0,
                water_bridge: false,
            },
            &water,
        );
        assert!(s.water.is_over());
        assert_eq!((call, s.river), (None, Some(0)));
        let (_, call) = s.next(tick(0.1, 12.1), &water);
        assert_eq!(call, None);
    }

    #[test]
    fn water_with_no_line_hands_its_sound_to_the_first_name() {
        // Westbound at LaPlace: an unnamed pond, then Lake Pontchartrain
        // inside the pond's hold. The lake is the first name the water has.
        let water = vec![
            lake(20.0, 20.4, "", ""),
            lake(
                21.0,
                23.2,
                "Lake Pontchartrain",
                "Crossing Lake Pontchartrain.",
            ),
            river(23.25, "Bayou", false),
        ];
        let s = RiverCrossing::default();
        let (s, call) = s.next(tick(0.1, 20.1), &water);
        assert_eq!(call, Some(RiverCall::Withheld(0, Withheld::NoLine)));
        assert!(!s.named_over);
        let (s, call) = s.next(tick(0.5, 21.0), &water);
        assert!(s.water.is_over());
        assert_eq!(call, Some(RiverCall::Say(1)));
        // Once named, the next water in the same sound is merged.
        let (_, call) = s.next(tick(0.5, 23.25), &water);
        assert_eq!(call, Some(RiverCall::Withheld(2, Withheld::MergedWater)));
    }

    #[test]
    fn inside_a_span_beats_a_point_beside_it() {
        let water = vec![
            lake(10.0, 12.0, "A Lake", "Crossing A Lake."),
            river(12.1, "B River", false),
        ];
        assert_eq!(river_near(&water, 11.95), Some(0));
        assert_eq!(river_near(&water, 12.1), Some(1));
        assert_eq!(river_near(&water, 9.8), None);
        assert_eq!(river_near(&water, 9.9), Some(0));
    }
}
