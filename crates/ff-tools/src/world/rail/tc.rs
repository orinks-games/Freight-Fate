//! Transport Canada's Grade Crossings Inventory, read for
//! `cargo tools rail-export-sample --tc-inventory FILE`.
//!
//! The inventory is one CSV row per grade crossing, published on
//! open.canada.ca under the Open Government Licence - Canada (dataset
//! d0f54727-6c0b-4e5a-aa04-ea1463cf9f4c, the 2023 update). Every row is a
//! crossing at grade: the inventory lists no bridges or tunnels.
//!
//! What each field gives, by its data dictionary:
//!
//! * `Location`: "more common identifier, often name of the road". READ as
//!   the road's name, cut at the first "(": the bracket says where the
//!   crossing is ("Twp Rd 294 (Along Hwy 16)"), and the road it names there
//!   is not the crossing's road.
//! * `Protection`: Passive (signs only), Active - FLB (flashing lights and
//!   bells), Active - FLBG (lights, bells and gates). READ.
//! * `Trains Daily`: Transport Canada's estimate of freight and passenger
//!   movements a day, one number. The total is READ; the inventory has no
//!   day and night split, so the even split is ASSUMED and the record says
//!   so.
//! * `Train Max Speed (mph)`, `Tracks`, `Access`: READ.
//! * `Latitude`, `Longitude`: READ. The decimals given set how far the
//!   point can be from where it was measured: half the last digit, in
//!   metres (DERIVED). A point that can be more than [`MAX_ROUNDING_M`] off
//!   in either direction cannot be linked to a track within 60 m, and is
//!   left out and counted. Four decimals of latitude pass; three decimals
//!   of longitude pass north of 45 degrees.
//!
//! The inventory has no whistle (horn) field, no route class and no rail
//! line geometry; the line comes from NARN, which covers Canada.

use std::path::Path;

/// The release read: the dataset's own title ("2023 update"), checked on
/// open.canada.ca on 2026-12-30.
pub const RELEASE: &str = "2023-update";
pub const URL: &str = "https://open.canada.ca/data/dataset/d0f54727-6c0b-4e5a-aa04-ea1463cf9f4c";
pub const LICENCE: &str = "OGL-Canada-2.0";
/// The most a rounded position may be off, in metres, in either direction.
pub const MAX_ROUNDING_M: f64 = 40.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Crossing {
    pub number: String,
    pub province: String,
    pub railway: String,
    pub subdivision: String,
    pub public: bool,
    pub lat: f64,
    pub lon: f64,
    /// `Location` before any bracket.
    pub road: String,
    /// The whole `Location`, kept for the table.
    pub location: String,
    pub authority: String,
    pub warning: Vec<&'static str>,
    pub trains_daily: Option<f64>,
    pub max_mph: Option<f64>,
    pub tracks: Option<u32>,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Report {
    pub rows: usize,
    pub in_provinces: usize,
    pub no_position: usize,
    pub coarse_position: usize,
    /// Rows whose `Location` names no road before its bracket.
    pub no_road: usize,
}

/// One CSV line, with quoted fields.
fn fields(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out.into_iter().map(|f| f.trim().to_string()).collect()
}

pub fn warning_of(protection: &str) -> Vec<&'static str> {
    match protection {
        "Active - FLBG" => vec!["gates", "lights", "bell"],
        "Active - FLB" => vec!["lights", "bell"],
        "Passive" => vec!["crossbucks"],
        _ => vec![],
    }
}

fn decimals(text: &str) -> i32 {
    text.split('.').nth(1).map_or(0, |d| d.len() as i32)
}

/// How far a position written with these decimals can be from the point
/// measured, in metres: (north-south, east-west).
pub fn rounding_m(lat: f64, lat_decimals: i32, lon_decimals: i32) -> (f64, f64) {
    let m = 111_320.0;
    (
        0.5 * 10f64.powi(-lat_decimals) * m,
        0.5 * 10f64.powi(-lon_decimals) * m * lat.to_radians().cos(),
    )
}

/// The road a `Location` names: the text before any bracket.
pub fn road_of(location: &str) -> String {
    location
        .split('(')
        .next()
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// Read the rows in `provinces` (two-letter codes).
pub fn read(text: &str, provinces: &[String]) -> Result<(Vec<Crossing>, Report), String> {
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    let head = fields(lines.next().ok_or("the inventory is empty")?);
    let col = |name: &str| {
        head.iter()
            .position(|h| h.split_whitespace().collect::<Vec<_>>().join(" ") == name)
            .ok_or(format!("the inventory has no \"{name}\" column"))
    };
    let (c_num, c_rr, c_prov, c_access) = (
        col("TC Number")?,
        col("Railway Company")?,
        col("Province")?,
        col("Access")?,
    );
    let (c_sub, c_loc, c_lat, c_lon) = (
        col("Subdivision")?,
        col("Location")?,
        col("Latitude")?,
        col("Longitude")?,
    );
    let (c_auth, c_prot, c_trains, c_speed, c_tracks) = (
        col("Road Authority")?,
        col("Protection")?,
        col("Trains Daily")?,
        col("Train Max Speed (mph)")?,
        col("Tracks")?,
    );
    let mut out = Vec::new();
    let mut report = Report::default();
    for line in lines.filter(|l| !l.trim().is_empty()) {
        report.rows += 1;
        let f = fields(line);
        let get = |i: usize| f.get(i).map(String::as_str).unwrap_or_default();
        if !provinces.iter().any(|p| p == get(c_prov)) {
            continue;
        }
        report.in_provinces += 1;
        let (Ok(lat), Ok(lon)) = (get(c_lat).parse::<f64>(), get(c_lon).parse::<f64>()) else {
            report.no_position += 1;
            continue;
        };
        let (ns, ew) = rounding_m(lat, decimals(get(c_lat)), decimals(get(c_lon)));
        if ns > MAX_ROUNDING_M || ew > MAX_ROUNDING_M {
            report.coarse_position += 1;
            continue;
        }
        let road = road_of(get(c_loc));
        if road.is_empty() || road == "-" {
            report.no_road += 1;
            continue;
        }
        let number = |i: usize| get(i).parse::<f64>().ok().filter(|v| *v >= 0.0);
        out.push(Crossing {
            number: get(c_num).to_string(),
            province: get(c_prov).to_string(),
            railway: get(c_rr).to_string(),
            subdivision: get(c_sub).to_string(),
            public: get(c_access) == "Public",
            lat,
            lon,
            road,
            location: get(c_loc).to_string(),
            authority: get(c_auth).to_string(),
            warning: warning_of(get(c_prot)),
            trains_daily: number(c_trains),
            max_mph: number(c_speed).filter(|v| *v > 0.0),
            tracks: number(c_tracks).map(|v| v as u32),
        });
    }
    Ok((out, report))
}

pub fn read_file(path: &Path, provinces: &[String]) -> Result<(Vec<Crossing>, Report), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    read(&text, provinces)
}

/// Is this two-letter code a Canadian province or territory?
pub fn is_canadian(code: &str) -> bool {
    matches!(
        code,
        "AB" | "BC" | "MB" | "NB" | "NL" | "NS" | "NT" | "NU" | "ON" | "PE" | "QC" | "SK" | "YT"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\u{feff}Rank,TC Number,Railway Company,Region,Province,Access,Jurisdiction,Mile,Subdivision,Spur Mile Point,Spur Name,Location,Latitude,Longitude,Road  Authority,Protection,Accidents,Fatality,Injury,Trains Daily,Vehicles Daily,Train Max Speed (mph),Road Speed (km/h),Lanes,Tracks,IsUrban
1,26531,Canadian Pacific Railway,PNR,SK,Public,F,1.0,Outlook - CP,-,-,Hwy 42 (W. Of Railway Ave),50.80506,-106.1599,SK - Department of Highways,Active - FLB,0,0,0,2,900,40,90,2,1,N
2,31297,Canadian Pacific Railway,PNR,SK,Public,F,2.0,Wynyard,-,-,Twp Rd 294 (Along Hwy 16),51.53344,-103.0954,\"Insinger No. 275 (SK)\",Passive,0,0,0,4,20,50,80,2,1,N
3,1394,Carlton Trail Railway,PNR,SK,Public,F,3.0,Carlton,-,-,10-15-49-3-,-,-,Shellbrook,Passive,0,0,0,1,5,10,80,2,1,N
4,9389,Canadian National Railway,PNR,SK,Public,F,4.0,Margo,-,-,8-9-37-19,52.163,-104.6731,St. Peter,Passive,0,0,0,3,5,25,80,2,1,N
6,4145,Canadian National Railway,PNR,SK,Public,F,6.0,Watrous,-,-,27-32-27,51.7744,-105.759,Morris,Passive,0,0,0,2,5,25,80,2,1,N
7,28674,Canadian Pacific Railway,PNR,SK,Public,F,7.0,Outlook - CP,-,-,(21-32-17),51.7744,-105.7591,Morris,Passive,0,0,0,2,5,25,80,2,1,N
5,11635,GO Transit ,ONT,ON,Public,P,15.06,\"Oakville, GO\",-,-,Lorne Park Rd,43.5314,-79.6141,Mississauga (ON),Active - FLBG,0,0,0,162,7000,95,50,2,3,N
";

    #[test]
    fn rows_are_read_with_the_road_before_any_bracket() {
        let (rows, report) = read(SAMPLE, &["SK".to_string()]).unwrap();
        assert_eq!(
            report,
            Report {
                rows: 7,
                in_provinces: 6,
                no_position: 1,
                coarse_position: 1,
                no_road: 1,
            }
        );
        // Three decimals of latitude (55 m) is too coarse; three of
        // longitude at 52 degrees north (34 m) is not.
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[2].number, "4145");
        assert_eq!(rows[0].road, "Hwy 42");
        assert_eq!(rows[0].warning, vec!["lights", "bell"]);
        assert_eq!(rows[0].trains_daily, Some(2.0));
        assert_eq!(rows[1].road, "Twp Rd 294");
        assert_eq!(rows[1].authority, "Insinger No. 275 (SK)");
        assert_eq!(rows[1].warning, vec!["crossbucks"]);
    }

    #[test]
    fn a_quoted_field_keeps_its_comma() {
        let (rows, _) = read(SAMPLE, &["ON".to_string()]).unwrap();
        assert_eq!(rows[0].subdivision, "Oakville, GO");
        assert_eq!(rows[0].warning, vec!["gates", "lights", "bell"]);
        assert_eq!(rows[0].railway, "GO Transit");
    }
}
