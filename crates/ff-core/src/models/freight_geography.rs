//! Regional freight geography: outbound/inbound regional balance,
//! seasonal produce/harvest/holiday layers, and seeded regional drift
//! (Option B of `docs/dispatch-realism-design.md`).
//!
//! Provenance split:
//! - Base outbound/inbound regional indices are **assumed**: hand-set to
//!   follow the broad pattern of FHWA's Freight Analysis Framework (FAF5),
//!   with no FAF5 figures computed into them. A derivation from FAF5 truck
//!   tonnage would replace them and change the label to derived.
//! - Seasonal shifts (`produce`, `harvest`, `holiday_retail`), day windows,
//!   lane rate bounds, destination draw bounds, and daily drift bounds are
//!   **assumed** gameplay parameters documented in `data/freight_geography.json`.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use chrono::Datelike;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::data::data_resources::read_data_text;
use crate::data::world_models::DataError;
use crate::sim::season::{calendar_date, CAREER_START_DAY_OF_YEAR};

/// Minimum lane rate multiplier applied to a backhaul lane into a stronger hub.
// ASSUMED: Option B bounds in `docs/dispatch-realism-design.md` (~0.85 to 1.20).
pub const LANE_RATE_MIN: f64 = 0.85;
/// Maximum lane rate multiplier applied to a headhaul lane into a thin reload market.
// ASSUMED: Option B bounds in `docs/dispatch-realism-design.md` (~0.85 to 1.20).
pub const LANE_RATE_MAX: f64 = 1.20;

/// Minimum destination selection weight for thin backhaul regions.
// ASSUMED: keeps every reachable region eligible while favoring strong reload markets.
pub const DEST_WEIGHT_MIN: f64 = 0.65;
/// Maximum destination selection weight for strong headhaul hubs.
// ASSUMED: caps regional draw skew so distance and carrier preferences stay meaningful.
pub const DEST_WEIGHT_MAX: f64 = 1.35;

/// Maximum magnitude of daily deterministic seeded drift on outbound and inbound balance.
// ASSUMED: bounded +/-0.08 wobble so daily market shifts are felt without inverting regional roles.
pub const REGIONAL_DRIFT_MAX: f64 = 0.08;

const DRIFT_EPOCH_DAYS: i64 = 5;
const STRONG_OUTBOUND_THRESHOLD: f64 = 1.10;
const STRONG_NET_THRESHOLD: f64 = 0.08;
const THIN_OUTBOUND_THRESHOLD: f64 = 0.88;
const THIN_NET_THRESHOLD: f64 = -0.15;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Axis {
    Outbound,
    Inbound,
}

impl Axis {
    const fn tag(self) -> &'static [u8] {
        match self {
            Self::Outbound => b"outbound",
            Self::Inbound => b"inbound",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SeasonLayer {
    Produce,
    Harvest,
    HolidayRetail,
}

impl SeasonLayer {
    const fn canonical_name(self) -> &'static str {
        match self {
            Self::Produce => "produce",
            Self::Harvest => "harvest",
            Self::HolidayRetail => "holiday_retail",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        if key == "produce" {
            Some(Self::Produce)
        } else if key == "harvest" {
            Some(Self::Harvest)
        } else if key == "holiday_retail" {
            Some(Self::HolidayRetail)
        } else {
            None
        }
    }
}

/// Regional freight snapshot for one region on a given day of year and market state.
#[derive(Debug, Clone, PartialEq)]
pub struct RegionalBalance {
    pub region: String,
    pub display_name: String,
    pub outbound: f64,
    pub inbound: f64,
    pub net_balance: f64,
    pub active_season: Option<&'static str>,
}

#[derive(Debug, Clone, Deserialize)]
struct BaseProvenance {
    kind: String,
}

#[derive(Debug, Clone, Deserialize)]
struct SeasonalLayerMeta {
    kind: String,
    start_day: u32,
    end_day: u32,
}

#[derive(Debug, Clone, Deserialize)]
struct SeasonalProvenance {
    kind: String,
    layers: BTreeMap<String, SeasonalLayerMeta>,
}

#[derive(Debug, Clone, Deserialize)]
struct RegionConfig {
    display_name: String,
    base_outbound: f64,
    base_inbound: f64,
    provenance_kind: String,
}

#[derive(Debug, Clone, Deserialize)]
struct SeasonalLayerDeltas {
    #[serde(default)]
    outbound: BTreeMap<String, f64>,
    #[serde(default)]
    inbound: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawFreightGeography {
    base_provenance: BaseProvenance,
    seasonal_provenance: SeasonalProvenance,
    regions: BTreeMap<String, RegionConfig>,
    seasonal_layers: BTreeMap<String, SeasonalLayerDeltas>,
}

#[derive(Debug, Clone)]
struct SeasonWindow {
    layer: SeasonLayer,
    start_day: u32,
    end_day: u32,
    outbound: BTreeMap<String, f64>,
    inbound: BTreeMap<String, f64>,
}

/// Parsed and validated regional freight geography dataset.
#[derive(Debug, Clone)]
pub struct FreightGeographyCatalog {
    regions: BTreeMap<String, RegionConfig>,
    seasons: Vec<SeasonWindow>,
}

impl FreightGeographyCatalog {
    /// All configured canonical region keys, sorted lexicographically.
    pub fn region_keys(&self) -> Vec<&str> {
        self.regions.keys().map(String::as_str).collect()
    }
}

/// Parse and validate `freight_geography.json` without panicking.
pub fn parse_freight_geography(text: &str) -> Result<FreightGeographyCatalog, DataError> {
    let raw: RawFreightGeography = serde_json::from_str(text)
        .map_err(|e| DataError::io(format!("freight_geography.json: {e}")))?;

    if raw.base_provenance.kind != "assumed" {
        return Err(DataError::value(format!(
            "freight_geography.json: base_provenance.kind must be 'assumed', got {:?}",
            raw.base_provenance.kind
        )));
    }
    if raw.seasonal_provenance.kind != "assumed" {
        return Err(DataError::value(format!(
            "freight_geography.json: seasonal_provenance.kind must be 'assumed', got {:?}",
            raw.seasonal_provenance.kind
        )));
    }
    if raw.regions.is_empty() {
        return Err(DataError::value(
            "freight_geography.json: regions table must not be empty",
        ));
    }

    for (key, region) in &raw.regions {
        if region.display_name.trim().is_empty() {
            return Err(DataError::value(format!(
                "freight_geography.json: region {key:?} needs a display_name"
            )));
        }
        if region.provenance_kind != "assumed" {
            return Err(DataError::value(format!(
                "freight_geography.json: region {key:?} provenance_kind must be 'assumed', got {:?}",
                region.provenance_kind
            )));
        }
        if !region.base_outbound.is_finite() || region.base_outbound <= 0.0 {
            return Err(DataError::value(format!(
                "freight_geography.json: region {key:?} base_outbound must be finite and > 0"
            )));
        }
        if !region.base_inbound.is_finite() || region.base_inbound <= 0.0 {
            return Err(DataError::value(format!(
                "freight_geography.json: region {key:?} base_inbound must be finite and > 0"
            )));
        }
    }

    let expected_layers = [
        SeasonLayer::Produce,
        SeasonLayer::Harvest,
        SeasonLayer::HolidayRetail,
    ];
    let mut seasons = Vec::with_capacity(expected_layers.len());
    for layer in expected_layers {
        let name = layer.canonical_name();
        let meta = raw.seasonal_provenance.layers.get(name).ok_or_else(|| {
            DataError::value(format!(
                "freight_geography.json: seasonal_provenance.layers missing {name:?}"
            ))
        })?;
        if meta.kind != "assumed" {
            return Err(DataError::value(format!(
                "freight_geography.json: seasonal layer {name:?} kind must be 'assumed', got {:?}",
                meta.kind
            )));
        }
        if !(1..=365).contains(&meta.start_day) || !(1..=365).contains(&meta.end_day) {
            return Err(DataError::value(format!(
                "freight_geography.json: seasonal layer {name:?} day bounds must sit in 1..=365"
            )));
        }
        let deltas = raw.seasonal_layers.get(name).ok_or_else(|| {
            DataError::value(format!(
                "freight_geography.json: seasonal_layers missing {name:?}"
            ))
        })?;
        for (region_key, delta) in deltas.outbound.iter().chain(deltas.inbound.iter()) {
            if !raw.regions.contains_key(region_key) {
                return Err(DataError::value(format!(
                    "freight_geography.json: seasonal layer {name:?} names unknown region {region_key:?}"
                )));
            }
            if !delta.is_finite() {
                return Err(DataError::value(format!(
                    "freight_geography.json: seasonal layer {name:?} delta for {region_key:?} must be finite"
                )));
            }
        }
        seasons.push(SeasonWindow {
            layer,
            start_day: meta.start_day,
            end_day: meta.end_day,
            outbound: deltas.outbound.clone(),
            inbound: deltas.inbound.clone(),
        });
    }

    for key in raw.seasonal_layers.keys() {
        if SeasonLayer::from_key(key).is_none() {
            return Err(DataError::value(format!(
                "freight_geography.json: unknown seasonal layer {key:?}"
            )));
        }
    }

    Ok(FreightGeographyCatalog {
        regions: raw.regions,
        seasons,
    })
}

static CATALOG: OnceLock<Option<FreightGeographyCatalog>> = OnceLock::new();

fn catalog() -> Option<&'static FreightGeographyCatalog> {
    CATALOG
        .get_or_init(|| {
            let Some(text) = read_data_text("freight_geography.json") else {
                log::warn!("freight_geography.json is missing; regional balance disabled");
                return None;
            };
            match parse_freight_geography(&text) {
                Ok(parsed) => Some(parsed),
                Err(err) => {
                    log::error!("Failed to parse freight_geography.json: {err}");
                    None
                }
            }
        })
        .as_ref()
}

/// Convert `calendar_hours` (matching `ff_core::sim::season::calendar_date`) to
/// a 1-based ordinal day of year in `1..=365`.
pub fn day_of_year_from_calendar_hours(calendar_hours: f64) -> u32 {
    if !calendar_hours.is_finite() {
        return CAREER_START_DAY_OF_YEAR as u32;
    }
    calendar_date(calendar_hours).ordinal()
}

fn normalize_day_of_year(day_of_year: u32) -> u32 {
    if day_of_year == 0 {
        365
    } else {
        ((day_of_year - 1) % 365) + 1
    }
}

fn in_day_window(doy: u32, start_day: u32, end_day: u32) -> bool {
    if start_day <= end_day {
        (start_day..=end_day).contains(&doy)
    } else {
        doy >= start_day || doy <= end_day
    }
}

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

fn deterministic_unit_signed(seed: u64, region_key: &str, axis: Axis, epoch: i64) -> f64 {
    let mut hasher = Sha256::new();
    hasher.update(b"ff-freight-geography-drift-v1:");
    hasher.update(seed.to_le_bytes());
    hasher.update(b":");
    hasher.update(region_key.as_bytes());
    hasher.update(b":");
    hasher.update(axis.tag());
    hasher.update(b":");
    hasher.update(epoch.to_le_bytes());
    let digest = hasher.finalize();
    let raw = u64::from_le_bytes(digest[..8].try_into().unwrap_or([0; 8]));
    let unit = (raw as f64) / (u64::MAX as f64);
    unit * 2.0 - 1.0
}

fn seeded_drift(market_seed: u64, region_key: &str, axis: Axis, market_day: i64) -> f64 {
    let epoch = market_day.div_euclid(DRIFT_EPOCH_DAYS);
    let step = (market_day.rem_euclid(DRIFT_EPOCH_DAYS) as f64) / (DRIFT_EPOCH_DAYS as f64);
    let blend = step * step * (3.0 - 2.0 * step);
    let a = deterministic_unit_signed(market_seed, region_key, axis, epoch);
    let b = deterministic_unit_signed(market_seed, region_key, axis, epoch + 1);
    let interpolated = a + (b - a) * blend;
    round3(interpolated * REGIONAL_DRIFT_MAX).clamp(-REGIONAL_DRIFT_MAX, REGIONAL_DRIFT_MAX)
}

struct ComputedBalance {
    balance: RegionalBalance,
    seasonal_outbound_boost: f64,
    seasonal_inbound_boost: f64,
}

fn compute_regional_balance(
    region_key: &str,
    day_of_year: u32,
    market_seed: u64,
    market_day: i64,
) -> Option<ComputedBalance> {
    let cat = catalog()?;
    let cfg = cat.regions.get(region_key)?;
    let doy = normalize_day_of_year(day_of_year);

    let mut seasonal_outbound_boost = 0.0;
    let mut seasonal_inbound_boost = 0.0;
    let mut active_season: Option<&'static str> = None;

    for window in &cat.seasons {
        if !in_day_window(doy, window.start_day, window.end_day) {
            continue;
        }
        let ob = window.outbound.get(region_key).copied().unwrap_or(0.0);
        let ib = window.inbound.get(region_key).copied().unwrap_or(0.0);
        if ob != 0.0 || ib != 0.0 {
            seasonal_outbound_boost += ob;
            seasonal_inbound_boost += ib;
            if active_season.is_none() {
                active_season = Some(window.layer.canonical_name());
            }
        }
    }

    let drift_out = seeded_drift(market_seed, region_key, Axis::Outbound, market_day);
    let drift_in = seeded_drift(market_seed, region_key, Axis::Inbound, market_day);

    let outbound = round3((cfg.base_outbound + seasonal_outbound_boost + drift_out).max(0.10));
    let inbound = round3((cfg.base_inbound + seasonal_inbound_boost + drift_in).max(0.10));
    let net_balance = round3(outbound - inbound);

    Some(ComputedBalance {
        balance: RegionalBalance {
            region: region_key.to_string(),
            display_name: cfg.display_name.clone(),
            outbound,
            inbound,
            net_balance,
            active_season,
        },
        seasonal_outbound_boost,
        seasonal_inbound_boost,
    })
}

/// Compute a region's outbound/inbound balance for the given day of year and market state.
pub fn regional_balance(
    region_key: &str,
    day_of_year: u32,
    market_seed: u64,
    market_day: i64,
) -> Option<RegionalBalance> {
    compute_regional_balance(region_key, day_of_year, market_seed, market_day).map(|c| c.balance)
}

/// Directional lane pay multiplier in `[LANE_RATE_MIN, LANE_RATE_MAX]` (`0.85..=1.20`).
///
/// Shipping from a strong origin into a thin reload market pays higher toward `1.20`;
/// shipping out of a thin backhaul market into a strong headhaul hub pays lower toward `0.85`.
pub fn lane_rate_multiplier(
    origin_region: &str,
    dest_region: &str,
    day_of_year: u32,
    market_seed: u64,
    market_day: i64,
) -> f64 {
    let Some(origin) = regional_balance(origin_region, day_of_year, market_seed, market_day) else {
        return 1.0;
    };
    let Some(dest) = regional_balance(dest_region, day_of_year, market_seed, market_day) else {
        return 1.0;
    };
    // ASSUMED: directional net-balance pricing calibrated inside [0.85, 1.20].
    let raw = 1.0 + 0.22 * origin.net_balance - 0.20 * dest.net_balance;
    round3(raw).clamp(LANE_RATE_MIN, LANE_RATE_MAX)
}

/// Destination selection weight in `[0.65, 1.35]` based on what that destination has going out.
pub fn destination_draw_weight(
    dest_region: &str,
    day_of_year: u32,
    market_seed: u64,
    market_day: i64,
) -> f64 {
    let Some(dest) = regional_balance(dest_region, day_of_year, market_seed, market_day) else {
        return 1.0;
    };
    round3(dest.outbound).clamp(DEST_WEIGHT_MIN, DEST_WEIGHT_MAX)
}

/// Scale a city's dispatch offer count with its region's outbound balance, keeping a
/// playable floor of at least 2 offers whenever `base_count >= 2`.
pub fn scale_board_offer_count(
    base_count: usize,
    origin_region: &str,
    day_of_year: u32,
    market_seed: u64,
    market_day: i64,
) -> usize {
    if base_count < 2 {
        return base_count;
    }
    let Some(origin) = regional_balance(origin_region, day_of_year, market_seed, market_day) else {
        return base_count;
    };
    let factor = origin.outbound.clamp(0.50, 1.35);
    let scaled = ((base_count as f64) * factor).round() as usize;
    scaled.max(2)
}

pub(crate) fn balance_is_notable(balance: &RegionalBalance) -> bool {
    balance.active_season.is_some()
        || (balance.outbound >= STRONG_OUTBOUND_THRESHOLD
            && balance.net_balance >= STRONG_NET_THRESHOLD)
        || balance.outbound <= THIN_OUTBOUND_THRESHOLD
        || balance.net_balance <= THIN_NET_THRESHOLD
}

/// One concise, plain-English spoken sentence describing regional freight
/// conditions, or `None` when the region is unremarkable: "steady" told the
/// driver nothing, and was spoken on every row bound for a quiet region.
pub fn regional_market_line(
    region_key: &str,
    day_of_year: u32,
    market_seed: u64,
    market_day: i64,
) -> Option<String> {
    let computed = compute_regional_balance(region_key, day_of_year, market_seed, market_day)?;
    let region = computed.balance.display_name.as_str();
    let line = match computed
        .balance
        .active_season
        .and_then(SeasonLayer::from_key)
    {
        Some(SeasonLayer::Produce) => {
            format!("Produce season is lifting outbound freight in {region}.")
        }
        Some(SeasonLayer::Harvest) => {
            format!("Harvest season is lifting outbound freight in {region}.")
        }
        Some(SeasonLayer::HolidayRetail) => {
            if computed.seasonal_outbound_boost >= computed.seasonal_inbound_boost {
                format!("Holiday retail shipping is lifting outbound freight in {region}.")
            } else {
                format!("Holiday retail deliveries are heavy into {region}.")
            }
        }
        None => {
            if computed.balance.outbound >= STRONG_OUTBOUND_THRESHOLD
                && computed.balance.net_balance >= STRONG_NET_THRESHOLD
            {
                format!("Outbound freight in {region} is strong.")
            } else if computed.balance.outbound <= THIN_OUTBOUND_THRESHOLD
                || computed.balance.net_balance <= THIN_NET_THRESHOLD
            {
                format!("Outbound freight in {region} is thin.")
            } else {
                return None;
            }
        }
    };
    Some(line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::regions::{region_label, REGIONS};
    use crate::data::world::get_world;

    fn hours_for_ordinal_day(day: u32) -> f64 {
        let offset = (f64::from(day) - CAREER_START_DAY_OF_YEAR).rem_euclid(365.0);
        offset * 24.0 + 12.0
    }

    #[test]
    fn freight_geography_json_loads_and_covers_all_world_regions() {
        let cat = catalog().expect("freight_geography.json loads cleanly");
        assert_eq!(cat.regions.len(), 16);
        for key in REGIONS {
            let bal =
                regional_balance(key, 15, 1, 0).unwrap_or_else(|| panic!("missing region {key:?}"));
            assert_eq!(
                Some(bal.display_name.as_str()),
                region_label(key),
                "display_name for {key} should match data::regions::region_label"
            );
        }

        let world = get_world();
        for (city_key, city) in &world.cities {
            assert!(
                regional_balance(&city.region, 80, 42, 0).is_some(),
                "world city {city_key} region {:?} must resolve in freight_geography.json",
                city.region
            );
        }
    }

    #[test]
    fn day_of_year_from_calendar_hours_aligns_with_season_calendar() {
        assert_eq!(day_of_year_from_calendar_hours(0.0), 80);
        assert_eq!(day_of_year_from_calendar_hours(hours_for_ordinal_day(1)), 1);
        assert_eq!(
            day_of_year_from_calendar_hours(hours_for_ordinal_day(135)),
            135
        );
        assert_eq!(
            day_of_year_from_calendar_hours(hours_for_ordinal_day(365)),
            365
        );
        assert_eq!(day_of_year_from_calendar_hours(f64::NAN), 80);
        assert_eq!(day_of_year_from_calendar_hours(f64::INFINITY), 80);
    }

    #[test]
    fn all_16x16_lane_rates_and_weights_stay_within_bounds_across_seasons() {
        let test_days = [15u32, 80, 135, 195, 255, 325, 365];
        let test_seeds = [0u64, 1, 42, 9999];
        let test_market_days = [0i64, 3, 27, 200];

        for &doy in &test_days {
            for &seed in &test_seeds {
                for &mday in &test_market_days {
                    for &origin in REGIONS {
                        let weight = destination_draw_weight(origin, doy, seed, mday);
                        assert!(
                            (DEST_WEIGHT_MIN..=DEST_WEIGHT_MAX).contains(&weight),
                            "draw weight {weight} out of bounds for {origin} day={doy} seed={seed} mday={mday}"
                        );
                        for &dest in REGIONS {
                            let mult = lane_rate_multiplier(origin, dest, doy, seed, mday);
                            assert!(
                                (LANE_RATE_MIN..=LANE_RATE_MAX).contains(&mult),
                                "lane rate {mult} out of [0.85, 1.20] for {origin} -> {dest} day={doy} seed={seed} mday={mday}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn directional_contrast_holds_outside_produce_season() {
        // Outside produce season (winter, early spring day 80, harvest, holiday retail),
        // Georgia (atlantic_southeast) -> Florida must pay clearly more than Florida -> Georgia.
        for doy in [15u32, 80, 200, 255, 325] {
            for seed in [1u64, 7, 42, 123, 999] {
                for mday in [0i64, 2, 11, 40] {
                    let ga_to_fl =
                        lane_rate_multiplier("atlantic_southeast", "florida", doy, seed, mday);
                    let fl_to_ga =
                        lane_rate_multiplier("florida", "atlantic_southeast", doy, seed, mday);
                    assert!(
                        ga_to_fl > fl_to_ga + 0.10,
                        "expected GA->FL ({ga_to_fl}) > FL->GA ({fl_to_ga}) on doy={doy} seed={seed} mday={mday}"
                    );
                }
            }
        }

        // Major headhaul hub -> mountain backhaul also exceeds reverse.
        let ca_to_rockies = lane_rate_multiplier("california", "rockies", 15, 42, 0);
        let rockies_to_ca = lane_rate_multiplier("rockies", "california", 15, 42, 0);
        assert!(ca_to_rockies > rockies_to_ca);
    }

    #[test]
    fn seasonal_layers_shift_the_expected_regions() {
        // Produce season (May 15, day 135) lifts Florida and California outbound.
        let fl_winter = regional_balance("florida", 15, 42, 0).unwrap();
        let fl_produce = regional_balance("florida", 135, 42, 0).unwrap();
        assert_eq!(fl_winter.active_season, None);
        assert_eq!(fl_produce.active_season, Some("produce"));
        assert!(fl_produce.outbound > fl_winter.outbound + 0.30);

        let fl_to_ga_winter = lane_rate_multiplier("florida", "atlantic_southeast", 15, 42, 0);
        let fl_to_ga_produce = lane_rate_multiplier("florida", "atlantic_southeast", 135, 42, 0);
        assert!(fl_to_ga_produce > fl_to_ga_winter);

        // Harvest season (September 12, day 255) lifts Corn Belt and Heartland outbound.
        let cb_base = regional_balance("corn_belt", 195, 42, 0).unwrap();
        let cb_harvest = regional_balance("corn_belt", 255, 42, 0).unwrap();
        assert_eq!(cb_base.active_season, None);
        assert_eq!(cb_harvest.active_season, Some("harvest"));
        assert!(cb_harvest.outbound > cb_base.outbound + 0.15);

        // Holiday retail (November 21, day 325) lifts California outbound and Northeast inbound.
        let ca_holiday = regional_balance("california", 325, 42, 0).unwrap();
        let ne_holiday = regional_balance("northeast", 325, 42, 0).unwrap();
        let ne_base = regional_balance("northeast", 15, 42, 0).unwrap();
        assert_eq!(ca_holiday.active_season, Some("holiday_retail"));
        assert_eq!(ne_holiday.active_season, Some("holiday_retail"));
        assert!(ne_holiday.inbound > ne_base.inbound + 0.15);

        // Regions outside an active seasonal layer report active_season = None.
        let rockies_produce = regional_balance("rockies", 135, 42, 0).unwrap();
        assert_eq!(rockies_produce.active_season, None);
    }

    #[test]
    fn seeded_drift_is_deterministic_bounded_and_varies_cleanly() {
        let a1 = regional_balance("heartland", 15, 42, 10).unwrap();
        let a2 = regional_balance("heartland", 15, 42, 10).unwrap();
        assert_eq!(a1, a2);

        let cat = catalog().unwrap();
        let base = &cat.regions["heartland"];

        let mut seen_outbound = std::collections::BTreeSet::new();
        for day in 0..30 {
            let b = regional_balance("heartland", 15, 42, day).unwrap();
            let diff_out = b.outbound - base.base_outbound;
            let diff_in = b.inbound - base.base_inbound;
            assert!(
                diff_out.abs() <= REGIONAL_DRIFT_MAX + 1e-6,
                "outbound drift {diff_out} exceeded +/-{REGIONAL_DRIFT_MAX} on day {day}"
            );
            assert!(
                diff_in.abs() <= REGIONAL_DRIFT_MAX + 1e-6,
                "inbound drift {diff_in} exceeded +/-{REGIONAL_DRIFT_MAX} on day {day}"
            );
            seen_outbound.insert((b.outbound * 1000.0).round() as i64);
            if day > 0 {
                let prev = regional_balance("heartland", 15, 42, day - 1).unwrap();
                assert!(
                    (b.outbound - prev.outbound).abs() < 0.09,
                    "daily drift jumped too sharply between day {} and {}: {} -> {}",
                    day - 1,
                    day,
                    prev.outbound,
                    b.outbound
                );
            }
        }
        assert!(
            seen_outbound.len() > 10,
            "expected varied daily drift, got {seen_outbound:?}"
        );

        let seed_b = regional_balance("heartland", 15, 99, 10).unwrap();
        assert_ne!(a1.outbound, seed_b.outbound);
    }

    #[test]
    fn board_offer_scaling_tracks_outbound_with_playable_floor() {
        assert_eq!(scale_board_offer_count(0, "florida", 15, 42, 0), 0);
        assert_eq!(scale_board_offer_count(1, "florida", 15, 42, 0), 1);
        assert!(scale_board_offer_count(2, "florida", 15, 42, 0) >= 2);
        assert!(scale_board_offer_count(5, "florida", 15, 42, 0) >= 2);

        let fl_count = scale_board_offer_count(8, "florida", 15, 42, 0);
        let ca_count = scale_board_offer_count(8, "california", 15, 42, 0);
        assert!(fl_count < 8, "florida base 8 should shrink, got {fl_count}");
        assert!(
            ca_count > 8,
            "california base 8 should grow, got {ca_count}"
        );
        assert!(ca_count > fl_count);

        // Produce season expands Florida's board compared to winter.
        let fl_produce = scale_board_offer_count(8, "florida", 135, 42, 0);
        assert!(fl_produce > fl_count);
    }

    #[test]
    fn unknown_regions_degrade_to_neutral_values() {
        assert_eq!(regional_balance("atlantis", 80, 1, 0), None);
        assert_eq!(regional_market_line("atlantis", 80, 1, 0), None);
        assert_eq!(lane_rate_multiplier("atlantis", "florida", 80, 1, 0), 1.0);
        assert_eq!(
            lane_rate_multiplier("california", "atlantis", 80, 1, 0),
            1.0
        );
        assert_eq!(destination_draw_weight("atlantis", 80, 1, 0), 1.0);
        assert_eq!(scale_board_offer_count(6, "atlantis", 80, 1, 0), 6);
    }

    #[test]
    fn regional_market_lines_are_plain_english_and_concise() {
        let forbidden = [
            "headhaul",
            "backhaul",
            "faf5",
            "deadhead",
            "load-to-truck",
            "net balance",
            "accessible",
            "accessibility",
            "audio-first",
            "soundscape",
            "hos",
        ];
        let mut quiet = 0;
        for doy in [15u32, 135, 255, 325] {
            for &region in REGIONS {
                let Some(line) = regional_market_line(region, doy, 42, 0) else {
                    quiet += 1;
                    continue;
                };
                assert!(!line.contains("steady"), "{line:?}");
                let name = region_label(region).unwrap();
                assert!(line.contains(name), "expected {line:?} to contain {name:?}");
                assert!(line.ends_with('.'), "expected sentence end: {line:?}");
                assert!(
                    line.split_whitespace().count() <= 14,
                    "expected concise sentence: {line:?}"
                );
                let lower = line.to_ascii_lowercase();
                for word in forbidden {
                    assert!(
                        !lower.contains(word),
                        "forbidden jargon/buzzword {word:?} in {line:?}"
                    );
                }
            }
        }

        assert!(quiet > 0, "an unremarkable region should have no line");

        // Spot-check clear phrasing across regimes.
        assert_eq!(
            regional_market_line("florida", 15, 42, 0).unwrap(),
            "Outbound freight in Florida is thin."
        );
        assert_eq!(
            regional_market_line("florida", 135, 42, 0).unwrap(),
            "Produce season is lifting outbound freight in Florida."
        );
        assert_eq!(
            regional_market_line("corn_belt", 255, 42, 0).unwrap(),
            "Harvest season is lifting outbound freight in the Corn Belt."
        );
        assert_eq!(
            regional_market_line("california", 325, 42, 0).unwrap(),
            "Holiday retail shipping is lifting outbound freight in California."
        );
        assert_eq!(
            regional_market_line("northeast", 325, 42, 0).unwrap(),
            "Holiday retail deliveries are heavy into the Northeast."
        );
    }

    #[test]
    fn malformed_or_mislabeled_provenance_is_rejected_without_panicking() {
        assert!(parse_freight_geography("{not json").is_err());

        let text = read_data_text("freight_geography.json").unwrap();
        // Hand-set numbers claiming a derivation are refused.
        let bad_base = text.replacen(r#""kind": "assumed""#, r#""kind": "derived""#, 1);
        assert!(parse_freight_geography(&bad_base).is_err());
        let bad_region = text.replacen(
            r#""provenance_kind": "assumed""#,
            r#""provenance_kind": "derived""#,
            1,
        );
        assert!(parse_freight_geography(&bad_region).is_err());

        let mut bad_season: serde_json::Value = serde_json::from_str(&text).unwrap();
        let kind = &mut bad_season["seasonal_provenance"]["kind"];
        assert_eq!(*kind, "assumed");
        *kind = serde_json::json!("read");
        assert!(parse_freight_geography(&bad_season.to_string()).is_err());
    }
}
