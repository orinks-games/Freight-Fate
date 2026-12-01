//! The radio station packs as the release tooling sees them: their pins,
//! and the check a release build makes that each is published.
//!
//! A station pack is never staged into a build: the game downloads it into
//! the player's data folder. A release build asks for each pack's first
//! byte and fails unless the answer gives the pinned size, so a build never
//! ships pointing at a pack that is not there. (Not a HEAD: here.now leaves
//! the size off a HEAD answer some of the time.) The full digest
//! and contents check is `cargo tools verify-radio-packs`, which the nightly
//! tests run.
//!
//! The pins mirror the game's own (`ff_core::radio_packs::PACKS`), held
//! equal by a test, the way The Sticky's pin is.

use std::path::Path;

use crate::http;
use crate::util::Result;

/// Where every pack is published.
#[cfg_attr(not(any(feature = "world", test)), allow(dead_code))]
pub const HOST: &str = "https://crisp-crystal-9a9y.here.now";

/// One published station pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StationPin {
    pub slug: &'static str,
    /// The file in the player's `packs` folder and in a checkout's `assets`.
    pub file: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub bytes: u64,
}

impl StationPin {
    /// The name the pack is published under.
    pub fn published(&self) -> &'static str {
        self.url.rsplit('/').next().unwrap_or(self.file)
    }
}

/// Every station pack, in the game's table order.
pub const STATION_PACKS: [StationPin; 11] = [
    StationPin {
        slug: "roadhouse",
        file: "radio-roadhouse.pak",
        url: "https://crisp-crystal-9a9y.here.now/radio-roadhouse-50f17ee5.pak",
        sha256: "50f17ee53e414c149440121b69ae9aad17c303b938baefb1b2492cc459b83103",
        bytes: 90_635_613,
    },
    StationPin {
        slug: "country",
        file: "radio-country.pak",
        url: "https://crisp-crystal-9a9y.here.now/radio-country-887e4629.pak",
        sha256: "887e462966e0d5c8f3836f844eab86b26068b6f1c98df7efd995a17fc889dd5c",
        bytes: 73_929_507,
    },
    StationPin {
        slug: "classic-rock",
        file: "radio-classic-rock.pak",
        url: "https://crisp-crystal-9a9y.here.now/radio-classic-rock-65120e9c.pak",
        sha256: "65120e9ca5f5e2ea84afb00e21f90f113a28e429d599a1436e17ce31b618cc3c",
        bytes: 43_107_964,
    },
    StationPin {
        slug: "blues",
        file: "radio-blues.pak",
        url: "https://crisp-crystal-9a9y.here.now/radio-blues-f914d910.pak",
        sha256: "f914d910570c36261de7305427b73a4f60553b5a5da853d365354782de67da14",
        bytes: 35_737_420,
    },
    StationPin {
        slug: "jazz",
        file: "radio-jazz.pak",
        url: "https://crisp-crystal-9a9y.here.now/radio-jazz-da59082d.pak",
        sha256: "da59082d2b24a10753ab4c48eb6cca850645b4d7ee3afd793ef5b3aaf40fb87c",
        bytes: 35_889_230,
    },
    StationPin {
        slug: "oldies",
        file: "radio-oldies.pak",
        url: "https://crisp-crystal-9a9y.here.now/radio-oldies-d0488bcc.pak",
        sha256: "d0488bcc54b3b9630a3b5778a1895192f9eef4eef0614ab9a07aa47519b45e10",
        bytes: 14_034_352,
    },
    StationPin {
        slug: "gospel",
        file: "radio-gospel.pak",
        url: "https://crisp-crystal-9a9y.here.now/radio-gospel-78ca4cc8.pak",
        sha256: "78ca4cc8fb0e5e4efdb1cc9fd7f310b47d6f97714c139074e8c7f89de0bda374",
        bytes: 16_845_512,
    },
    StationPin {
        slug: "tejano",
        file: "radio-tejano.pak",
        url: "https://crisp-crystal-9a9y.here.now/radio-tejano-f69fd06c.pak",
        sha256: "f69fd06ce6686876f89eaaf9d2df2c1d936c55112e5d5b5b8bd6f241874532fa",
        bytes: 15_988_963,
    },
    StationPin {
        slug: "synthwave",
        file: "radio-synthwave.pak",
        url: "https://crisp-crystal-9a9y.here.now/radio-synthwave-e0948eed.pak",
        sha256: "e0948eed47b4219e3682ec06f1057da9cd0a587fc4f6c7d09bf0eb35d8c35058",
        bytes: 18_427_884,
    },
    StationPin {
        slug: "rap",
        file: "radio-rap.pak",
        url: super::packs::DEFAULT_RADIO_RAP_URL,
        sha256: super::packs::DEFAULT_RADIO_RAP_SHA256,
        bytes: 62_431_838,
    },
    StationPin {
        slug: "channel3000",
        file: "channel3000.pak",
        url: "https://crisp-crystal-9a9y.here.now/channel3000-a8343d91.pak",
        sha256: "a8343d916fdd31083a46497dd393865cbc78f4045faa9c6ef42f817f684dd179",
        bytes: 114_351_763,
    },
];

/// Download `pin`'s pack to `path` unless a copy with its digest is there.
#[cfg_attr(not(feature = "world"), allow(dead_code))]
pub fn ensure_station_pack(pin: &StationPin, path: &Path) -> Result<()> {
    super::packs::ensure_pinned_pack(path, pin.url, pin.sha256, pin.file)
}

type Answer = std::result::Result<(u16, Option<u64>), String>;

/// Whether a size answer shows `pin`'s file published whole.
fn check_size(pin: &StationPin, answer: Answer) -> Result<()> {
    match answer {
        Ok((status, _)) if !(200..300).contains(&status) => Err(format!(
            "{} is not published at {} (HTTP {status}); publish it before building",
            pin.file, pin.url
        )),
        Ok((_, Some(bytes))) if bytes == pin.bytes => Ok(()),
        Ok((_, length)) => Err(format!(
            "{} at {} is {} bytes, not the pinned {}; publish the pinned file",
            pin.file,
            pin.url,
            length.map_or("an unknown number of".to_string(), |b| b.to_string()),
            pin.bytes
        )),
        Err(detail) => Err(format!(
            "could not reach {} for {}: {detail}. Check your connection and retry the build.",
            pin.url, pin.file
        )),
    }
}

/// Check `pin` with the answers `ask` gives, asking once more when the
/// first does not pass: a dropped connection or an answer with no size.
fn check_with_retry(pin: &StationPin, mut ask: impl FnMut() -> Answer) -> Result<()> {
    check_size(pin, ask()).or_else(|first| {
        eprintln!("{first} Asking once more.");
        check_size(pin, ask())
    })
}

/// Ask for every pinned station pack's size; fail unless each is published
/// with its pinned size.
pub fn require_published() -> Result<()> {
    let agent = http::agent(Some(std::time::Duration::from_secs(60)));
    for pin in STATION_PACKS {
        check_with_retry(&pin, || {
            http::published_size(
                &agent,
                pin.url,
                &[("User-Agent", "Freight-Fate-release-builder/2.0")],
            )
        })?;
        println!(
            "Station pack published: {} ({} bytes)",
            pin.published(),
            pin.bytes
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_published_pack_must_answer_with_its_pinned_size() {
        let pin = STATION_PACKS[0];
        check_size(&pin, Ok((206, Some(pin.bytes)))).unwrap();
        check_size(&pin, Ok((200, Some(pin.bytes)))).unwrap();
        assert!(check_size(&pin, Ok((404, None)))
            .unwrap_err()
            .contains("not published"));
        assert!(check_size(&pin, Ok((206, Some(pin.bytes + 1))))
            .unwrap_err()
            .contains("not the pinned"));
        assert!(check_size(&pin, Ok((206, None))).is_err());
        assert!(check_size(&pin, Err("host not found".into())).is_err());
    }

    #[test]
    fn the_size_comes_from_the_range_total_or_a_full_answer() {
        use crate::http::total_size;
        assert_eq!(
            total_size(206, Some("bytes 0-0/41168672"), Some("1")),
            Some(41_168_672)
        );
        assert_eq!(total_size(206, Some("bytes 0-0/*"), None), None);
        assert_eq!(total_size(206, None, Some("1")), None);
        assert_eq!(total_size(200, None, Some(" 90635613 ")), Some(90_635_613));
        assert_eq!(total_size(200, None, None), None);
        assert_eq!(total_size(404, Some("bytes */5"), Some("5")), None);
    }

    #[test]
    fn an_answer_with_no_size_is_asked_once_more_and_then_fails() {
        let pin = STATION_PACKS[1];
        let answers = |list: Vec<Answer>| {
            let mut list = list.into_iter();
            let mut asked = 0;
            let result = check_with_retry(&pin, || {
                asked += 1;
                list.next().unwrap()
            });
            (result.is_ok(), asked)
        };
        assert_eq!(answers(vec![Ok((206, Some(pin.bytes)))]), (true, 1));
        assert_eq!(
            answers(vec![Ok((200, None)), Ok((206, Some(pin.bytes)))]),
            (true, 2)
        );
        assert_eq!(
            answers(vec![Err("reset".into()), Ok((206, Some(pin.bytes)))]),
            (true, 2)
        );
        assert_eq!(answers(vec![Ok((200, None)), Ok((200, None))]), (false, 2));
        assert_eq!(
            answers(vec![Ok((206, Some(1))), Ok((206, Some(2)))]),
            (false, 2)
        );
    }

    #[test]
    fn every_pin_is_published_under_its_own_name_with_its_digest() {
        for pin in STATION_PACKS {
            let stem = pin.file.trim_end_matches(".pak");
            assert_eq!(pin.url, format!("{HOST}/{}", pin.published()));
            assert_eq!(
                pin.published(),
                format!("{stem}-{}.pak", &pin.sha256[..8]),
                "{}",
                pin.slug
            );
            assert_eq!(pin.sha256.len(), 64, "{}", pin.slug);
        }
    }

    #[cfg(feature = "world")]
    #[test]
    fn the_pins_are_the_games_own() {
        use ff_core::radio_packs::{RadioPack, Source};
        assert_eq!(STATION_PACKS.len(), RadioPack::ALL.len());
        for (pin, pack) in STATION_PACKS.iter().zip(RadioPack::ALL) {
            assert_eq!(pin.slug, pack.slug());
            assert_eq!(pin.file, pack.file());
            let Source::Download(game) = pack.row().source else {
                panic!("{} is not a download in the game", pin.slug);
            };
            assert_eq!(
                (pin.url, pin.sha256, pin.bytes),
                (game.url, game.sha256, game.bytes)
            );
        }
    }
}
