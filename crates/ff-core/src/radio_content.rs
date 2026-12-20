//! Per-station radio identity content: IDs, ads, and break planning.
//!
//! Tables are filled by the generation pass (tools/generate_radio.py); until
//! then they are empty and every consumer degrades to plain host breaks. Keys
//! follow the asset contract: host_<station>_NN, id_<station>_NN, ad_<slug>.
//!
//! `STATION_IDS` is keyed by catalog station id (the `id` field in
//! `data/radio_catalog.json`), not by host voice: an ID speaks a call sign,
//! and several stations can share one host.
//!
//! Port of `freight_fate/radio_content.py`. The Python tests swapped the
//! module tables out under `monkeypatch`; here the same planning runs over a
//! [`ContentTables`] value, and the module-level functions consult the
//! shipped [`ContentTables::shipped`] set.

use once_cell::sync::Lazy;

use crate::music::{self, crc32, MusicTrack};

/// `(station id, [(key, title, description, duration_s), ...])`.
type IdRow = (
    &'static str,
    &'static [(&'static str, &'static str, &'static str, f64)],
);

// Keyed by catalog station id (not the host voice key -- an ID speaks a
// call sign, and several stations can share a host). Each station has two
// sung jingles (_01, _02) and a spoken legal ID (_03); the Roadhouse, Desert
// Rock and Neon Drive carry extra sung IDs (_04 and up). _04 to _07 (and
// Desert Rock _04 and _05) were added to the pack on 2026-09-25. Roadhouse
// _08 is the sung Coast to Coast ID, and _09 and _10 are spoken liners in
// the host's voice.
// A row only exists once its clip ships: a key
// with no file behind it would play as dead air.
const STATION_ID_ROWS: &[IdRow] = &[
    (
        "route_playlist",
        &[
            (
                "id_roadhouse_01",
                "Freight Fate Roadhouse jingle 1",
                "Sung station jingle",
                10.0,
            ),
            (
                "id_roadhouse_02",
                "Freight Fate Roadhouse jingle 2",
                "Sung station jingle",
                12.1,
            ),
            (
                "id_roadhouse_03",
                "Freight Fate Roadhouse legal ID",
                "Spoken call-sign ID",
                4.5,
            ),
            (
                "id_roadhouse_04",
                "Freight Fate Roadhouse ID 4",
                "Station ID",
                8.8,
            ),
            (
                "id_roadhouse_05",
                "Freight Fate Roadhouse ID 5",
                "Station ID",
                8.6,
            ),
            (
                "id_roadhouse_06",
                "Freight Fate Roadhouse ID 6",
                "Station ID",
                8.2,
            ),
            (
                "id_roadhouse_07",
                "Freight Fate Roadhouse ID 7",
                "Station ID",
                8.8,
            ),
            (
                "id_roadhouse_08",
                "Freight Fate Roadhouse Coast to Coast ID",
                "Sung station jingle",
                10.6,
            ),
            (
                "id_roadhouse_09",
                "Freight Fate Roadhouse liner 1",
                "Spoken liner",
                4.2,
            ),
            (
                "id_roadhouse_10",
                "Freight Fate Roadhouse liner 2",
                "Spoken liner",
                3.4,
            ),
        ],
    ),
    (
        "ff-night-line",
        &[
            (
                "id_nightline_01",
                "Freight Fate Night Line jingle 1",
                "Sung station jingle",
                10.0,
            ),
            (
                "id_nightline_02",
                "Freight Fate Night Line jingle 2",
                "Sung station jingle",
                12.0,
            ),
            (
                "id_nightline_03",
                "Freight Fate Night Line legal ID",
                "Spoken call-sign ID",
                5.2,
            ),
        ],
    ),
    (
        "krwl-dallas",
        &[
            (
                "id_rawhide_01",
                "The Rawhide 98.1 jingle 1",
                "Sung station jingle",
                10.0,
            ),
            (
                "id_rawhide_02",
                "The Rawhide 98.1 jingle 2",
                "Sung station jingle",
                12.1,
            ),
            (
                "id_rawhide_03",
                "The Rawhide 98.1 legal ID",
                "Spoken call-sign ID",
                4.1,
            ),
        ],
    ),
    (
        "whwy-nashville",
        &[
            (
                "id_bigwheel_01",
                "Big Wheel Country 104.5 jingle 1",
                "Sung station jingle",
                10.0,
            ),
            (
                "id_bigwheel_02",
                "Big Wheel Country 104.5 jingle 2",
                "Sung station jingle",
                12.0,
            ),
            (
                "id_bigwheel_03",
                "Big Wheel Country 104.5 legal ID",
                "Spoken call-sign ID",
                4.2,
            ),
        ],
    ),
    (
        "kpln-kansas-city",
        &[
            (
                "id_prairieline_01",
                "Prairie Line 95.7 jingle 1",
                "Sung station jingle",
                10.0,
            ),
            (
                "id_prairieline_02",
                "Prairie Line 95.7 jingle 2",
                "Sung station jingle",
                12.0,
            ),
            (
                "id_prairieline_03",
                "Prairie Line 95.7 legal ID",
                "Spoken call-sign ID",
                3.6,
            ),
        ],
    ),
    (
        "kbsk-billings",
        &[
            (
                "id_bigsky_01",
                "Big Sky Country 99.3 jingle 1",
                "Sung station jingle",
                10.0,
            ),
            (
                "id_bigsky_02",
                "Big Sky Country 99.3 jingle 2",
                "Sung station jingle",
                12.0,
            ),
            (
                "id_bigsky_03",
                "Big Sky Country 99.3 legal ID",
                "Spoken call-sign ID",
                5.9,
            ),
        ],
    ),
    (
        "wgrx-chicago",
        &[
            (
                "id_grind_01",
                "The Grind 97.9 jingle 1",
                "Sung station jingle",
                10.1,
            ),
            (
                "id_grind_02",
                "The Grind 97.9 jingle 2",
                "Sung station jingle",
                12.0,
            ),
            (
                "id_grind_03",
                "The Grind 97.9 legal ID",
                "Spoken call-sign ID",
                3.4,
            ),
        ],
    ),
    (
        "kdrt-phoenix",
        &[
            (
                "id_desertrock_01",
                "Desert Rock 101.5 jingle 1",
                "Sung station jingle",
                10.0,
            ),
            (
                "id_desertrock_02",
                "Desert Rock 101.5 jingle 2",
                "Sung station jingle",
                12.0,
            ),
            (
                "id_desertrock_03",
                "Desert Rock 101.5 legal ID",
                "Spoken call-sign ID",
                4.2,
            ),
            (
                "id_desertrock_04",
                "Desert Rock 101.5 ID 4",
                "Station ID",
                8.4,
            ),
            (
                "id_desertrock_05",
                "Desert Rock 101.5 ID 5",
                "Station ID",
                8.4,
            ),
        ],
    ),
    (
        "kchm-los-angeles",
        &[
            (
                "id_chrome_01",
                "Chrome 106.3 jingle 1",
                "Sung station jingle",
                10.0,
            ),
            (
                "id_chrome_02",
                "Chrome 106.3 jingle 2",
                "Sung station jingle",
                12.0,
            ),
            (
                "id_chrome_03",
                "Chrome 106.3 legal ID",
                "Spoken call-sign ID",
                4.8,
            ),
        ],
    ),
    (
        "krdg-denver",
        &[
            (
                "id_ridge_01",
                "The Ridge 103.7 jingle 1",
                "Sung station jingle",
                10.0,
            ),
            (
                "id_ridge_02",
                "The Ridge 103.7 jingle 2",
                "Sung station jingle",
                13.0,
            ),
            (
                "id_ridge_03",
                "The Ridge 103.7 legal ID",
                "Spoken call-sign ID",
                3.8,
            ),
        ],
    ),
    (
        "ksnd-seattle",
        &[
            (
                "id_sound_01",
                "The Sound 102.1 jingle 1",
                "Sung station jingle",
                10.0,
            ),
            (
                "id_sound_02",
                "The Sound 102.1 jingle 2",
                "Sung station jingle",
                12.1,
            ),
            (
                "id_sound_03",
                "The Sound 102.1 legal ID",
                "Spoken call-sign ID",
                2.9,
            ),
        ],
    ),
    (
        "wdlt-memphis",
        &[
            (
                "id_delta_01",
                "The Delta 94.3 jingle 1",
                "Sung station jingle",
                10.0,
            ),
            (
                "id_delta_02",
                "The Delta 94.3 jingle 2",
                "Sung station jingle",
                12.0,
            ),
            (
                "id_delta_03",
                "The Delta 94.3 legal ID",
                "Spoken call-sign ID",
                5.7,
            ),
        ],
    ),
    (
        "wbyu-new-orleans",
        &[
            (
                "id_bayou_01",
                "Bayou Soul 100.9 jingle 1",
                "Sung station jingle",
                10.1,
            ),
            (
                "id_bayou_02",
                "Bayou Soul 100.9 jingle 2",
                "Sung station jingle",
                12.0,
            ),
            (
                "id_bayou_03",
                "Bayou Soul 100.9 legal ID",
                "Spoken call-sign ID",
                3.1,
            ),
        ],
    ),
    (
        "wsol-atlanta",
        &[
            (
                "id_southernsoul_01",
                "Southern Soul 96.5 jingle 1",
                "Sung station jingle",
                10.0,
            ),
            (
                "id_southernsoul_02",
                "Southern Soul 96.5 jingle 2",
                "Sung station jingle",
                12.1,
            ),
            (
                "id_southernsoul_03",
                "Southern Soul 96.5 legal ID",
                "Spoken call-sign ID",
                4.8,
            ),
        ],
    ),
    (
        "wnah-nashville",
        &[
            (
                "id_afterhours_01",
                "Nashville After Hours 92.9 jingle 1",
                "Sung station jingle",
                10.0,
            ),
            (
                "id_afterhours_02",
                "Nashville After Hours 92.9 jingle 2",
                "Sung station jingle",
                12.1,
            ),
            (
                "id_afterhours_03",
                "Nashville After Hours 92.9 legal ID",
                "Spoken call-sign ID",
                5.2,
            ),
        ],
    ),
    (
        "kgol-oklahoma-city",
        &[
            (
                "id_cruisingold_01",
                "Cruisin' Gold 105.9 jingle 1",
                "Sung station jingle",
                10.0,
            ),
            (
                "id_cruisingold_02",
                "Cruisin' Gold 105.9 jingle 2",
                "Sung station jingle",
                12.1,
            ),
            (
                "id_cruisingold_03",
                "Cruisin' Gold 105.9 legal ID",
                "Spoken call-sign ID",
                3.9,
            ),
        ],
    ),
    (
        "wglr-birmingham",
        &[
            (
                "id_gloryroad_01",
                "Glory Road 91.5 jingle 1",
                "Sung station jingle",
                10.1,
            ),
            (
                "id_gloryroad_02",
                "Glory Road 91.5 jingle 2",
                "Sung station jingle",
                12.0,
            ),
            (
                "id_gloryroad_03",
                "Glory Road 91.5 legal ID",
                "Spoken call-sign ID",
                5.7,
            ),
        ],
    ),
    (
        "ktjo-san-antonio",
        &[
            (
                "id_purotejano_01",
                "Puro Tejano 107.1 jingle 1",
                "Sung station jingle",
                10.1,
            ),
            (
                "id_purotejano_02",
                "Puro Tejano 107.1 jingle 2",
                "Sung station jingle",
                12.1,
            ),
            (
                "id_purotejano_03",
                "Puro Tejano 107.1 legal ID",
                "Spoken call-sign ID",
                3.8,
            ),
        ],
    ),
    (
        "kndr-las-vegas",
        &[
            (
                "id_neondrive_01",
                "Neon Drive 88.5 jingle 1",
                "Sung station jingle",
                10.0,
            ),
            (
                "id_neondrive_02",
                "Neon Drive 88.5 jingle 2",
                "Sung station jingle",
                12.0,
            ),
            (
                "id_neondrive_03",
                "Neon Drive 88.5 legal ID",
                "Spoken call-sign ID",
                3.4,
            ),
            ("id_neondrive_04", "Neon Drive 88.5 ID 4", "Station ID", 9.2),
            ("id_neondrive_05", "Neon Drive 88.5 ID 5", "Station ID", 8.4),
            ("id_neondrive_06", "Neon Drive 88.5 ID 6", "Station ID", 8.4),
            ("id_neondrive_07", "Neon Drive 88.5 ID 7", "Station ID", 8.8),
        ],
    ),
];

// The shared ad rotation, tools/radio_content_ads.py AD_PLAN. Ad voices are
// disjoint from every station's casting, so a break slot never puts a
// station host behind a commercial.
const AD_ROWS: &[(&str, &str, f64)] = &[
    (
        "ad_red_hawk_travel_centers",
        "Red Hawk Travel Centers",
        25.6,
    ),
    ("ad_dellas_blue_plate", "Della's Blue Plate Diner", 24.2),
    ("ad_ironline_tire", "Ironline Tire and Retread", 23.3),
    ("ad_bearclaw_diesel", "Bearclaw Diesel Treatment", 27.4),
    ("ad_meridian_freight_hiring", "Meridian Freight Lines", 25.3),
    ("ad_wagon_wheel_inn", "Wagon Wheel Motor Inn", 24.0),
    ("ad_loadlasso_app", "LoadLasso", 21.2),
    ("ad_black_kettle_coffee", "Black Kettle Coffee", 18.9),
    (
        "ad_granite_shield_insurance",
        "Granite Shield Insurance",
        22.2,
    ),
    ("ad_silver_spray_wash", "Silver Spray Truck Wash", 22.9),
    (
        "ad_silver_stack_electronics",
        "Silver Stack Chrome and Electronics",
        25.0,
    ),
    ("ad_weighahead_app", "WeighAhead", 24.5),
    ("ad_roadforge_boots", "Roadforge Boots", 23.8),
    ("ad_skyline_relay", "Skyline Relay", 23.4),
    ("ad_milepost_ministries", "Milepost Ministries", 26.1),
    ("ad_quietcab_headsets", "QuietCab Headsets", 20.4),
    ("ad_truelane_navigation", "TrueLane Navigation", 21.5),
    ("ad_smokestack_jerky", "Smokestack Jerky Company", 24.4),
];

/// The 2.0 carrier hiring spots, `(key, carrier name, duration_s)`. This is
/// the one list of them: they join the shared rotation in [`ContentTables`],
/// air on every [`HIRING_AD_FORMATS`] pool, and are the whole of the
/// Roadhouse's ad pool (see [`ContentTables::station_ads`]). The title is the
/// carrier's name; nothing reads it aloud yet, since built-in stations send
/// no song information.
const CARRIER_HIRING_ADS: &[(&str, &str, f64)] = &[
    (
        "ad_northstar_freight_hiring",
        "Northstar Freight Lines",
        24.6,
    ),
    ("ad_prairie_link_hiring", "Prairie Link Regional", 21.7),
    ("ad_summit_value_hiring", "Summit Value Logistics", 20.2),
    (
        "ad_great_lakes_training_hiring",
        "Great Lakes Training Transport",
        20.0,
    ),
    (
        "ad_winterset_refrigerated_hiring",
        "Winterset Refrigerated Lines",
        23.0,
    ),
    ("ad_double_springs_hiring", "Double Springs Linehaul", 19.9),
    ("ad_open_hearth_hiring", "Open Hearth Flatbed Lines", 23.6),
    ("ad_longspur_hiring", "Longspur Transport", 20.5),
    ("ad_great_shield_hiring", "Great Shield Transport", 21.6),
    ("ad_chehalis_freight_hiring", "Chehalis Freight Lines", 19.3),
    ("ad_tehachapi_hiring", "Tehachapi Motor Lines", 21.2),
    ("ad_lone_mesa_hiring", "Lone Mesa Freight", 18.4),
    ("ad_androscoggin_hiring", "Androscoggin Freight", 20.0),
    (
        "ad_chatanika_freight_hiring",
        "Chatanika Freight Lines",
        19.2,
    ),
    (
        "ad_olentangy_valley_hiring",
        "Olentangy Valley Freight",
        22.2,
    ),
];

// Which STATION_PLAYLISTS pools each spot may air on, from
// tools/radio_content_ads.py AD_PLAN.formats. The Roadhouse playlist
// "route" is not a format pool, so the Roadhouse's carrier hiring spots
// are selected for it in station_ads rather than tagged "route". The
// CARRIER_HIRING_ADS rows are tagged with HIRING_AD_FORMATS when the tables
// are built, so other format stations keep their existing rotation and
// also carry the hiring spots.
const AD_FORMAT_ROWS: &[(&str, &[&str])] = &[
    (
        "ad_red_hawk_travel_centers",
        &[
            "country",
            "classic_rock",
            "blues",
            "oldies",
            "tejano",
            "jazz",
        ],
    ),
    (
        "ad_dellas_blue_plate",
        &["country", "oldies", "gospel", "blues"],
    ),
    (
        "ad_ironline_tire",
        &["country", "classic_rock", "blues", "tejano", "jazz"],
    ),
    ("ad_bearclaw_diesel", &["country", "classic_rock", "blues"]),
    (
        "ad_meridian_freight_hiring",
        &[
            "country",
            "classic_rock",
            "gospel",
            "tejano",
            "blues",
            "jazz",
        ],
    ),
    (
        "ad_wagon_wheel_inn",
        &["country", "blues", "oldies", "night"],
    ),
    (
        "ad_loadlasso_app",
        &["country", "classic_rock", "tejano", "synthwave"],
    ),
    (
        "ad_black_kettle_coffee",
        &["night", "jazz", "blues", "oldies", "country"],
    ),
    (
        "ad_granite_shield_insurance",
        &["country", "classic_rock", "blues", "gospel", "jazz"],
    ),
    (
        "ad_silver_spray_wash",
        &["country", "classic_rock", "tejano", "oldies"],
    ),
    (
        "ad_silver_stack_electronics",
        &["country", "classic_rock", "blues", "oldies", "synthwave"],
    ),
    (
        "ad_weighahead_app",
        &["classic_rock", "country", "synthwave"],
    ),
    (
        "ad_roadforge_boots",
        &["country", "classic_rock", "blues", "gospel", "tejano"],
    ),
    (
        "ad_skyline_relay",
        &["classic_rock", "synthwave", "night", "country", "jazz"],
    ),
    (
        "ad_milepost_ministries",
        &["gospel", "country", "blues", "night"],
    ),
    (
        "ad_quietcab_headsets",
        &["classic_rock", "synthwave", "country", "jazz", "night"],
    ),
    (
        "ad_truelane_navigation",
        &[
            "country",
            "classic_rock",
            "tejano",
            "oldies",
            "synthwave",
            "jazz",
        ],
    ),
    (
        "ad_smokestack_jerky",
        &[
            "country",
            "classic_rock",
            "blues",
            "oldies",
            "tejano",
            "jazz",
            "night",
        ],
    ),
];

/// Formats the 2.0 carrier hiring spots may air on: the same pools as the
/// earlier Meridian / starting-carrier hiring ads. The Roadhouse is not
/// listed here; its playlist key "route" is not a STATION_PLAYLISTS pool.
const HIRING_AD_FORMATS: &[&str] = &[
    "country",
    "classic_rock",
    "gospel",
    "tejano",
    "blues",
    "jazz",
];

/// One break after every 2 songs; break content cycles this pattern. A
/// slot kind is the pool names it draws, joined by underscores: a host
/// break, a station ID on its own, and two stopsets (two spots then an
/// ID, one spot then an ID). An ad break always ends with the station
/// chasing itself back into music, and a six-break cycle (twelve songs)
/// carries three spots, four IDs and two host breaks -- a light commercial
/// load by broadcast standards, and about double what the first batch ran.
pub const BREAK_PATTERN: &[&str] = &["host", "id", "ad_ad_id", "host", "id", "ad_id"];

/// How many times `token` appears in the pattern kinds before `upto`.
fn pool_uses(kinds: &[&str], token: &str) -> usize {
    kinds
        .iter()
        .flat_map(|kind| kind.split('_'))
        .filter(|t| *t == token)
        .count()
}

/// The identity-content tables the break planner reads. The shipped set is
/// [`ContentTables::shipped`]; tests build small ones.
#[derive(Debug, Clone, Default)]
pub struct ContentTables {
    /// Station IDs by catalog station id.
    pub station_ids: Vec<(String, Vec<MusicTrack>)>,
    /// The shared ad rotation.
    pub ad_spots: Vec<MusicTrack>,
    /// Which playlist pools each ad key may air on.
    pub ad_format_tags: Vec<(String, Vec<String>)>,
    /// Host pools by host voice key (`music.STATION_HOST_SEGMENTS`).
    pub host_segments: Vec<(String, Vec<MusicTrack>)>,
}

static SHIPPED: Lazy<ContentTables> = Lazy::new(|| ContentTables {
    station_ids: STATION_ID_ROWS
        .iter()
        .map(|(station, rows)| {
            let pool = rows
                .iter()
                .map(|(key, title, description, duration)| MusicTrack {
                    key: key.to_string(),
                    title: title.to_string(),
                    description: description.to_string(),
                    duration_s: *duration,
                })
                .collect();
            (station.to_string(), pool)
        })
        // The Sticky's IDs are the `id` clips of its pack's manifest, so a
        // row exists exactly when its clip ships.
        .chain(std::iter::once((
            crate::radio_rap::RAP_STATION_ID.to_string(),
            crate::radio_rap::RAP_STATION_IDS.clone(),
        )))
        .collect(),
    ad_spots: AD_ROWS
        .iter()
        .chain(CARRIER_HIRING_ADS)
        .map(|(key, title, duration)| MusicTrack {
            key: key.to_string(),
            title: title.to_string(),
            description: "Radio ad spot".to_string(),
            duration_s: *duration,
        })
        .collect(),
    ad_format_tags: AD_FORMAT_ROWS
        .iter()
        .copied()
        .chain(
            CARRIER_HIRING_ADS
                .iter()
                .map(|(key, _, _)| (*key, HIRING_AD_FORMATS)),
        )
        .map(|(key, tags)| {
            (
                key.to_string(),
                tags.iter().map(|t| t.to_string()).collect(),
            )
        })
        .collect(),
    host_segments: music::STATION_HOST_SEGMENTS.clone(),
});

impl ContentTables {
    /// The tables the game ships with.
    pub fn shipped() -> &'static ContentTables {
        &SHIPPED
    }

    fn lookup<'a>(table: &'a [(String, Vec<MusicTrack>)], key: &str) -> &'a [MusicTrack] {
        table
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, pool)| pool.as_slice())
            .unwrap_or(&[])
    }

    /// Duration of an ID/ad key, falling back to the music catalog.
    ///
    /// The pools are small (under a hundred entries all told) and can be
    /// populated after import, so this scans them live rather than caching an
    /// index that would go stale and hand back the unknown-key fallback --
    /// which the playback loop would hear as real dead air.
    pub fn content_duration_s(&self, key: &str) -> f64 {
        for (_, pool) in &self.station_ids {
            for track in pool {
                if track.key == key {
                    return track.duration_s;
                }
            }
        }
        for track in &self.ad_spots {
            if track.key == key {
                return track.duration_s;
            }
        }
        music::music_track_duration_s(key)
    }

    pub fn station_ads(&self, playlist: &str) -> Vec<MusicTrack> {
        if playlist == "route" {
            return CARRIER_HIRING_ADS
                .iter()
                .filter_map(|(key, _, _)| {
                    self.ad_spots.iter().find(|spot| spot.key == *key).cloned()
                })
                .collect();
        }
        self.ad_spots
            .iter()
            .filter(|spot| {
                self.ad_format_tags
                    .iter()
                    .find(|(key, _)| *key == spot.key)
                    .map(|(_, tags)| tags.iter().any(|t| t == playlist))
                    .unwrap_or(false)
            })
            .cloned()
            .collect()
    }

    /// Asset keys for one break slot. Empty when the station has no voice.
    ///
    /// Slot kinds cycle BREAK_PATTERN; a kind any of whose pools is empty
    /// falls back to a host break so the cadence the player learned never
    /// stutters.
    ///
    /// Each pool advances on its OWN count, not on the global break index:
    /// a pool's position is how many times the pattern has drawn from it
    /// so far (full cycles, plus the draws earlier in this cycle and earlier
    /// in this slot). Indexing every pool by the global break number would
    /// sample them at the pattern's stride and leave most of a pool
    /// permanently unreachable.
    pub fn plan_break(
        &self,
        station_id: &str,
        host: &str,
        playlist: &str,
        seed_key: &str,
        break_index: usize,
    ) -> Vec<String> {
        let hosts = Self::lookup(&self.host_segments, host);
        if hosts.is_empty() {
            return Vec::new();
        }
        let ids = Self::lookup(&self.station_ids, station_id);
        let ads = self.station_ads(playlist);
        let pool_of = |token: &str| -> &[MusicTrack] {
            match token {
                "host" => hosts,
                "id" => ids,
                _ => ads.as_slice(),
            }
        };
        // The pattern as this station plays it: a kind with an empty pool is
        // a host break. Positions count over this, so a fallback host break
        // is a host draw like any other and the next one moves on to another
        // read instead of repeating it.
        let pattern: Vec<&str> = BREAK_PATTERN
            .iter()
            .map(|kind| {
                if kind.split('_').any(|token| pool_of(token).is_empty()) {
                    "host"
                } else {
                    *kind
                }
            })
            .collect();
        let cycle = break_index / pattern.len();
        let pattern_pos = break_index % pattern.len();
        let slots: Vec<&str> = pattern[pattern_pos].split('_').collect();
        let position = |token: &str, within: usize| {
            cycle * pool_uses(&pattern, token) + pool_uses(&pattern[..pattern_pos], token) + within
        };
        if slots.iter().any(|token| pool_of(token).is_empty()) {
            return vec![pick(
                hosts,
                &format!("{seed_key}|host"),
                position("host", 0),
            )];
        }
        let mut planned: Vec<String> = Vec::with_capacity(slots.len());
        for (i, token) in slots.iter().enumerate() {
            let within = slots[..i].iter().filter(|t| *t == token).count();
            let key = pick(
                pool_of(token),
                &format!("{seed_key}|{token}"),
                position(token, within),
            );
            // A pool too small for a two-spot stopset airs the one spot once,
            // never the same read twice in a row.
            if !planned.contains(&key) {
                planned.push(key);
            }
        }
        planned
    }
}

fn pick(pool: &[MusicTrack], seed_key: &str, index: usize) -> String {
    let mut ordered: Vec<&MusicTrack> = pool.iter().collect();
    ordered.sort_by_key(|t| crc32(format!("{seed_key}|{}", t.key).as_bytes()));
    ordered[index % ordered.len()].key.clone()
}

/// The shipped `STATION_IDS` pool for a catalog station id.
pub fn station_ids(station_id: &str) -> &'static [MusicTrack] {
    ContentTables::lookup(&SHIPPED.station_ids, station_id)
}

/// The shipped `AD_SPOTS`.
pub fn ad_spots() -> &'static [MusicTrack] {
    &SHIPPED.ad_spots
}

/// The shipped `AD_FORMAT_TAGS` for an ad key.
pub fn ad_format_tags(ad_key: &str) -> &'static [String] {
    SHIPPED
        .ad_format_tags
        .iter()
        .find(|(key, _)| key == ad_key)
        .map(|(_, tags)| tags.as_slice())
        .unwrap_or(&[])
}

/// Duration of an ID/ad key, falling back to the music catalog (shipped tables).
pub fn content_duration_s(key: &str) -> f64 {
    SHIPPED.content_duration_s(key)
}

/// The shipped ads that may air on `playlist`.
pub fn station_ads(playlist: &str) -> Vec<MusicTrack> {
    SHIPPED.station_ads(playlist)
}

/// [`ContentTables::plan_break`] over the shipped tables.
pub fn plan_break(
    station_id: &str,
    host: &str,
    playlist: &str,
    seed_key: &str,
    break_index: usize,
) -> Vec<String> {
    SHIPPED.plan_break(station_id, host, playlist, seed_key, break_index)
}

#[cfg(test)]
mod tests {
    //! The pure half of `tests/test_radio_breaks.py`; the driving-state break
    //! queue tests (`break_driving`) belong to the game crate.
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn test_content_duration_falls_back_to_music_catalog() {
        // host_roadhouse_01 lives in music's host tables today
        assert!(content_duration_s("host_roadhouse_01") > 0.0);
        assert_eq!(content_duration_s("no_such_key"), 60.0);
    }

    fn track(key: &str, title: &str, duration: f64) -> MusicTrack {
        MusicTrack {
            key: key.into(),
            title: title.into(),
            description: "test".into(),
            duration_s: duration,
        }
    }

    #[test]
    fn test_station_ads_filters_by_format_tag() {
        let tables = ContentTables {
            ad_spots: vec![
                track("ad_test_tires", "Tire ad", 22.0),
                track("ad_test_diner", "Diner ad", 25.0),
            ],
            ad_format_tags: vec![
                ("ad_test_tires".into(), vec!["country".into()]),
                (
                    "ad_test_diner".into(),
                    vec!["country".into(), "blues".into()],
                ),
            ],
            ..Default::default()
        };
        let blues: Vec<String> = tables
            .station_ads("blues")
            .into_iter()
            .map(|t| t.key)
            .collect();
        assert_eq!(blues, vec!["ad_test_diner"]);
        assert_eq!(tables.station_ads("country").len(), 2);
        assert!(tables.station_ads("jazz").is_empty());
    }

    const STATION: &str = "brk-fixture";
    const HOST_COUNT: usize = 8;
    const ID_COUNT: usize = 3;
    const AD_COUNT: usize = 4;

    fn patched_pools() -> ContentTables {
        let hosts: Vec<MusicTrack> = (1..=HOST_COUNT)
            .map(|i| track(&format!("host_x_{i:02}"), &format!("h{i}"), 5.0))
            .collect();
        let ids: Vec<MusicTrack> = (1..=ID_COUNT)
            .map(|i| track(&format!("id_x_{i:02}"), &format!("i{i}"), 10.0))
            .collect();
        let ads: Vec<MusicTrack> = (1..=AD_COUNT)
            .map(|i| track(&format!("ad_y_{i:02}"), &format!("a{i}"), 25.0))
            .collect();
        ContentTables {
            host_segments: vec![("x".into(), hosts)],
            station_ids: vec![(STATION.into(), ids)],
            ad_format_tags: ads
                .iter()
                .map(|t| (t.key.clone(), vec!["country".to_string()]))
                .collect(),
            ad_spots: ads,
        }
    }

    fn breaks(tables: &ContentTables, count: usize) -> Vec<Vec<String>> {
        (0..count)
            .map(|i| tables.plan_break(STATION, "x", "country", "seed", i))
            .collect()
    }

    #[test]
    fn test_the_sticky_ids_are_its_pack_clips() {
        let shipped = station_ids(crate::radio_rap::RAP_STATION_ID);
        assert_eq!(shipped, crate::radio_rap::RAP_STATION_IDS.as_slice());
        assert_eq!(shipped.len(), 7);
        for id in shipped {
            assert!(id.key.starts_with("rap/id_sticky_"), "{}", id.key);
        }
    }

    /// With no ads in its format, The Sticky's ad slots fall back to a host
    /// break: host, ID, host, host, ID, host, every item from its pack.
    #[test]
    fn test_the_sticky_breaks_are_host_and_id_with_no_ad_slots() {
        use crate::radio_rap::{RAP_HOST, RAP_PLAYLIST, RAP_STATION_ID};
        let tables = ContentTables::shipped();
        assert!(tables.station_ads(RAP_PLAYLIST).is_empty());
        let kinds: Vec<Vec<&str>> = (0..2 * BREAK_PATTERN.len())
            .map(|i| {
                tables
                    .plan_break(RAP_STATION_ID, RAP_HOST, RAP_PLAYLIST, "seed", i)
                    .iter()
                    .map(|key| {
                        if key.starts_with("rap/host_sticky_") {
                            "host"
                        } else if key.starts_with("rap/id_sticky_") {
                            "id"
                        } else {
                            panic!("{key} is not a Sticky clip")
                        }
                    })
                    .collect()
            })
            .collect();
        let cycle = [
            vec!["host"],
            vec!["id"],
            vec!["host"],
            vec!["host"],
            vec!["id"],
            vec!["host"],
        ];
        assert_eq!(kinds[..6], cycle);
        assert_eq!(kinds[6..], cycle);
        // A fallback host break is a host draw: two host breaks in a row
        // never repeat a read, and a cycle's four host breaks are four reads.
        let hosts: Vec<String> = (0..BREAK_PATTERN.len())
            .flat_map(|i| tables.plan_break(RAP_STATION_ID, RAP_HOST, RAP_PLAYLIST, "seed", i))
            .filter(|key| key.starts_with("rap/host_"))
            .collect();
        let mut distinct = hosts.clone();
        distinct.sort();
        distinct.dedup();
        assert_eq!(distinct.len(), hosts.len(), "{hosts:?}");
    }

    /// The Sticky's host breaks and IDs live in an optional pack, so no
    /// other station may ever ask for one.
    #[test]
    fn test_no_other_station_reaches_the_sticky_clips() {
        let tables = ContentTables::shipped();
        for station in crate::radio::default_radio_catalog() {
            if station.id == crate::radio_rap::RAP_STATION_ID {
                continue;
            }
            for i in 0..2 * BREAK_PATTERN.len() {
                for key in tables.plan_break(&station.id, &station.host, &station.playlist, "s", i)
                {
                    assert!(!key.starts_with("rap/"), "{} plans {key}", station.id);
                }
            }
        }
    }

    /// No hosted station repeats a host read within a cycle of breaks,
    /// whichever of its pools are empty.
    #[test]
    fn test_no_hosted_station_repeats_a_host_read_within_a_cycle() {
        let tables = ContentTables::shipped();
        for station in crate::radio::default_radio_catalog() {
            if station.host.is_empty() {
                continue;
            }
            let hosts: Vec<String> = (0..BREAK_PATTERN.len())
                .flat_map(|i| {
                    tables.plan_break(&station.id, &station.host, &station.playlist, "s", i)
                })
                .filter(|key| key.contains("host_"))
                .collect();
            let mut distinct = hosts.clone();
            distinct.sort();
            distinct.dedup();
            assert_eq!(distinct.len(), hosts.len(), "{}: {hosts:?}", station.id);
        }
    }

    #[test]
    fn test_break_pattern_cycles_and_is_deterministic() {
        let tables = patched_pools();
        let kinds = breaks(&tables, 12);
        for (i, planned) in kinds.iter().enumerate() {
            assert_eq!(
                *planned,
                tables.plan_break(STATION, "x", "country", "seed", i)
            );
        }
        // pattern: host, id, ad_ad_id, host, id, ad_id, repeated
        for pos in [0, 3, 6, 9] {
            assert_eq!(kinds[pos].len(), 1, "{pos}");
            assert!(kinds[pos][0].starts_with("host_"), "{pos}");
        }
        for pos in [1, 4, 7, 10] {
            assert_eq!(kinds[pos].len(), 1, "{pos}");
            assert!(kinds[pos][0].starts_with("id_"), "{pos}");
        }
        for pos in [2, 8] {
            assert_eq!(kinds[pos].len(), 3, "{pos}");
            assert!(kinds[pos][0].starts_with("ad_") && kinds[pos][1].starts_with("ad_"));
            assert_ne!(
                kinds[pos][0], kinds[pos][1],
                "two different spots per stopset"
            );
            assert!(kinds[pos][2].starts_with("id_"), "{pos}");
        }
        for pos in [5, 11] {
            assert_eq!(kinds[pos].len(), 2, "{pos}");
            assert!(kinds[pos][0].starts_with("ad_") && kinds[pos][1].starts_with("id_"));
        }
    }

    #[test]
    fn test_a_one_spot_pool_never_airs_the_same_read_twice_in_a_row() {
        let mut tables = patched_pools();
        tables.ad_spots.truncate(1);
        tables.ad_format_tags.truncate(1);
        let stopset = tables.plan_break(STATION, "x", "country", "seed", 2);
        assert_eq!(stopset.len(), 2);
        assert!(stopset[0].starts_with("ad_") && stopset[1].starts_with("id_"));
    }

    #[test]
    fn test_every_pool_entry_is_reachable_across_breaks() {
        // No segment is stranded: each pool advances on its own count.
        //
        // Host slots land twice per six-break cycle, ID slots four times (two
        // of their own plus the tag closing each stopset), ads three times --
        // so four cycles is enough for the 8/3/4 fixture pools to be heard
        // out in full.
        let tables = patched_pools();
        let planned = breaks(&tables, 4 * BREAK_PATTERN.len());
        let keys: Vec<&String> = planned.iter().flatten().collect();
        let count = |prefix: &str| {
            keys.iter()
                .filter(|k| k.starts_with(prefix))
                .collect::<HashSet<_>>()
                .len()
        };
        assert_eq!(count("host_"), HOST_COUNT);
        assert_eq!(count("id_"), ID_COUNT);
        assert_eq!(count("ad_"), AD_COUNT);
    }

    #[test]
    fn test_break_slots_degrade_when_pools_missing() {
        let mut tables = patched_pools();
        tables.station_ids.clear();
        tables.ad_spots.clear();
        // id and ad slots fall back to a host break; still never empty for a
        // station that has a host
        let planned = breaks(&tables, 4 * BREAK_PATTERN.len());
        assert!(planned
            .iter()
            .all(|elems| elems.len() == 1 && elems[0].starts_with("host_")));
        // a degraded station still cycles its whole host pool
        let distinct: HashSet<&String> = planned.iter().map(|e| &e[0]).collect();
        assert_eq!(distinct.len(), HOST_COUNT);
        // and a station with no host at all gets no break
        assert!(tables
            .plan_break(STATION, "", "country", "seed", 0)
            .is_empty());
    }

    #[test]
    fn test_ids_are_keyed_by_station_not_host() {
        // Two stations sharing a host still speak their own call signs.
        let mut tables = patched_pools();
        tables
            .station_ids
            .push(("brk-other".into(), vec![track("id_other_01", "o1", 10.0)]));
        assert_eq!(
            tables.plan_break("brk-other", "x", "country", "seed", 1),
            vec!["id_other_01".to_string()]
        );
        assert!(tables.plan_break("nope", "x", "country", "seed", 1)[0].starts_with("host_"));
    }

    #[test]
    fn test_station_content_tables_resolve() {
        // The on-disk half of the Python test (every clip in the pack) stays
        // with the asset sweep; the table invariants are pinned here.
        let shipped = ContentTables::shipped();
        let mut keys: Vec<&str> = shipped
            .station_ids
            .iter()
            .flat_map(|(_, pool)| pool.iter().map(|t| t.key.as_str()))
            .collect();
        keys.extend(shipped.ad_spots.iter().map(|t| t.key.as_str()));
        let unique: HashSet<&str> = keys.iter().cloned().collect();
        assert_eq!(keys.len(), unique.len());
        assert!(keys.iter().all(|k| content_duration_s(k) > 0.0));
        let spot_keys: HashSet<&str> = shipped.ad_spots.iter().map(|t| t.key.as_str()).collect();
        for (key, tags) in &shipped.ad_format_tags {
            assert!(spot_keys.contains(key.as_str()));
            assert!(
                tags.iter()
                    .all(|tag| !music::station_playlist(tag).is_empty()),
                "{key}"
            );
        }
        // Every registered host segment must resolve to its own duration; a pool
        // listed in STATION_HOST_SEGMENTS but missing from ALL_HOST_SEGMENTS
        // would fall through to the 60-second unknown-key guess, which the
        // playback loop hears as dead air.
        for (_, pool) in music::STATION_HOST_SEGMENTS.iter() {
            for segment in pool {
                assert_eq!(
                    content_duration_s(&segment.key),
                    segment.duration_s,
                    "{}",
                    segment.key
                );
            }
        }
        assert_eq!(station_ids("route_playlist").len(), 10);
        assert_eq!(ad_spots().len(), 33);
        assert!(ad_format_tags("ad_wagon_wheel_inn").contains(&"night".to_string()));
        let roadhouse = station_ads("route");
        assert_eq!(roadhouse.len(), CARRIER_HIRING_ADS.len());
        assert_eq!(CARRIER_HIRING_ADS.len(), 15);
        assert!(
            roadhouse
                .iter()
                .all(|t| t.key.ends_with("_hiring") && t.key != "ad_meridian_freight_hiring"),
            "the Roadhouse airs only the 2.0 carrier hiring spots"
        );
        assert!(station_ads("country")
            .iter()
            .any(|t| t.key == "ad_longspur_hiring"));
        assert!(!station_ads("route")
            .iter()
            .any(|t| t.key == "ad_meridian_freight_hiring" || t.key == "ad_wagon_wheel_inn"));
    }

    #[test]
    fn test_hiring_ad_titles_are_the_carrier_names() {
        let shipped = ContentTables::shipped();
        let catalog = crate::models::carriers::carrier_catalog();
        for (key, _, _) in CARRIER_HIRING_ADS {
            let spot = shipped
                .ad_spots
                .iter()
                .find(|t| t.key == *key)
                .unwrap_or_else(|| panic!("missing hiring ad {key}"));
            assert!(
                catalog.values().any(|c| c.name == spot.title),
                "{key}: {:?} is not a carrier in the catalog",
                spot.title
            );
            let tags = ad_format_tags(key);
            assert!(
                !tags.contains(&"route".to_string()),
                "{key} must not use a route format tag"
            );
            assert!(
                station_ads("route").iter().any(|t| t.key == *key),
                "{key} missing from the Roadhouse pool"
            );
            // The six formats that carried the earlier hiring ads.
            for fmt in ad_format_tags("ad_meridian_freight_hiring") {
                assert!(tags.contains(fmt), "{key} {fmt}");
            }
        }
    }

    #[test]
    fn test_the_roadhouse_break_pattern_airs_carrier_ads() {
        // Slot 2 is ad_ad_id; with a hiring pool on "route" this is a stopset,
        // not the host-only fallback used when the Roadhouse had no ads.
        let planned = plan_break("route_playlist", "roadhouse", "route", "seed", 2);
        assert!(
            planned
                .iter()
                .any(|k| k.starts_with("ad_") && k.ends_with("_hiring")),
            "{planned:?}"
        );
        assert!(
            planned.iter().any(|k| k.starts_with("id_roadhouse_")),
            "{planned:?}"
        );
        let later = plan_break("route_playlist", "roadhouse", "route", "seed", 5);
        assert!(later.iter().any(|k| k.starts_with("ad_")), "{later:?}");
        // The same seed is deterministic, and a two-spot stopset does not
        // repeat the same read.
        assert_eq!(
            plan_break("route_playlist", "roadhouse", "route", "seed", 2),
            planned
        );
        let ads: Vec<_> = planned.iter().filter(|k| k.starts_with("ad_")).collect();
        if ads.len() == 2 {
            assert_ne!(ads[0], ads[1], "{planned:?}");
        }
    }
}
