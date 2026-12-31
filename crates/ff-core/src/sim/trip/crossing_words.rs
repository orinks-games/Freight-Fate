//! The surveyed boundary, in either travel direction.
use crate::data::place_article::with_article;
use crate::data::route_words::spoken_road;
use crate::data::world_models::{Leg, StateCrossing};
use crate::sim::trip_models::NavigationCue;

impl NavigationCue {
    /// Profiles store the original English sentence in states_crossed.
    /// Rebuild it from the unchanged sign label, even after speech changes.
    pub fn crossing_history_entry(&self) -> String {
        let Some((_, destination)) = self.text.split_once(" into ") else {
            return self.near_text.clone();
        };
        let Some((into, place)) = destination.split_once(" near ") else {
            return self.near_text.clone();
        };
        let name = with_article(into);
        format!("Crossing into {name} near {place}.")
    }
}

/// A leg can change roads before the boundary. Only the crossing's own
/// label identifies the road there. Match the stored pair even in reverse.
pub(super) fn crossing_call(leg: &Leg, crossing: &StateCrossing, into_state: &str) -> String {
    let name = with_article(into_state);
    let place = crossing.place.trim();
    if place.is_empty() {
        return format!("Crossing into {name}.");
    }
    // Labels may list the states in either order (for example, near Primm).
    let strip_pair = |a: &str, b: &str| {
        place
            .strip_prefix(a)?
            .strip_prefix('-')?
            .strip_prefix(b)?
            .strip_prefix(" line ")
    };
    let detail = strip_pair(&crossing.from_state, &crossing.state)
        .or_else(|| strip_pair(&crossing.state, &crossing.from_state));
    if let Some((relation, value)) = detail.and_then(|s| s.split_once(' ')) {
        let value = value.trim();
        if !value.is_empty() {
            match relation {
                "on" => {
                    let highway = spoken_road(&leg.a, &leg.b, value);
                    return format!("Crossing into {name} on {highway}.");
                }
                "at" => {
                    let place = value;
                    return format!("Crossing into {name} at {place}.");
                }
                "near" => {
                    let place = value;
                    return format!("Crossing into {name} near {place}.");
                }
                _ => {}
            }
        }
    }
    // Some labels name the road first, then locate the boundary relative
    // to a town. Keep that direction and town with the road.
    if let Some((_, location)) = place
        .strip_prefix("the ")
        .and_then(|s| s.split_once(" state line "))
        .filter(|(road, location)| *road == leg.highway && !location.is_empty())
    {
        let highway = format!("{} {location}", leg.spoken_highway());
        return format!("Crossing into {name} on {highway}.");
    }
    if let Some((river, town)) = place
        .split_once(" near ")
        .filter(|(river, town)| river.ends_with(" River") && !town.is_empty())
    {
        let river = river.strip_prefix("the ").unwrap_or(river);
        return format!("Crossing into {name} at the {river} near {town}.");
    }
    // Vancouver, Washington needs its qualifier when entering Oregon.
    let place = match place.rsplit_once(", ") {
        Some((town, state)) if state == into_state && !town.is_empty() => town,
        _ => place,
    };
    format!("Crossing into {name} near {place}.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_matching_boundary_loses_its_repeated_states() {
        let leg = Leg::new("dothan_al_us", "albany_ga_us", 1.0, "GA-62", "flat", vec![]);
        let call = |place: &str, into| {
            crossing_call(
                &leg,
                &StateCrossing {
                    from_state: "Alabama".into(),
                    state: "Georgia".into(),
                    place: place.into(),
                    at_mi: 0.5,
                    source: String::new(),
                },
                into,
            )
        };
        assert_eq!(
            call("Alabama-Georgia line on US-84", "Georgia"),
            "Crossing into Georgia on US-84."
        );
        assert_eq!(
            call("Alabama-Georgia line on US-84", "Alabama"),
            "Crossing into Alabama on US-84."
        );
        assert_eq!(
            call("Georgia-Alabama line near a bridge", "Georgia"),
            "Crossing into Georgia near a bridge."
        );
        assert_eq!(
            call("Alabama-Georgia line at the river", "Georgia"),
            "Crossing into Georgia at the river."
        );
        assert_eq!(
            call("the county line on Main Street", "Georgia"),
            "Crossing into Georgia near the county line on Main Street."
        );
        assert_eq!(call("", "Georgia"), "Crossing into Georgia.");
    }
}
