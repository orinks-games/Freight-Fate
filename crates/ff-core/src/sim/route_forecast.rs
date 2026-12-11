//! The simulated forecast the route screen speaks at the shipper.
//!
//! One part per state, province or territory the route runs through, in
//! route order, the origin's included: "Alaska and Yukon: snow. British
//! Columbia: cloudy." No freight region is named (director ruling,
//! 2026-12-11, brief 7): every northern city sits in one region, so a
//! region name read the Alcan as "pacific northwest".
//!
//! Neighbours with the same weather share one part. Two names join with
//! "and"; three or more name the first and the last ("Washington to
//! Montana: clear"). At most [`MAX_PARTS`] parts are spoken: past that the
//! first, the last and the two longest by route miles in between are kept,
//! in route order.

/// The most parts one forecast speaks.
pub const MAX_PARTS: usize = 4;

/// One run of a route inside one state, province or territory.
#[derive(Debug, Clone, PartialEq)]
pub struct StateStretch {
    /// The place's full spoken name ("British Columbia").
    pub name: String,
    /// Route miles in it.
    pub miles: f64,
    /// The weather drawn for it ("light snow").
    pub weather: String,
}

struct Part {
    names: Vec<String>,
    miles: f64,
    weather: String,
}

impl Part {
    fn spoken(&self) -> String {
        let place = match self.names.as_slice() {
            [] => String::new(),
            [one] => one.clone(),
            [first, second] => format!("{first} and {second}"),
            [first, .., last] => format!("{first} to {last}"),
        };
        format!("{place}: {}", self.weather)
    }
}

/// The spoken parts for `stretches`, already in route order.
pub fn forecast_parts(stretches: &[StateStretch]) -> Vec<String> {
    let mut parts: Vec<Part> = Vec::new();
    for stretch in stretches {
        match parts.last_mut() {
            Some(last) if last.weather == stretch.weather => {
                if last.names.last() != Some(&stretch.name) {
                    last.names.push(stretch.name.clone());
                }
                last.miles += stretch.miles;
            }
            _ => parts.push(Part {
                names: vec![stretch.name.clone()],
                miles: stretch.miles,
                weather: stretch.weather.clone(),
            }),
        }
    }
    if parts.len() > MAX_PARTS {
        let last = parts.len() - 1;
        let mut middle: Vec<usize> = (1..last).collect();
        // Longest first; an equal length keeps the earlier one.
        middle.sort_by(|a, b| parts[*b].miles.total_cmp(&parts[*a].miles).then(a.cmp(b)));
        let mut keep: Vec<usize> = middle.into_iter().take(MAX_PARTS - 2).collect();
        keep.push(0);
        keep.push(last);
        parts = parts
            .into_iter()
            .enumerate()
            .filter(|(i, _)| keep.contains(i))
            .map(|(_, part)| part)
            .collect();
    }
    parts.iter().map(Part::spoken).collect()
}

/// The whole line: "Forecast along the route. Alaska: snow."
pub fn forecast_line(stretches: &[StateStretch]) -> String {
    format!(
        "Forecast along the route. {}.",
        forecast_parts(stretches).join(". ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(name: &str, miles: f64, weather: &str) -> StateStretch {
        StateStretch {
            name: name.to_string(),
            miles,
            weather: weather.to_string(),
        }
    }

    #[test]
    fn neighbours_with_the_same_weather_share_a_part() {
        let line = forecast_line(&[
            s("Alaska", 300.0, "snow"),
            s("Yukon", 400.0, "snow"),
            s("British Columbia", 600.0, "cloudy"),
            s("Washington", 100.0, "rain"),
        ]);
        assert_eq!(
            line,
            "Forecast along the route. Alaska and Yukon: snow. British Columbia: cloudy. Washington: rain."
        );
    }

    #[test]
    fn a_one_state_route_says_one_part() {
        assert_eq!(
            forecast_line(&[s("Ohio", 120.0, "clear")]),
            "Forecast along the route. Ohio: clear."
        );
    }

    #[test]
    fn three_neighbours_name_the_first_and_the_last() {
        assert_eq!(
            forecast_line(&[
                s("Washington", 300.0, "clear"),
                s("Idaho", 80.0, "clear"),
                s("Montana", 500.0, "clear"),
            ]),
            "Forecast along the route. Washington to Montana: clear."
        );
    }

    #[test]
    fn more_than_four_parts_keep_the_ends_and_the_two_longest() {
        let line = forecast_line(&[
            s("Washington", 280.0, "rain"),
            s("Idaho", 70.0, "clear"),
            s("Montana", 550.0, "snow"),
            s("North Dakota", 350.0, "cloudy"),
            s("Minnesota", 420.0, "fog"),
            s("Wisconsin", 200.0, "clear"),
        ]);
        assert_eq!(
            line,
            "Forecast along the route. Washington: rain. Montana: snow. Minnesota: fog. Wisconsin: clear."
        );
    }

    #[test]
    fn a_state_seen_twice_in_one_part_is_named_once() {
        assert_eq!(
            forecast_line(&[
                s("Washington", 100.0, "rain"),
                s("Washington", 50.0, "rain"),
            ]),
            "Forecast along the route. Washington: rain."
        );
    }
}
