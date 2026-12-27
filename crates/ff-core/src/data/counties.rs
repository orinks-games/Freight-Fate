//! The county, or its Canadian equivalent, each stretch of a leg runs
//! through.
//!
//! `corridor.counties` is a list of runs in the leg's native frame: each one
//! names the area from its `at_mi` to the next run's. `cargo tools
//! census-counties` writes them from the Census Bureau's county boundaries,
//! and in Canada from the level each province uses where a US driver would
//! say county: British Columbia's regional districts, the prairie
//! municipalities, Ontario's counties, regions, districts and single-tier
//! cities, Quebec's regional county municipalities, and the Maritime
//! counties. A Canadian run names its province. A leg without the field has
//! no area to speak, and the location key says so.
//!
//! [`LocalArea`] is what the location key (Alt+5) answers from: an area by
//! name, an area on record that is not spoken, a place with no such level
//! (Yukon, the Northwest Territories, Newfoundland and Labrador), or nothing
//! known.

use serde_json::Value;

use crate::data::world_models::DataError;
use crate::data::world_parsing::{get_str, req_float};
use crate::pyfmt::py_str_float;

/// One county along a leg, from `at_mi` (native frame) to the next run.
#[derive(Debug, Clone, PartialEq)]
pub struct CountyRun {
    pub at_mi: f64,
    /// The spoken name, with its kind: "Lake County", "Orleans Parish",
    /// "Richmond City".
    pub name: String,
    pub source: String,
    /// False for an area kept on record but not spoken (an unorganized area,
    /// a First Nations reserve, a numbered census division): the run still
    /// ends the one before it, but the location key has no name to say.
    pub spoken: bool,
    /// The province or territory a Canadian run lies in, by name ("British
    /// Columbia"); empty for a US county.
    pub province: String,
    /// Why the load screen refused this run, if it did. Never stored: the
    /// bake keeps every run as written, and the screen runs on each load.
    pub rejected: Option<&'static str>,
}

/// Parse `corridor.counties`, sorted by `at_mi`.
pub fn parse_county_runs(
    raw: &[Value],
    leg_miles: f64,
    from_city: &str,
    to_city: &str,
) -> Result<Vec<CountyRun>, DataError> {
    let mut runs = raw
        .iter()
        .map(|raw| {
            let raw = raw.as_object().ok_or_else(|| {
                DataError::value(format!(
                    "{from_city} to {to_city} county run must be an object"
                ))
            })?;
            let at_mi = req_float(raw, "at_mi")?;
            if !(0.0..=leg_miles).contains(&at_mi) {
                return Err(DataError::value(format!(
                    "{from_city} to {to_city} county run has at_mi {}, outside leg mileage 0-{}",
                    py_str_float(at_mi),
                    py_str_float(leg_miles)
                )));
            }
            let name = get_str(raw, "name");
            if name.trim().is_empty() {
                return Err(DataError::value(format!(
                    "{from_city} to {to_city} county run at {} has no name",
                    py_str_float(at_mi)
                )));
            }
            Ok(CountyRun {
                at_mi,
                name,
                source: get_str(raw, "source"),
                spoken: raw.get("spoken").and_then(Value::as_bool).unwrap_or(true),
                province: get_str(raw, "province"),
                rejected: None,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    runs.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi));
    Ok(runs)
}

/// The run at `offset_mi` (native frame): the last run that starts at or
/// before it, or the first run ahead of a leg whose first run starts late.
pub fn run_at(runs: &[CountyRun], offset_mi: f64) -> Option<&CountyRun> {
    let first = runs.first()?;
    Some(
        runs.iter()
            .take_while(|run| run.at_mi <= offset_mi)
            .last()
            .unwrap_or(first),
    )
}

/// The county at `offset_mi` (native frame). Empty when the leg has no
/// county runs, or the run there is not spoken or was refused at load.
pub fn county_at(runs: &[CountyRun], offset_mi: f64) -> &str {
    match run_at(runs, offset_mi) {
        Some(run) if run.spoken && run.rejected.is_none() => run.name.as_str(),
        _ => "",
    }
}

/// The endings a US county name carries and no Canadian area does.
const US_ONLY_FORMS: &[&str] = &[" Parish", " Borough", " Census Area", " City and Borough"];

/// The load screen: refuse a run that contradicts its own leg. `regions`
/// are the leg's state and province names, from its state miles. A refused
/// run is kept, marked, and answers as missing, so the bake is never edited
/// and the rule can be judged again.
///
/// - a Canadian run on a leg that never enters its province;
/// - a US county on a leg that never leaves Canada;
/// - a Canadian run with a US county form ("Orleans Parish").
///
/// Returns how many runs it refused.
pub fn screen_county_runs(runs: &mut [CountyRun], regions: &[&str]) -> usize {
    let canadian_only = !regions.is_empty() && regions.iter().all(|r| is_province(r));
    let mut refused = 0;
    for run in runs.iter_mut() {
        let why = if !run.province.is_empty()
            && US_ONLY_FORMS.iter().any(|form| run.name.ends_with(form))
        {
            Some("a Canadian run with a US county form")
        } else if !run.province.is_empty()
            && !regions.is_empty()
            && !regions.contains(&run.province.as_str())
        {
            Some("a Canadian run in a province the leg never enters")
        } else if run.province.is_empty() && canadian_only {
            Some("a US county on a leg that never leaves Canada")
        } else {
            None
        };
        if why.is_some() {
            refused += 1;
        }
        run.rejected = why;
    }
    refused
}

/// Canada's provinces and territories, by the names the leg crossings use.
const PROVINCES: &[&str] = &[
    "Alberta",
    "British Columbia",
    "Manitoba",
    "New Brunswick",
    "Newfoundland and Labrador",
    "Nova Scotia",
    "Northwest Territories",
    "Ontario",
    "Prince Edward Island",
    "Quebec",
    "Saskatchewan",
    "Yukon",
];

fn is_province(name: &str) -> bool {
    PROVINCES.contains(&name)
}

/// A city's province for [`city_local_area`]: its state name when that is
/// a Canadian province or territory, empty in the United States.
pub fn province_of(state: &str) -> &str {
    if is_province(state) {
        state
    } else {
        ""
    }
}

/// Where the provinces have no county level at all, so the key says that
/// instead of "no county known" (director's ruling, 2026-12-22). Nunavut
/// has no road on the map.
fn has_no_counties(province: &str) -> bool {
    matches!(
        province,
        "Yukon" | "Northwest Territories" | "Newfoundland and Labrador"
    )
}

/// What the location key answers about the local area under the truck.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalArea<'a> {
    /// An area by its spoken name: "In {name}."
    Named(&'a str),
    /// Ground on record as outside any area at this level (an unorganized
    /// division, a reserve, Montréal's water territory): "No municipality
    /// here." `province` is empty in the United States.
    Unspoken { province: &'a str },
    /// The province or territory has no county level.
    NoneAtThisLevel { province: &'a str },
    /// No run covers the spot, or the one there was refused, or it belongs
    /// to the other side of a provincial line or the border.
    Missing { province: &'a str },
}

impl LocalArea<'_> {
    /// The case, for the agent server's status: named, unspoken, none or
    /// missing.
    pub fn kind(&self) -> &'static str {
        match self {
            LocalArea::Named(_) => "named",
            LocalArea::Unspoken { .. } => "unspoken",
            LocalArea::NoneAtThisLevel { .. } => "none",
            LocalArea::Missing { .. } => "missing",
        }
    }

    /// The name, where there is one to speak.
    pub fn name(&self) -> &str {
        match self {
            LocalArea::Named(name) => name,
            _ => "",
        }
    }

    /// The line Alt+5 speaks (director's wording, 2026-12-22).
    pub fn line(&self) -> String {
        match self {
            LocalArea::Named(name) => format!("In {name}."),
            LocalArea::NoneAtThisLevel { province } => match *province {
                "Yukon" => "Yukon has no counties.".to_string(),
                "Northwest Territories" => {
                    "The Northwest Territories have no counties.".to_string()
                }
                _ => "Newfoundland and Labrador has no counties.".to_string(),
            },
            LocalArea::Unspoken { province } => match *province {
                "Alberta" | "Saskatchewan" | "Manitoba" => "No municipality here.".to_string(),
                "Quebec" => "No regional county municipality here.".to_string(),
                // No other province records such ground; if one ever does,
                // the gap line is still true.
                _ => LocalArea::Missing { province }.line(),
            },
            LocalArea::Missing { province } => match *province {
                "British Columbia" => "No regional district known here.",
                "Alberta" | "Saskatchewan" | "Manitoba" => "No municipality known here.",
                "Ontario" => "No county or district known here.",
                "Quebec" => "No regional county municipality known here.",
                _ => "No county known here.",
            }
            .to_string(),
        }
    }
}

/// The local area for the run at a spot whose ground is `ground` (a state
/// or province name from the leg's crossings; empty when the leg does not
/// say). A run answers only on its own side of a provincial line and of
/// the border.
pub fn local_area<'a>(run: Option<&'a CountyRun>, ground: &'a str) -> LocalArea<'a> {
    // Ground the leg does not place takes the run's own word for it.
    let province = if ground.is_empty() {
        run.map_or("", |r| r.province.as_str())
    } else if is_province(ground) {
        ground
    } else {
        ""
    };
    if has_no_counties(province) {
        return LocalArea::NoneAtThisLevel { province };
    }
    let Some(run) = run else {
        return LocalArea::Missing { province };
    };
    if run.rejected.is_some() || run.province != province {
        return LocalArea::Missing { province };
    }
    if run.spoken {
        LocalArea::Named(run.name.as_str())
    } else {
        LocalArea::Unspoken { province }
    }
}

/// The local area of a city, from what each of its legs says where it
/// leaves the city: the answer most of them give. A city on a line can
/// answer from either side; the majority is its centre, so a town on the
/// map is not named by the rural municipality one road leaves through. The
/// first answer to reach the top count wins a tie, so the answer follows
/// the map's leg order and never changes between presses. With no area on
/// record at any leg end it is the city's own province that answers
/// (`province`, a name; empty in the United States).
pub fn city_local_area<'a>(
    answers: impl IntoIterator<Item = LocalArea<'a>>,
    province: &'a str,
) -> LocalArea<'a> {
    let mut votes: Vec<(LocalArea<'a>, usize)> = Vec::new();
    for answer in answers {
        if !matches!(answer, LocalArea::Named(_) | LocalArea::Unspoken { .. }) {
            continue;
        }
        match votes.iter_mut().find(|(a, _)| *a == answer) {
            Some((_, count)) => *count += 1,
            None => votes.push((answer, 1)),
        }
    }
    let top = votes.iter().map(|(_, count)| *count).max().unwrap_or(0);
    if let Some((answer, _)) = votes.into_iter().find(|(_, count)| *count == top) {
        return answer;
    }
    if has_no_counties(province) {
        LocalArea::NoneAtThisLevel { province }
    } else {
        LocalArea::Missing { province }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn runs() -> Vec<CountyRun> {
        parse_county_runs(
            &[
                json!({"at_mi": 12.4, "name": "Lake County", "source": "s"}),
                json!({"at_mi": 0.0, "name": "Cook County", "source": "s"}),
            ],
            40.0,
            "a",
            "b",
        )
        .unwrap()
    }

    #[test]
    fn the_run_under_the_truck_names_the_county() {
        let runs = runs();
        assert_eq!(county_at(&runs, 0.0), "Cook County");
        assert_eq!(county_at(&runs, 12.3), "Cook County");
        assert_eq!(county_at(&runs, 12.4), "Lake County");
        assert_eq!(county_at(&runs, 40.0), "Lake County");
        assert_eq!(county_at(&[], 5.0), "");
    }

    #[test]
    fn a_silent_division_ends_the_county_before_it_and_names_nothing() {
        let runs = parse_county_runs(
            &[
                json!({"at_mi": 0.0, "name": "Kenora District", "source": "s"}),
                json!({"at_mi": 30.0, "name": "Division No. 1", "source": "s", "spoken": false}),
            ],
            40.0,
            "a",
            "b",
        )
        .unwrap();
        assert_eq!(county_at(&runs, 29.0), "Kenora District");
        assert_eq!(county_at(&runs, 31.0), "");
    }

    fn run(name: &str, province: &str, spoken: bool) -> CountyRun {
        CountyRun {
            at_mi: 0.0,
            name: name.into(),
            source: String::new(),
            spoken,
            province: province.into(),
            rejected: None,
        }
    }

    /// Every case of the key's answer: (run there, ground, answer, line).
    #[test]
    fn the_local_area_answers_every_case_by_the_ground_under_the_truck() {
        let named_bc = run(
            "the Fraser Valley Regional District",
            "British Columbia",
            true,
        );
        let reserve = run("Stoney 142, 143, 144 (IRI)", "Alberta", false);
        let qc_reserve = run("Pessamit (R)", "Quebec", false);
        let us = run("Whatcom County", "", true);
        let yukon = run("Yukon", "Yukon", false);
        let mut refused = run("Orleans Parish", "Quebec", true);
        refused.rejected = Some("test");
        let cases: Vec<(Option<&CountyRun>, &str, LocalArea, &str)> = vec![
            (
                Some(&named_bc),
                "British Columbia",
                LocalArea::Named("the Fraser Valley Regional District"),
                "In the Fraser Valley Regional District.",
            ),
            (
                Some(&us),
                "Washington",
                LocalArea::Named("Whatcom County"),
                "In Whatcom County.",
            ),
            // A run never answers across the border, either way.
            (
                Some(&us),
                "British Columbia",
                LocalArea::Missing {
                    province: "British Columbia",
                },
                "No regional district known here.",
            ),
            (
                Some(&named_bc),
                "Washington",
                LocalArea::Missing { province: "" },
                "No county known here.",
            ),
            // Nor across a provincial line.
            (
                Some(&named_bc),
                "Alberta",
                LocalArea::Missing {
                    province: "Alberta",
                },
                "No municipality known here.",
            ),
            // Ground on record with no municipality is not a gap.
            (
                Some(&reserve),
                "Alberta",
                LocalArea::Unspoken {
                    province: "Alberta",
                },
                "No municipality here.",
            ),
            (
                Some(&qc_reserve),
                "Quebec",
                LocalArea::Unspoken { province: "Quebec" },
                "No regional county municipality here.",
            ),
            (
                Some(&yukon),
                "Yukon",
                LocalArea::NoneAtThisLevel { province: "Yukon" },
                "Yukon has no counties.",
            ),
            (
                None,
                "Northwest Territories",
                LocalArea::NoneAtThisLevel {
                    province: "Northwest Territories",
                },
                "The Northwest Territories have no counties.",
            ),
            (
                None,
                "Newfoundland and Labrador",
                LocalArea::NoneAtThisLevel {
                    province: "Newfoundland and Labrador",
                },
                "Newfoundland and Labrador has no counties.",
            ),
            (
                None,
                "Ontario",
                LocalArea::Missing {
                    province: "Ontario",
                },
                "No county or district known here.",
            ),
            (
                None,
                "Quebec",
                LocalArea::Missing { province: "Quebec" },
                "No regional county municipality known here.",
            ),
            (
                Some(&refused),
                "Quebec",
                LocalArea::Missing { province: "Quebec" },
                "No regional county municipality known here.",
            ),
            (
                None,
                "Nova Scotia",
                LocalArea::Missing {
                    province: "Nova Scotia",
                },
                "No county known here.",
            ),
            (
                None,
                "",
                LocalArea::Missing { province: "" },
                "No county known here.",
            ),
            // Ground the leg does not place takes the run's province.
            (
                Some(&named_bc),
                "",
                LocalArea::Named("the Fraser Valley Regional District"),
                "In the Fraser Valley Regional District.",
            ),
        ];
        for (run, ground, answer, line) in cases {
            let got = local_area(run, ground);
            assert_eq!(got, answer, "{run:?} on {ground:?}");
            assert_eq!(got.line(), line, "{run:?} on {ground:?}");
        }
    }

    #[test]
    fn a_city_answers_with_the_area_most_of_its_legs_leave_through() {
        let calgary = LocalArea::Named("the City of Calgary");
        let rocky_view = LocalArea::Named("Rocky View County");
        assert_eq!(
            city_local_area([calgary, rocky_view, calgary], "Alberta"),
            calgary
        );
        // A tie goes to the first leg on the map.
        assert_eq!(
            city_local_area([rocky_view, calgary], "Alberta"),
            rocky_view
        );
        // A reserve is not named by the neighbour one road leaves through.
        let reserve = LocalArea::Unspoken {
            province: "Alberta",
        };
        assert_eq!(
            city_local_area([reserve, rocky_view, reserve], "Alberta"),
            reserve
        );
        assert_eq!(
            city_local_area([LocalArea::Missing { province: "Yukon" }], "Yukon"),
            LocalArea::NoneAtThisLevel { province: "Yukon" }
        );
        assert_eq!(
            city_local_area([], "Quebec"),
            LocalArea::Missing { province: "Quebec" }
        );
    }

    #[test]
    fn the_load_screen_refuses_runs_that_contradict_their_leg() {
        let mut runs = vec![
            run("Hastings County", "Ontario", true),
            run("Orleans Parish", "Ontario", true),
            run("the Cariboo Regional District", "British Columbia", true),
            run("Lake County", "", true),
        ];
        assert_eq!(screen_county_runs(&mut runs, &["Ontario"]), 3);
        assert_eq!(runs[0].rejected, None);
        assert!(runs[1].rejected.unwrap().contains("US county form"));
        assert!(runs[2].rejected.unwrap().contains("never enters"));
        assert!(runs[3].rejected.unwrap().contains("never leaves Canada"));
        // A cross-border leg keeps both sides.
        let mut runs = vec![
            run("Whatcom County", "", true),
            CountyRun {
                at_mi: 5.0,
                ..run(
                    "the Fraser Valley Regional District",
                    "British Columbia",
                    true,
                )
            },
        ];
        assert_eq!(
            screen_county_runs(&mut runs, &["Washington", "British Columbia"]),
            0
        );
        assert_eq!(county_at(&runs, 0.0), "Whatcom County");
    }

    #[test]
    fn a_run_off_the_leg_or_without_a_name_is_refused() {
        assert!(parse_county_runs(&[json!({"at_mi": 41.0, "name": "X"})], 40.0, "a", "b").is_err());
        assert!(parse_county_runs(&[json!({"at_mi": 1.0, "name": " "})], 40.0, "a", "b").is_err());
    }
}
