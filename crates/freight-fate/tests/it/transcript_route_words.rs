//! Route codes are said as words on a drive: a Canadian "Hwy 401" leg and an
//! Oregon "OR-99" leg never put the letter code in a spoken line or a
//! navigation cue (director review of the route-words change, 2026-12-10).

use freight_fate::playtest::harness::{PlaytestHarness, RouteSetup};

fn heard_on(origin: &str, destination: &str) -> (String, Vec<String>) {
    let mut harness = PlaytestHarness::new();
    harness.start_route(origin, destination, RouteSetup::default());
    harness.prepare_for_driving(45.0);
    harness.drive_frames(60 * 60);
    let cues = harness.read_drive(|drive| {
        drive
            .trip
            .navigation_cues
            .iter()
            .flat_map(|cue| [cue.text.clone(), cue.near_text.clone()])
            .collect()
    });
    (harness.transcript_text(), cues)
}

#[test]
fn a_hwy_leg_and_a_state_code_leg_are_spoken_as_words() {
    for (origin, destination, code, words) in [
        ("toronto_on_ca", "oshawa_on_ca", "Hwy ", "Highway 401"),
        ("corvallis_or_us", "eugene_or_us", "OR-99", "Oregon 99"),
    ] {
        let (transcript, cues) = heard_on(origin, destination);
        assert!(
            transcript.contains(words),
            "{origin}: never heard {words:?}:\n{transcript}"
        );
        for code in [code.to_string(), code.replace('-', " ")] {
            assert!(
                !transcript.contains(&code),
                "{origin}: {code:?} was spoken:\n{transcript}"
            );
            for cue in &cues {
                assert!(!cue.contains(&code), "{origin}: cue says {code:?}: {cue}");
            }
        }
    }
}
