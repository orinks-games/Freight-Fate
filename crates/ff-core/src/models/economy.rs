//! Money: fuel prices, repairs, and running costs (port of
//! `freight_fate/models/economy.py`).

use crate::pyfmt::{fmt_grouped, round_py_n};
use crate::pyrandom::PyRandom;

/// Diesel prices in Canadian cents per liter, after the consumer carbon tax
/// ended on April 1, 2025, from Statistics Canada table 18-10-0001-01,
/// "Diesel fuel at self service filling stations".
///
/// - Yukon, read: Whitehorse's April to December 2025 average, 162.9
///   (162.9 every month from May; 163.3 in April).
/// - British Columbia, derived: Vancouver's April to December 2025 average
///   (174.1) with Metro Vancouver's extra motor fuel tax taken out, so the
///   price stands for the province rather than the TransLink region. B.C.
///   charges 27.50 cents a liter on clear diesel in the Vancouver area and
///   15.00 elsewhere; taking the 12.50 difference out of 174.1 gives 161.6.
/// - Ontario, read: Toronto's April to December 2025 average, 138.1 (table
///   read 2026-11-22; Ottawa's Ontario part averaged 140.6).
/// - Quebec, read: Québec City's April to December 2025 average, 172.2
///   (table read 2026-11-22; Montréal averaged 172.8).
/// - Alberta, derived: the mean of Calgary's (138.2) and Edmonton's (135.2)
///   April to December 2025 averages, 136.7.
/// - Saskatchewan, derived: the mean of Regina's (139.1) and Saskatoon's
///   (141.6) April to December 2025 averages, 140.4.
/// - Manitoba, read: Winnipeg's April to December 2025 average, 144.8.
/// - Northwest Territories, read: Yellowknife's April to December 2025
///   average, 155.8 (table read 2026-11-22).
/// - New Brunswick, read: Saint John's April to December 2025 average, 154.4
///   (the table's only New Brunswick city).
/// - Newfoundland and Labrador, read: St. John's April to December 2025
///   average, 161.4 (the table's only Newfoundland and Labrador city; table
///   read 2026-12-09). Labrador's towns pay more than St. John's; the table
///   prices none of them.
/// - Nova Scotia, read: Halifax's April to December 2025 average, 153.9 (the
///   table's only Nova Scotia city).
/// - Prince Edward Island, read: the April to December 2025 average of the
///   table's Charlottetown and Summerside row, 160.2.
///
/// Alberta, Saskatchewan and Manitoba read from the table's CSV as
/// downloaded 2026-11-22 (data through October 2026); New Brunswick, Nova
/// Scotia and Prince Edward Island from the same CSV, read 2026-11-22.
pub const CANADA_DIESEL_CENTS_PER_L: &[(&str, &str, f64)] = &[
    ("BC", "British Columbia", 161.6),
    ("YT", "Yukon", 162.9),
    ("AB", "Alberta", 136.7),
    ("SK", "Saskatchewan", 140.4),
    ("MB", "Manitoba", 144.8),
    ("ON", "Ontario", 138.1),
    ("QC", "Quebec", 172.2),
    ("NT", "Northwest Territories", 155.8),
    ("NB", "New Brunswick", 154.4),
    ("NS", "Nova Scotia", 153.9),
    ("PE", "Prince Edward Island", 160.2),
    ("NL", "Newfoundland and Labrador", 161.4),
];

/// Litres in one US gallon.
pub const LITRES_PER_US_GALLON: f64 = 3.785411784;

/// Diesel $/gal by region, nudged by a per-session market wobble.
///
/// Kept in the Python dict's insertion order: [`Economy::new`] draws one
/// market wobble per region in this order, so the order is part of the seed.
pub const REGION_FUEL_PRICE: &[(&str, f64)] = &[
    ("northeast", 4.15),
    ("appalachia", 3.95),
    ("great_lakes", 3.75),
    ("upper_midwest", 3.55),
    ("corn_belt", 3.55),
    ("heartland", 3.60),
    ("southern_plains", 3.45),
    ("mid_south", 3.45),
    ("atlantic_southeast", 3.65),
    ("gulf_coast", 3.40),
    ("florida", 3.85),
    ("rockies", 3.95),
    ("great_basin", 4.10),
    ("desert_southwest", 4.00),
    ("california", 5.10),
    ("pacific_northwest", 4.45),
];

/// `REGION_FUEL_PRICE.get(region)`.
pub fn region_fuel_price(region: &str) -> Option<f64> {
    REGION_FUEL_PRICE
        .iter()
        .find(|(key, _)| *key == region)
        .map(|(_, price)| *price)
}

/// Canadian diesel price in USD per US gallon, for a state or province code
/// or name. Values use Statistics Canada table 18-10-0001-01's 2025 annual
/// average and the Bank of Canada 2025 CAD/USD average.
pub fn canada_diesel_usd_per_gal(jurisdiction: &str) -> Option<f64> {
    CANADA_DIESEL_CENTS_PER_L
        .iter()
        .find(|(code, name, _)| *code == jurisdiction || *name == jurisdiction)
        .map(|(_, _, cents_per_litre)| {
            *cents_per_litre / 100.0 * LITRES_PER_US_GALLON
                / crate::models::enforcement::CAD_PER_USD
        })
}

/// Canadian dollars per liter for a USD-per-US-gallon price.
pub fn cad_per_litre(usd_per_gal: f64) -> f64 {
    usd_per_gal * crate::models::enforcement::CAD_PER_USD / LITRES_PER_US_GALLON
}

/// Diesel price assumed for a region the table does not know.
pub const DEFAULT_FUEL_PRICE: f64 = 3.80;

/// $ per percent of damage repaired.
pub const REPAIR_COST_PER_PCT: f64 = 85.0;
// Body damage does not price by the percent. Light damage is panels and
// lamps; deep damage is frame, driveline, and cooling package, and the labour
// to reach any of it goes up with everything else that has to come off first.
// So the bill curves: a truck at ninety percent is not three times the bill of
// one at thirty, it is closer to seven. The curve is negligible at the shallow
// end on purpose -- a careful driver's occasional scrape prices as it always
// did -- and only bites where the driver has been ignoring warnings.
pub const REPAIR_SEVERITY_CURVE: f64 = 2.0;
/// A real bed near the lot: full-quality rest for money.
pub const MOTEL_COST: f64 = 95.0;

// Dispatcher pay advances: a recovery line for a driver who has run the
// balance negative and can no longer afford fuel. Cash now, drawn against
// the next settlement and repaid automatically at delivery. Offered only
// when cash is already low so it stays a safety net against a soft lock,
// not free liquidity. Mirrors how carriers and factoring services front a
// driver fuel money against a load in transit.
/// Most you can owe at once.
pub const PAY_ADVANCE_LIMIT: f64 = 1500.0;
/// Cash per request.
pub const PAY_ADVANCE_GRANT: f64 = 500.0;
/// Only offered at single-digit cash or worse.
pub const PAY_ADVANCE_ELIGIBLE_BELOW: f64 = 10.0;

/// How much dearer a percent of damage is at this depth. 1.0 at zero.
///
/// One curve, shared by the terminal garage and the road shops, so a driver
/// is never quoted two different theories of what their truck is worth.
pub fn damage_severity_mult(damage_pct: f64) -> f64 {
    let depth = (damage_pct / 100.0).clamp(0.0, 1.0);
    1.0 + REPAIR_SEVERITY_CURVE * depth * depth
}

/// Dollars a dispatcher will advance now, or 0 when none is available.
///
/// Available only while cash is low (a recovery tool) and only up to the
/// outstanding-advance ceiling, so it can never become a bottomless loan.
pub fn pay_advance_grant(money: f64, outstanding: f64, used_for_load: bool) -> f64 {
    if used_for_load || money >= PAY_ADVANCE_ELIGIBLE_BELOW {
        return 0.0;
    }
    let headroom = PAY_ADVANCE_LIMIT - outstanding.max(0.0);
    if headroom < 1.0 {
        return 0.0;
    }
    round_py_n(PAY_ADVANCE_GRANT.min(headroom), 2)
}

/// Spoken explanation for why no advance is available right now.
pub fn pay_advance_unavailable_reason(money: f64, outstanding: f64, used_for_load: bool) -> String {
    let _ = outstanding;
    if used_for_load {
        return "Pay advance already taken for this load. Deliver it first.".to_string();
    }
    if money >= PAY_ADVANCE_ELIGIBLE_BELOW {
        return format!(
            "Pay advances are for low cash only. You have {} dollars.",
            fmt_grouped(money, 0)
        );
    }
    "Pay-advance limit reached. Deliver a load to pay it down.".to_string()
}

/// The per-session fuel market: one wobble per region, drawn once, unless
/// this week's real national price has been handed in.
#[derive(Debug, Clone, PartialEq)]
pub struct Economy {
    /// `(region, multiplier)` in [`REGION_FUEL_PRICE`] order.
    market: Vec<(&'static str, f64)>,
    /// This week's US average diesel price per gallon from the live feed
    /// (`sim::real_fuel_price`), when real fuel prices are on. Replaces the
    /// wobble: the table's regional spread rides on top of it instead.
    live_national: Option<f64>,
}

impl Economy {
    /// `Economy(seed)`. `None` is `random.Random(None)`: an unseeded,
    /// irreproducible market.
    pub fn new(seed: Option<i64>) -> Self {
        let mut rng = match seed {
            Some(seed) => PyRandom::new_from_i64(seed),
            None => PyRandom::new_unseeded(),
        };
        let market = REGION_FUEL_PRICE
            .iter()
            .map(|(region, _)| (*region, rng.uniform(0.92, 1.10)))
            .collect();
        Self {
            market,
            live_national: None,
        }
    }

    /// The baked table's own national level: the plain mean of its regions.
    /// Derived from the table, so the live price slots in where the table's
    /// average sat and each region keeps its usual distance from it.
    pub fn table_national_price() -> f64 {
        REGION_FUEL_PRICE
            .iter()
            .map(|(_, price)| *price)
            .sum::<f64>()
            / REGION_FUEL_PRICE.len() as f64
    }

    /// Hand in this week's national diesel price, or take it away again.
    /// A price that is not a positive finite number is ignored.
    pub fn set_live_national_price(&mut self, price: Option<f64>) {
        self.live_national = price.filter(|p| p.is_finite() && *p > 0.0);
    }

    /// The live national price in force, when there is one.
    pub fn live_national_price(&self) -> Option<f64> {
        self.live_national
    }

    /// This session's wobble for a region (1.0 when the region is unknown).
    fn market_mult(&self, region: &str) -> f64 {
        self.market
            .iter()
            .find(|(key, _)| *key == region)
            .map(|(_, mult)| *mult)
            .unwrap_or(1.0)
    }

    pub fn fuel_price(&self, region: &str) -> f64 {
        let base = region_fuel_price(region).unwrap_or(DEFAULT_FUEL_PRICE);
        match self.live_national {
            // Derived: this week's national pump price plus the table's own
            // spread for the region above or below its mean. Regional diesel
            // differences are mostly taxes and freight, a dollar figure that
            // rides on the national level rather than a share of it, so the
            // spread adds instead of scaling.
            Some(live) => round_py_n((live + (base - Self::table_national_price())).max(0.5), 2),
            None => round_py_n(base * self.market_mult(region), 2),
        }
    }

    pub fn fuel_cost(&self, region: &str, gallons: f64) -> f64 {
        round_py_n(self.fuel_price(region) * gallons, 2)
    }

    /// Diesel price for a market and jurisdiction. Canadian prices use their
    /// 2025 local annual average with the market's session wobble, or the live
    /// US national price adjustment; all other jurisdictions use the
    /// unchanged regional price.
    pub fn fuel_price_at(&self, region: &str, jurisdiction: &str) -> f64 {
        let Some(base) = canada_diesel_usd_per_gal(jurisdiction) else {
            return self.fuel_price(region);
        };
        match self.live_national {
            Some(live) => round_py_n((live + (base - Self::table_national_price())).max(0.5), 2),
            None => round_py_n(base * self.market_mult(region), 2),
        }
    }

    /// Fuel cost for a market, jurisdiction, and number of US gallons.
    pub fn fuel_cost_at(&self, region: &str, jurisdiction: &str, gallons: f64) -> f64 {
        round_py_n(self.fuel_price_at(region, jurisdiction) * gallons, 2)
    }

    pub fn repair_cost(damage_pct: f64) -> f64 {
        round_py_n(
            damage_pct * REPAIR_COST_PER_PCT * damage_severity_mult(damage_pct),
            2,
        )
    }
}

impl Default for Economy {
    fn default() -> Self {
        Self::new(None)
    }
}

#[cfg(test)]
mod tests {
    //! Ported from `tests/test_pay_advance.py` (the pure half),
    //! `tests/test_driving_damage_bands.py::test_repair_cost_curves_up_instead_of_scaling_by_the_percent`,
    //! and `tests/test_regions.py::test_every_region_covered_in_flavor_tables`
    //! for the fuel table.

    use super::*;

    // -- tests/test_pay_advance.py ------------------------------------------

    #[test]
    fn test_no_advance_when_cash_is_healthy() {
        assert_eq!(
            pay_advance_grant(PAY_ADVANCE_ELIGIBLE_BELOW, 0.0, false),
            0.0
        );
        assert_eq!(pay_advance_grant(10.0, 0.0, false), 0.0);
        assert_eq!(pay_advance_grant(400.0, 0.0, false), 0.0);
        assert_eq!(pay_advance_grant(5000.0, 0.0, false), 0.0);
    }

    #[test]
    fn test_advance_available_when_broke() {
        assert_eq!(pay_advance_grant(-300.0, 0.0, false), PAY_ADVANCE_GRANT);
        assert_eq!(pay_advance_grant(0.0, 0.0, false), PAY_ADVANCE_GRANT);
        assert_eq!(pay_advance_grant(9.99, 0.0, false), PAY_ADVANCE_GRANT);
    }

    #[test]
    fn test_advance_only_once_per_load() {
        assert_eq!(pay_advance_grant(0.0, 0.0, true), 0.0);
        assert!(pay_advance_unavailable_reason(0.0, 0.0, true).contains("already taken"));
    }

    #[test]
    fn test_advance_is_capped_by_the_outstanding_limit() {
        // Almost at the ceiling: only the remaining headroom is offered.
        let near_limit = PAY_ADVANCE_LIMIT - 100.0;
        assert_eq!(pay_advance_grant(-50.0, near_limit, false), 100.0);
        // At the ceiling: nothing more until a delivery pays it down.
        assert_eq!(pay_advance_grant(-50.0, PAY_ADVANCE_LIMIT, false), 0.0);
    }

    #[test]
    fn test_unavailable_reason_distinguishes_healthy_cash_from_the_limit() {
        assert!(pay_advance_unavailable_reason(5000.0, 0.0, false).contains("low cash"));
        assert!(pay_advance_unavailable_reason(-50.0, PAY_ADVANCE_LIMIT, false).contains("limit"));
    }

    #[test]
    fn healthy_cash_reason_spells_the_money_grouped() {
        assert_eq!(
            pay_advance_unavailable_reason(5000.0, 0.0, false),
            "Pay advances are for low cash only. You have 5,000 dollars."
        );
    }

    // `test_terminal_pay_advance_option_only_appears_when_available` is live in `crates/freight-fate/tests/states_city.rs`.

    // `test_rest_stop_pay_advance_option_only_appears_when_available` is live in `crates/freight-fate/tests/states_driving_menus_rest.rs`.

    // -- tests/test_driving_damage_bands.py ---------------------------------

    #[test]
    fn test_repair_cost_curves_up_instead_of_scaling_by_the_percent() {
        // A truck at ninety is far more than three times the bill of one at thirty.
        assert_eq!(Economy::repair_cost(0.0), 0.0);
        let shallow = Economy::repair_cost(30.0);
        let deep = Economy::repair_cost(90.0);
        assert!(deep / shallow > 5.0);
        // The shallow end stays close to the old flat rate: a careful driver's
        // occasional scrape must not suddenly cost more than it used to.
        assert!(Economy::repair_cost(10.0) < 10.0 * REPAIR_COST_PER_PCT * 1.05);
    }

    #[test]
    fn road_shops_share_the_garage_severity_curve() {
        // The pure half of test_road_shops_share_the_garage_severity_curve;
        // the road_repair_cost comparison needs states::driving_core.
        assert!(damage_severity_mult(80.0) > damage_severity_mult(20.0));
        assert!(damage_severity_mult(20.0) > 1.0);
        assert_eq!(damage_severity_mult(0.0), 1.0);
    }

    // -- the fuel market ----------------------------------------------------

    #[test]
    fn test_a_live_national_price_carries_the_regional_spread_and_drops_the_wobble() {
        let mut economy = Economy::new(Some(42));
        let seeded_ca = economy.fuel_price("california");
        economy.set_live_national_price(Some(5.967));
        assert_eq!(economy.live_national_price(), Some(5.967));
        let mean = Economy::table_national_price();
        // California sits its usual dollar-and-change above the national
        // level, not a third above it.
        let expected_ca = round_py_n(5.967 + (5.10 - mean), 2);
        assert_eq!(economy.fuel_price("california"), expected_ca);
        assert!(economy.fuel_price("california") != seeded_ca);
        assert_eq!(
            economy.fuel_price("gulf_coast"),
            round_py_n(5.967 + (3.40 - mean), 2)
        );
        // A region the table does not know rides the default's spread.
        assert_eq!(
            economy.fuel_price("nowhere"),
            round_py_n(5.967 + (DEFAULT_FUEL_PRICE - mean), 2)
        );
        assert_eq!(
            economy.fuel_cost("gulf_coast", 100.0),
            round_py_n(economy.fuel_price("gulf_coast") * 100.0, 2)
        );
        // Nonsense is ignored, and taking the price away restores the wobble.
        economy.set_live_national_price(Some(f64::NAN));
        assert_eq!(economy.live_national_price(), None);
        assert_eq!(economy.fuel_price("california"), seeded_ca);
    }

    #[test]
    fn test_every_region_covered_in_flavor_tables() {
        // tests/test_regions.py, the REGION_FUEL_PRICE row.
        let missing: Vec<&str> = crate::data::regions::REGIONS
            .iter()
            .copied()
            .filter(|region| region_fuel_price(region).is_none())
            .collect();
        assert!(
            missing.is_empty(),
            "REGION_FUEL_PRICE is missing regions: {missing:?}"
        );
    }

    #[test]
    fn seeded_economy_is_deterministic_and_bounded() {
        let a = Economy::new(Some(7));
        let b = Economy::new(Some(7));
        assert_eq!(a, b);
        for (region, base) in REGION_FUEL_PRICE {
            let price = a.fuel_price(region);
            assert!(price >= round_py_n(base * 0.92, 2) - 0.01);
            assert!(price <= round_py_n(base * 1.10, 2) + 0.01);
        }
        assert_eq!(a.fuel_price("nowhere"), DEFAULT_FUEL_PRICE);
        assert_eq!(a.fuel_cost("nowhere", 10.0), 38.0);
    }

    #[test]
    fn seeded_economy_matches_cpython() {
        // python: Economy(seed=42).fuel_price("northeast") with the same
        // draw order (first uniform(0.92, 1.10) of Random(42) is
        // 0.92 + 0.18 * 0.6394267984578837).
        let e = Economy::new(Some(42));
        let expected = round_py_n(4.15 * (0.92 + 0.18 * 0.639_426_798_457_883_7), 2);
        assert_eq!(e.fuel_price("northeast"), expected);
    }
}
