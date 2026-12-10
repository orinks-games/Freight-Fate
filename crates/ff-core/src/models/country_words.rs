//! Which country's words a line uses: the one place that chooses.
//!
//! A career based in Canada hears Canadian words for its licence, its
//! training and the port pass. Police words follow the country the truck is
//! in, so a Canadian driver in Montana meets a trooper and a US driver in
//! Alberta does not. Only the words change: rules, waits and prices are the
//! same on both sides.
//!
//! Two axes, one function each:
//!
//! - [`CountryWords::home`]: licence, training and port words, from the
//!   career's base country and its home city's province.
//! - [`CountryWords::road`]: police words, from the country the truck is in.
//!
//! Every call site asks this enum. None compares a country string itself.
//! US lines stay whole sentences, byte for byte; each Canadian line is a
//! whole sentence of its own with its own translation entry.

/// The words a line is spoken in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CountryWords {
    /// United States words: CDL, endorsements, TWIC, trooper.
    #[default]
    Us,
    /// Canadian words with the Class 1 licence.
    Canada,
    /// Canadian words with Ontario's AZ licence. Home axis only.
    CanadaOntario,
}

impl CountryWords {
    /// The home axis: a career's base country (`"US"` or `"CA"`, as
    /// `Profile::base_country` answers) and its home city key
    /// (`"toronto_on_ca"`), whose province picks Ontario's licence name.
    pub fn home(base_country: &str, home_city_key: &str) -> Self {
        if !base_country.eq_ignore_ascii_case("CA") {
            return Self::Us;
        }
        if province_of_city_key(home_city_key).eq_ignore_ascii_case("on") {
            Self::CanadaOntario
        } else {
            Self::Canada
        }
    }

    /// The road axis: the two-letter country the truck is in
    /// (`Trip::country_at`). Empty, or anything else, is the US.
    pub fn road(truck_country: &str) -> Self {
        if truck_country.eq_ignore_ascii_case("CA") {
            Self::Canada
        } else {
            Self::Us
        }
    }

    /// Whether the line is a Canadian one.
    pub fn is_canadian(self) -> bool {
        !matches!(self, Self::Us)
    }

    /// The licence's spoken name for a Canadian line's `{licence}` slot.
    /// `None` for US words: a US line names the CDL in its own text.
    pub fn licence(self) -> Option<&'static str> {
        match self {
            Self::Us => None,
            Self::Canada => Some(CLASS_1_LICENCE),
            Self::CanadaOntario => Some(AZ_LICENCE),
        }
    }

    /// The stable name `status` reports.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Us => "us",
            Self::Canada => "canada",
            Self::CanadaOntario => "canada_ontario",
        }
    }

    /// The inverse of [`CountryWords::as_str`], for a scenario.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "us" => Some(Self::Us),
            "canada" => Some(Self::Canada),
            "canada_ontario" => Some(Self::CanadaOntario),
            _ => None,
        }
    }
}

/// The licence name for a Canadian career outside Ontario.
// Translators: "Class 1 licence" and "AZ licence" fill the same slot in the
// same sentences, so both must take the same gender and article.
pub const CLASS_1_LICENCE: &str = "Class 1 licence";
/// The licence name for a career based in Ontario.
pub const AZ_LICENCE: &str = "AZ licence";

/// The province or state code in a city key, `"on"` for `"toronto_on_ca"`;
/// empty when the key has no such part.
fn province_of_city_key(key: &str) -> &str {
    let mut parts = key.rsplit('_');
    let _country = parts.next();
    parts.next().unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_axis_table() {
        let cases = [
            ("US", "chicago_il_us", CountryWords::Us),
            ("US", "fairbanks_ak_us", CountryWords::Us),
            ("US", "", CountryWords::Us),
            ("CA", "toronto_on_ca", CountryWords::CanadaOntario),
            ("CA", "thunder_bay_on_ca", CountryWords::CanadaOntario),
            ("CA", "calgary_ab_ca", CountryWords::Canada),
            ("CA", "montreal_qc_ca", CountryWords::Canada),
            ("CA", "whitehorse_yt_ca", CountryWords::Canada),
            ("CA", "", CountryWords::Canada),
            // A US base with an Ontario home is still a US career.
            ("US", "toronto_on_ca", CountryWords::Us),
        ];
        for (base, home, want) in cases {
            assert_eq!(CountryWords::home(base, home), want, "{base} {home}");
        }
    }

    #[test]
    fn road_axis_table() {
        let cases = [
            ("US", CountryWords::Us),
            ("CA", CountryWords::Canada),
            ("ca", CountryWords::Canada),
            ("", CountryWords::Us),
        ];
        for (country, want) in cases {
            assert_eq!(CountryWords::road(country), want, "{country:?}");
        }
    }

    #[test]
    fn licence_names() {
        assert_eq!(CountryWords::Us.licence(), None);
        assert_eq!(CountryWords::Canada.licence(), Some("Class 1 licence"));
        assert_eq!(CountryWords::CanadaOntario.licence(), Some("AZ licence"));
    }

    #[test]
    fn status_names_round_trip() {
        for words in [
            CountryWords::Us,
            CountryWords::Canada,
            CountryWords::CanadaOntario,
        ] {
            assert_eq!(CountryWords::parse(words.as_str()), Some(words));
        }
    }
}
