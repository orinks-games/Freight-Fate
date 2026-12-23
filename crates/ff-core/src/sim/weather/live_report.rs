//! What the live report measured beyond the sky, its age and where its
//! checks stand, read through the weather system for the tracked point.

use super::{WeatherKind, WeatherSystem};
use crate::sim::weather_report::ObservationDetails;

impl WeatherSystem {
    /// What the live report measured as of the last poll, while the sky is
    /// live; for readouts that cannot poll the provider.
    pub fn live_report(&self) -> Option<&ObservationDetails> {
        self.live.then_some(self.live_report.as_ref()).flatten()
    }

    /// What else the live report for the tracked point measured, while the
    /// sky is live (not last-known or simulated).
    pub fn live_details(&mut self) -> Option<ObservationDetails> {
        if self.source_status() != "live" {
            return None;
        }
        let city = self.city.as_deref()?;
        let provider = self.provider.as_deref_mut()?;
        provider.get_details(city)
    }

    /// The live report's sustained wind in km/h, while the sky is live.
    pub fn live_wind_kmh(&mut self) -> Option<f64> {
        if self.source_status() != "live" {
            return None;
        }
        let city = self.city.as_deref()?;
        let provider = self.provider.as_deref_mut()?;
        provider.get_wind_kmh(city)
    }

    /// The condition the live report observed, before any driving
    /// adjustment.
    pub fn live_observed_kind(&self) -> Option<WeatherKind> {
        self.live_raw
    }

    /// A standalone age sentence for the current station observation.
    ///
    /// At a place whose first check has not answered, the sky is the
    /// last-known reading from the place before, and so is the age: the
    /// held observation's own, still counting.
    pub fn observation_age_text(&mut self) -> Option<String> {
        let city = self.city.clone()?;
        let held = self.held_city.clone().filter(|_| !self.live);
        let provider = self.provider.as_deref_mut()?;
        let age_s = provider
            .observation_age_s(&city)
            .or_else(|| held.and_then(|held| provider.observation_age_s(&held)))?;
        let minutes = ((age_s / 60.0).floor() as i64).max(0);
        if minutes < 1 {
            return Some("The report is less than a minute old".to_string());
        }
        let unit = if minutes == 1 { "minute" } else { "minutes" };
        Some(format!("The report is {minutes} {unit} old"))
    }

    /// Where the live weather checks for the tracked location stood at the
    /// last poll, for the agent server ("none" with no provider, or one
    /// that keeps no such state).
    pub fn live_check_key(&self) -> &'static str {
        self.check_key
    }
}
