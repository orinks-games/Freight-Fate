//! Explicit state machine for a driver's optional personal destination
//! request ("Work me toward a city").

use serde_json::{json, Value};

/// Lifecycle state of an active personal destination goal.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum DestinationGoalState {
    #[default]
    None,
    WorkingToward {
        city: String,
    },
    Arrived {
        city: String,
    },
}

/// Inputs that transition [`DestinationGoalState`].
///
/// City fields carry resolved world city keys when stored in play; blank
/// values clear or leave the goal unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DestinationGoalEvent {
    SetGoal { city: String, current_city: String },
    ArrivedInCity { city: String },
    Departed,
    TimeOffFinished,
    Clear,
}

impl DestinationGoalState {
    /// Pure transition table for every `(DestinationGoalState, DestinationGoalEvent)` pair.
    pub fn next(self, event: DestinationGoalEvent) -> Self {
        match (self, event) {
            (_, DestinationGoalEvent::Clear) => Self::None,
            (_, DestinationGoalEvent::SetGoal { city, current_city }) => {
                let city = city.trim().to_string();
                if city.is_empty() {
                    Self::None
                } else if city == current_city.trim() {
                    Self::Arrived { city }
                } else {
                    Self::WorkingToward { city }
                }
            }
            (Self::None, DestinationGoalEvent::ArrivedInCity { .. }) => Self::None,
            (
                Self::WorkingToward { city: target },
                DestinationGoalEvent::ArrivedInCity { city },
            ) => {
                if city == target {
                    Self::Arrived { city: target }
                } else {
                    Self::WorkingToward { city: target }
                }
            }
            (Self::Arrived { city: target }, DestinationGoalEvent::ArrivedInCity { city }) => {
                if city == target {
                    Self::Arrived { city: target }
                } else {
                    Self::None
                }
            }
            (Self::None, DestinationGoalEvent::Departed) => Self::None,
            (Self::WorkingToward { city }, DestinationGoalEvent::Departed) => {
                Self::WorkingToward { city }
            }
            (Self::Arrived { .. }, DestinationGoalEvent::Departed) => Self::None,
            (Self::None, DestinationGoalEvent::TimeOffFinished) => Self::None,
            (Self::WorkingToward { city }, DestinationGoalEvent::TimeOffFinished) => {
                Self::WorkingToward { city }
            }
            (Self::Arrived { .. }, DestinationGoalEvent::TimeOffFinished) => Self::None,
        }
    }

    pub const fn kind_key(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::WorkingToward { .. } => "working_toward",
            Self::Arrived { .. } => "arrived",
        }
    }

    pub fn city(&self) -> Option<&str> {
        match self {
            Self::None => None,
            Self::WorkingToward { city } | Self::Arrived { city } => Some(city.as_str()),
        }
    }

    pub fn working_toward_city(&self) -> Option<&str> {
        match self {
            Self::WorkingToward { city } => Some(city.as_str()),
            _ => None,
        }
    }

    pub fn arrived_city(&self) -> Option<&str> {
        match self {
            Self::Arrived { city } => Some(city.as_str()),
            _ => None,
        }
    }

    /// Canonical value reported on the agent server's `HOURS:` line.
    pub fn status_value(&self) -> String {
        match self {
            Self::None => "none".to_string(),
            Self::WorkingToward { city } => format!("working_toward:{city}"),
            Self::Arrived { city } => format!("arrived:{city}"),
        }
    }

    /// Serialize into JSON when active (`None` omits the key to keep default saves unchanged).
    pub fn to_json(&self) -> Option<Value> {
        match self {
            Self::None => None,
            Self::WorkingToward { city } => Some(json!({"state": "working_toward", "city": city})),
            Self::Arrived { city } => Some(json!({"state": "arrived", "city": city})),
        }
    }

    /// Tolerant deserialize from JSON; invalid or blank records fall back to `None`.
    pub fn from_json(value: Option<&Value>) -> Self {
        let Some(obj) = value.and_then(Value::as_object) else {
            return Self::None;
        };
        let state = obj.get("state").and_then(Value::as_str).unwrap_or("");
        let city = obj
            .get("city")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        match (state, city) {
            ("working_toward", Some(city)) => Self::WorkingToward {
                city: city.to_string(),
            },
            ("arrived", Some(city)) => Self::Arrived {
                city: city.to_string(),
            },
            _ => Self::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phx() -> String {
        "phoenix_az_us".to_string()
    }

    fn den() -> String {
        "denver_co_us".to_string()
    }

    #[test]
    fn exhaustive_transition_table() {
        use DestinationGoalEvent as E;
        use DestinationGoalState as S;

        let table = [
            // From None
            (
                S::None,
                E::SetGoal {
                    city: phx(),
                    current_city: den(),
                },
                S::WorkingToward { city: phx() },
            ),
            (
                S::None,
                E::SetGoal {
                    city: phx(),
                    current_city: phx(),
                },
                S::Arrived { city: phx() },
            ),
            (
                S::None,
                E::SetGoal {
                    city: "  ".to_string(),
                    current_city: den(),
                },
                S::None,
            ),
            (S::None, E::ArrivedInCity { city: phx() }, S::None),
            (S::None, E::Departed, S::None),
            (S::None, E::TimeOffFinished, S::None),
            (S::None, E::Clear, S::None),
            // From WorkingToward { city: phx }
            (
                S::WorkingToward { city: phx() },
                E::SetGoal {
                    city: den(),
                    current_city: "chicago_il_us".to_string(),
                },
                S::WorkingToward { city: den() },
            ),
            (
                S::WorkingToward { city: phx() },
                E::SetGoal {
                    city: den(),
                    current_city: den(),
                },
                S::Arrived { city: den() },
            ),
            (
                S::WorkingToward { city: phx() },
                E::SetGoal {
                    city: String::new(),
                    current_city: den(),
                },
                S::None,
            ),
            (
                S::WorkingToward { city: phx() },
                E::ArrivedInCity { city: phx() },
                S::Arrived { city: phx() },
            ),
            (
                S::WorkingToward { city: phx() },
                E::ArrivedInCity { city: den() },
                S::WorkingToward { city: phx() },
            ),
            (
                S::WorkingToward { city: phx() },
                E::Departed,
                S::WorkingToward { city: phx() },
            ),
            (
                S::WorkingToward { city: phx() },
                E::TimeOffFinished,
                S::WorkingToward { city: phx() },
            ),
            (S::WorkingToward { city: phx() }, E::Clear, S::None),
            // From Arrived { city: phx }
            (
                S::Arrived { city: phx() },
                E::SetGoal {
                    city: den(),
                    current_city: phx(),
                },
                S::WorkingToward { city: den() },
            ),
            (
                S::Arrived { city: phx() },
                E::SetGoal {
                    city: phx(),
                    current_city: phx(),
                },
                S::Arrived { city: phx() },
            ),
            (
                S::Arrived { city: phx() },
                E::SetGoal {
                    city: String::new(),
                    current_city: phx(),
                },
                S::None,
            ),
            (
                S::Arrived { city: phx() },
                E::ArrivedInCity { city: phx() },
                S::Arrived { city: phx() },
            ),
            (
                S::Arrived { city: phx() },
                E::ArrivedInCity { city: den() },
                S::None,
            ),
            (S::Arrived { city: phx() }, E::Departed, S::None),
            (S::Arrived { city: phx() }, E::TimeOffFinished, S::None),
            (S::Arrived { city: phx() }, E::Clear, S::None),
        ];

        assert_eq!(table.len(), 23);
        for (start, event, want) in table {
            let got = start.clone().next(event.clone());
            assert_eq!(got, want, "{start:?} + {event:?}");
        }
    }

    #[test]
    fn json_and_status_helpers_round_trip() {
        assert_eq!(DestinationGoalState::None.kind_key(), "none");
        assert_eq!(DestinationGoalState::None.status_value(), "none");
        assert_eq!(DestinationGoalState::None.to_json(), None);
        assert_eq!(DestinationGoalState::None.city(), None);
        assert_eq!(
            DestinationGoalState::from_json(None),
            DestinationGoalState::None
        );
        assert_eq!(
            DestinationGoalState::from_json(Some(&json!({"state": "working_toward", "city": ""}))),
            DestinationGoalState::None
        );

        let working = DestinationGoalState::WorkingToward { city: phx() };
        assert_eq!(working.kind_key(), "working_toward");
        assert_eq!(working.working_toward_city(), Some("phoenix_az_us"));
        assert_eq!(working.arrived_city(), None);
        assert_eq!(working.status_value(), "working_toward:phoenix_az_us");
        let encoded = working.to_json();
        assert_eq!(DestinationGoalState::from_json(encoded.as_ref()), working);

        let arrived = DestinationGoalState::Arrived { city: phx() };
        assert_eq!(arrived.kind_key(), "arrived");
        assert_eq!(arrived.working_toward_city(), None);
        assert_eq!(arrived.arrived_city(), Some("phoenix_az_us"));
        assert_eq!(arrived.status_value(), "arrived:phoenix_az_us");
        let encoded = arrived.to_json();
        assert_eq!(DestinationGoalState::from_json(encoded.as_ref()), arrived);
    }
}
