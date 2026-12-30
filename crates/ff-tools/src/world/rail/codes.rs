//! The federal layers' codes and words, read into the export's schema:
//! NARN's `NET` and `PASSNGR`, the FRA inventory's warning devices and
//! whistle bans, and Transport Canada's railway and road names. Split out
//! of `sample.rs` (`cargo tools rail-export-sample`).

/// `(traffic, usage, passenger services)` from NARN's `NET` and `PASSNGR`
/// codes (NARN data dictionary, doi 10.21949/1528950). `None` for a rail
/// ferry, which is not track. DERIVED: NARN does not tell a main line from
/// a branch; `usage` is refined later by [`refine_usage`].
pub fn traffic_of(
    net: &str,
    passngr: &str,
) -> Option<(&'static str, &'static str, Vec<&'static str>)> {
    let passenger: Vec<&str> = match passngr {
        "A" => vec!["intercity"],
        "B" | "E" => vec!["intercity", "commuter"],
        "C" => vec!["commuter"],
        "I" => vec!["intercity"],
        "T" => vec!["tourist"],
        _ => vec![],
    };
    let (traffic, usage) = match net {
        // Main sub network, and passing sidings on it.
        "M" | "S" => ("freight", "branch"),
        "I" | "O" => ("freight", "industrial"),
        "Y" => ("freight", "yard"),
        "A" | "R" | "T" | "X" => ("out_of_use", "branch"),
        "F" => return None,
        _ => ("uncertain", "branch"),
    };
    // Rapid transit is out of scope (streetcars and light rail).
    let traffic = if passngr == "R" {
        "uncertain"
    } else if traffic == "freight" && !passenger.is_empty() {
        "shared"
    } else {
        traffic
    };
    Some((traffic, usage, passenger))
}

/// A line of the main network is `main` when the defence network carries
/// it, it has two tracks or more, or its crossings report ten trains a day
/// or more; otherwise `branch`. DERIVED.
pub fn refine_usage(net: &str, stracnet: &str, tracks: u32, trains: Option<f64>) -> &'static str {
    if !matches!(net, "M" | "S") {
        return match net {
            "I" | "O" => "industrial",
            "Y" => "yard",
            _ => "branch",
        };
    }
    if stracnet == "S" || tracks >= 2 || trains.is_some_and(|t| t >= 10.0) {
        "main"
    } else {
        "branch"
    }
}

/// The inventory's warning device code, as the schema's words.
pub fn warning_of(wdcode: &str) -> Vec<&'static str> {
    match wdcode {
        "All other Gates" | "Four Quad (full barrier) Gates" => vec!["gates", "lights", "bell"],
        "Flashing lights" | "Highway signals, bells" | "Special Active Warning Devices" => {
            vec!["lights", "bell"]
        }
        "Crossbucks" => vec!["crossbucks"],
        "Stop signs" => vec!["crossbucks", "stop_sign"],
        _ => vec![],
    }
}

pub fn horn_of(whistle_ban: &str) -> &'static str {
    match whistle_ban {
        "No" => "sounded",
        "24 hr" => "quiet_zone",
        _ => "unknown",
    }
}

/// NARN's owner code for a railway Transport Canada names, where the two
/// are the same company. Used only to break a near tie between tracks.
pub(super) fn tc_railroad(name: &str) -> Option<&'static str> {
    match name {
        n if n.starts_with("Canadian National") => Some("CN"),
        n if n.starts_with("Canadian Pacific") => Some("CPKC"),
        n if n.starts_with("Carlton Trail") => Some("CTRW"),
        n if n.starts_with("Great Sandhills") => Some("GSR"),
        n if n.starts_with("Great Western") => Some("GWRS"),
        n if n.starts_with("Last Mountain") => Some("LMR"),
        n if n.starts_with("Fife Lake") => Some("FLR"),
        n if n.starts_with("Southern Railway of British") => Some("SRY"),
        _ => None,
    }
}

/// A road name that is a numbered highway ("Hwy 42", "Highway 16") is its
/// route number too.
pub(super) fn tc_ref(road: &str) -> &str {
    let l = road.to_ascii_lowercase();
    if l.starts_with("hwy") || l.starts_with("highway") || l.starts_with("route") {
        road
    } else {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narn_codes_read_into_the_schema() {
        assert_eq!(traffic_of("M", "").unwrap().0, "freight");
        assert_eq!(traffic_of("M", "A").unwrap().0, "shared");
        assert_eq!(traffic_of("X", "").unwrap().0, "out_of_use");
        assert_eq!(traffic_of("Y", "").unwrap().1, "yard");
        assert!(traffic_of("F", "").is_none());
        assert_eq!(refine_usage("M", "S", 1, None), "main");
        assert_eq!(refine_usage("M", "", 1, Some(4.0)), "branch");
        assert_eq!(refine_usage("M", "", 2, None), "main");
    }

    #[test]
    fn inventory_words_read_into_the_schema() {
        assert_eq!(
            warning_of("All other Gates"),
            vec!["gates", "lights", "bell"]
        );
        assert_eq!(warning_of("Crossbucks"), vec!["crossbucks"]);
        assert!(warning_of("").is_empty());
        assert_eq!(horn_of("24 hr"), "quiet_zone");
        assert_eq!(horn_of(""), "unknown");
    }
}
