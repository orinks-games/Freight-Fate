//! Water crossings on the whole map, as `cargo tools osm-water` placed them.
//!
//! Every spoken water line follows the article rule in
//! `ff_core::data::water_names`, a leg never names the same water twice
//! within one crossing, one stretch of water has one name, and no gulf, sea
//! or ocean and no bracketed note is spoken.

use crate::data_support::world;
use ff_core::data::water_names::crossing_line;
use ff_core::sim::outside::RIVER_SPAN_MI;

#[test]
#[cfg_attr(
    not(feature = "slow-tests"),
    ignore = "reads every leg's landmarks; run with cargo test-all"
)]
fn every_water_line_follows_the_article_rule() {
    let mut checked = 0;
    for leg in &world().legs {
        for lm in leg.landmarks().iter().filter(|lm| lm.is_water()) {
            if !lm.silent.is_empty() {
                assert!(
                    lm.spoken.is_empty(),
                    "{}:{} {} is silent ({}) yet has a line",
                    leg.a,
                    leg.b,
                    lm.name,
                    lm.silent
                );
                continue;
            }
            let want = crossing_line(&lm.name, &lm.water);
            assert_eq!(
                want.as_deref(),
                Some(lm.spoken.as_str()),
                "{}:{} {} at mile {:.2}",
                leg.a,
                leg.b,
                lm.name,
                lm.at_mi
            );
            checked += 1;
        }
    }
    assert!(checked > 5_000, "only {checked} spoken water records");
}

#[test]
#[cfg_attr(
    not(feature = "slow-tests"),
    ignore = "reads every leg's landmarks; run with cargo test-all"
)]
fn no_leg_names_one_water_twice_in_one_crossing() {
    for leg in &world().legs {
        let spoken: Vec<_> = leg
            .landmarks()
            .iter()
            .filter(|lm| lm.is_water() && lm.silent.is_empty())
            .collect();
        for (i, a) in spoken.iter().enumerate() {
            let (a_from, a_to) = a.water_span();
            for b in spoken.iter().skip(i + 1) {
                if a.name != b.name {
                    continue;
                }
                let (b_from, b_to) = b.water_span();
                let gap = (b_from - a_to).max(a_from - b_to);
                assert!(
                    gap > RIVER_SPAN_MI,
                    "{}:{} names {} at {a_from:.2} and {b_from:.2}",
                    leg.a,
                    leg.b,
                    a.name
                );
            }
        }
    }
}

/// Where named waters cover the same stretch, one says its name: no two
/// spoken spans on a leg overlap by half the shorter or more (director,
/// 2026-12-09). A point inside a span is not a span and may speak.
#[test]
#[cfg_attr(
    not(feature = "slow-tests"),
    ignore = "reads every leg's landmarks; run with cargo test-all"
)]
fn one_name_per_stretch_of_water() {
    for leg in &world().legs {
        let spans: Vec<_> = leg
            .landmarks()
            .iter()
            .filter(|lm| lm.is_water() && lm.silent.is_empty() && lm.to_mi > lm.at_mi)
            .collect();
        for (i, a) in spans.iter().enumerate() {
            for b in spans.iter().skip(i + 1) {
                let shorter = (a.to_mi - a.at_mi).min(b.to_mi - b.at_mi);
                let shared = a.to_mi.min(b.to_mi) - a.at_mi.max(b.at_mi);
                assert!(
                    shared < 0.5 * shorter,
                    "{}:{} names {} and {} on one stretch at mile {:.2}",
                    leg.a,
                    leg.b,
                    a.name,
                    b.name,
                    a.at_mi
                );
            }
        }
    }
}

/// A gulf, sea or ocean plays its water and is never named, and no spoken
/// water line carries a mapper's bracketed note.
#[test]
#[cfg_attr(
    not(feature = "slow-tests"),
    ignore = "reads every leg's landmarks; run with cargo test-all"
)]
fn no_open_sea_or_bracket_is_spoken() {
    for leg in &world().legs {
        for lm in leg
            .landmarks()
            .iter()
            .filter(|lm| lm.is_water() && lm.silent.is_empty())
        {
            assert!(
                !matches!(lm.water.as_str(), "gulf" | "sea" | "ocean"),
                "{}:{} speaks {} ({})",
                leg.a,
                leg.b,
                lm.name,
                lm.water
            );
            assert!(
                !lm.spoken.contains('(') && !lm.spoken.contains(')'),
                "{}:{} speaks \"{}\"",
                leg.a,
                leg.b,
                lm.spoken
            );
        }
    }
}
