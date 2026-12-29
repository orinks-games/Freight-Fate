/// The mix the game sends to this device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListeningMode {
    #[default]
    Headphones,
    Speakers,
    Mono,
}

impl ListeningMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Headphones => "headphones",
            Self::Speakers => "speakers",
            Self::Mono => "mono",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Headphones => "Headphones",
            Self::Speakers => "Speakers",
            Self::Mono => "Mono",
        }
    }

    pub fn from_tag(tag: &str) -> Self {
        let tag = tag.trim();
        if tag.eq_ignore_ascii_case("speakers") {
            Self::Speakers
        } else if tag.eq_ignore_ascii_case("mono") {
            Self::Mono
        } else {
            Self::Headphones
        }
    }

    pub const fn next(self, direction: i64) -> Self {
        match (self, direction < 0) {
            (Self::Headphones, true) => Self::Mono,
            (Self::Headphones, false) => Self::Speakers,
            (Self::Speakers, true) => Self::Headphones,
            (Self::Speakers, false) => Self::Mono,
            (Self::Mono, true) => Self::Speakers,
            (Self::Mono, false) => Self::Headphones,
        }
    }
}
