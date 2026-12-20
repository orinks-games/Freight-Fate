//! Where the radio lands when the tuned station is gone: a station pack
//! that is not installed, a pack removed mid-drive, a lost signal, a stream
//! that will not open (Orinks, 2026-11-30: "With no pack downloaded ...
//! radio with streamer off should default to internet radio, either
//! terrestrial radio nearest station or perhaps The Eagle by default. With
//! streamer mode on, perhaps the synth roadhouse.").
//!
//! 1. Music source Synthesized: the Roadhouse, synthesized.
//! 2. Streamer-safe mode on: the Roadhouse (synthesized when its pack is not
//!    installed; the game decides that through its one predicate).
//! 3. Otherwise the strongest terrestrial station the truck receives
//!    cleanly here, or The Eagle when there is none.
//! 4. A terrestrial landing whose stream will not open goes to The Eagle,
//!    never on down a list: each failed open is seconds of silence. Which
//!    stations are landings is `landing.rs`.
//! 5. An Eagle that will not open goes to the Roadhouse.
//! 6. The silent satellite only when even the Roadhouse is gone.
//!
//! Its own file because `state` is already past the 1000-line limit.

use super::state::TERRESTRIAL_GROUP;
use super::{
    dial_group, estimate_signal, RadioReception, RadioState, RadioStation,
    AUDIBLE_FALLBACK_STATION_ID, SAFE_ROUTE_PLAYLIST, STATIC_SIGNAL_THRESHOLD,
};

impl RadioState {
    /// Tell the dial whether the Roadhouse's pack is installed. Without it
    /// the Roadhouse stays on the dial only with Music source Synthesized or
    /// streamer-safe mode on, where it plays synthesized music.
    pub fn with_roadhouse_absent(mut self, absent: bool) -> Self {
        self.roadhouse_absent = absent;
        self
    }

    /// Whether the Roadhouse belongs on the dial: always with its pack, and
    /// without it only where it plays synthesized music.
    pub fn roadhouse_on_dial(&self, station: &RadioStation) -> bool {
        station.id != SAFE_ROUTE_PLAYLIST
            || !self.roadhouse_absent
            || self.synth_music
            || self.streamer_safe
    }

    /// The Roadhouse's row as a place to land, on the dial or not: off it,
    /// it plays synthesized music.
    fn roadhouse_landing(&self) -> Option<RadioStation> {
        self.catalog
            .iter()
            .find(|s| {
                s.id == SAFE_ROUTE_PLAYLIST && s.supported && !self.unplayable_ids.contains(&s.id)
            })
            .cloned()
    }

    /// The terrestrial station a lost station lands on: the strongest one
    /// with a clean signal here that is allowed and has not refused to play.
    /// Read from the signal alone, never through
    /// [`RadioState::receivable_stations`], which falls back itself.
    pub fn fallback_terrestrial(&self) -> Option<RadioStation> {
        let position = self.position?;
        self.catalog
            .iter()
            .filter(|s| dial_group(s) == TERRESTRIAL_GROUP && self.station_allowed(s))
            .map(|s| {
                (
                    s,
                    estimate_signal(s, Some(position), self.elevation_ft).signal,
                )
            })
            .filter(|(_, signal)| *signal >= STATIC_SIGNAL_THRESHOLD)
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(s, _)| s.clone())
    }

    /// Where the radio lands now: during a landing whose terrestrial
    /// station refused, past terrestrial radio.
    pub fn fallback_station(&self) -> RadioStation {
        self.landing_station(self.landing.past_terrestrial())
    }

    /// Where a new landing starts, wherever an earlier one failed: a new
    /// place tries terrestrial radio again.
    pub fn new_landing_station(&self) -> RadioStation {
        self.landing_station(false)
    }

    fn landing_station(&self, past_terrestrial: bool) -> RadioStation {
        if let Some(station) = self.synth_fallback() {
            return station;
        }
        if self.streamer_safe {
            if let Some(station) = self.roadhouse_landing() {
                return station;
            }
        } else {
            if !past_terrestrial {
                if let Some(station) = self.fallback_terrestrial() {
                    return station;
                }
            }
            if let Some(station) = self
                .catalog
                .iter()
                .find(|s| s.id == AUDIBLE_FALLBACK_STATION_ID && self.station_allowed(s))
            {
                return station.clone();
            }
            if let Some(station) = self.roadhouse_landing() {
                return station;
            }
        }
        // The silent satellite, whose guarantee is that it always "plays".
        if let Some(station) = self
            .catalog
            .iter()
            .find(|s| s.fallback && self.station_allowed(s))
        {
            return station.clone();
        }
        if let Some(station) = self
            .catalog
            .iter()
            .find(|s| !s.real_stream && self.station_allowed(s))
        {
            return station.clone();
        }
        self.catalog[0].clone()
    }

    pub fn fallback_reception(&self) -> RadioReception {
        let station = self.fallback_station();
        if dial_group(&station) == TERRESTRIAL_GROUP {
            // A real transmitter: its own signal, marked as a landing.
            let mut reception = estimate_signal(&station, self.position, self.elevation_ft);
            reception.fallback = true;
            reception.reason = "fallback".to_string();
            return reception;
        }
        RadioReception {
            station,
            distance_miles: None,
            signal: 1.0,
            reason: "fallback".to_string(),
            fallback: true,
            streamed: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;

    const DALLAS: (f64, f64) = (32.7767, -96.7970);
    /// Mid-Pacific: nothing terrestrial in range.
    const OCEAN: (f64, f64) = (30.0, -150.0);

    fn radio(position: (f64, f64)) -> RadioState {
        RadioState::new(default_radio_catalog().to_vec())
            .with_position(Some(position))
            .with_roadhouse_absent(true)
    }

    fn on_dial(radio: &RadioState, id: &str) -> bool {
        radio
            .receivable_stations()
            .iter()
            .any(|r| r.station.id == id && !r.fallback)
    }

    #[test]
    fn without_its_pack_the_roadhouse_leaves_the_dial_unless_it_plays_synthesized() {
        let plain = radio(DALLAS);
        assert!(!on_dial(&plain, SAFE_ROUTE_PLAYLIST));
        assert!(on_dial(
            &plain.clone().with_synth_music(true),
            SAFE_ROUTE_PLAYLIST
        ));
        assert!(on_dial(
            &plain.clone().with_streamer_safe(true),
            SAFE_ROUTE_PLAYLIST
        ));
        assert!(on_dial(
            &plain.with_roadhouse_absent(false),
            SAFE_ROUTE_PLAYLIST
        ));
    }

    #[test]
    fn a_drive_tuned_to_a_missing_roadhouse_starts_on_a_terrestrial_station() {
        let mut radio = radio(DALLAS);
        let station = radio.current_station();
        assert_eq!(dial_group(&station), TERRESTRIAL_GROUP, "{}", station.id);
        assert!(!station.fallback);
    }

    #[test]
    fn with_nothing_terrestrial_in_range_it_is_the_eagle() {
        assert_eq!(
            radio(OCEAN).current_station().id,
            AUDIBLE_FALLBACK_STATION_ID
        );
        let mut nowhere = radio(OCEAN);
        nowhere.update_position(None, None);
        assert_eq!(nowhere.fallback_station().id, AUDIBLE_FALLBACK_STATION_ID);
    }

    #[test]
    fn streamer_safe_or_synthesized_lands_on_the_roadhouse() {
        for (synth, streamer) in [(true, false), (false, true), (true, true)] {
            let mut radio = radio(DALLAS)
                .with_synth_music(synth)
                .with_streamer_safe(streamer);
            assert_eq!(radio.fallback_station().id, SAFE_ROUTE_PLAYLIST);
            assert_eq!(radio.current_station().id, SAFE_ROUTE_PLAYLIST);
        }
    }

    #[test]
    fn the_landing_is_the_strongest_clean_signal() {
        let radio = radio(DALLAS);
        let landing = radio.fallback_terrestrial().expect("Dallas has stations");
        let best = radio
            .catalog
            .iter()
            .filter(|s| dial_group(s) == TERRESTRIAL_GROUP && radio.station_allowed(s))
            .map(|s| estimate_signal(s, Some(DALLAS), None).signal)
            .fold(0.0, f64::max);
        assert_eq!(estimate_signal(&landing, Some(DALLAS), None).signal, best);
        let reception = radio.fallback_reception();
        assert!(reception.fallback);
        assert!(reception.signal >= STATIC_SIGNAL_THRESHOLD);
    }

    #[test]
    fn a_dead_eagle_falls_to_the_roadhouse_and_only_then_to_silence() {
        let mut radio = radio(OCEAN);
        radio.mark_unplayable(AUDIBLE_FALLBACK_STATION_ID);
        assert_eq!(radio.fallback_station().id, SAFE_ROUTE_PLAYLIST);
        radio.mark_unplayable(SAFE_ROUTE_PLAYLIST);
        assert_eq!(radio.fallback_station().id, SAFE_FALLBACK_STATION_ID);
    }
}
