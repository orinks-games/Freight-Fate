//! Wiper audio runs on wall time. Finish a round trip before starting another,
//! even when the driver changes speed halfway across the windshield.

use super::{WiperPass, Wipers, WIPER_HIGH_INTERVAL_S, WIPER_LOW_INTERVAL_S};

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct WiperMotion {
    remaining_s: f64,
    delay_s: f64,
    alternate: bool,
}

impl WiperMotion {
    pub(super) fn change_speed(&mut self) {
        // Cancel the intermittent wait, but leave a moving blade alone.
        self.delay_s = 0.0;
    }

    pub(super) fn start_cycle(&mut self, dt: f64, mode: Wipers, speed: f64, powered: bool) -> bool {
        self.remaining_s = (self.remaining_s - dt).max(0.0);
        self.delay_s = (self.delay_s - dt).max(0.0);
        if !powered || mode == Wipers::Off {
            self.delay_s = 0.0;
            return false;
        }
        if self.remaining_s > 1e-9 || self.delay_s > 1e-9 {
            return false;
        }
        self.remaining_s = if mode == Wipers::High {
            WIPER_HIGH_INTERVAL_S
        } else {
            WIPER_LOW_INTERVAL_S
        };
        if mode == Wipers::Intermittent {
            self.delay_s = mode.pass_interval_s(speed).unwrap_or_default();
        }
        self.alternate = !self.alternate;
        true
    }
}

impl super::Windshield {
    /// The whole outward and return sweep, rendered from the driver's seat.
    /// Intermittent uses the low-speed motor with a pause after parking.
    pub fn wiper_cycle_key(&self, pass: WiperPass) -> &'static str {
        let pair = match (pass, self.wipers == Wipers::High) {
            (WiperPass::WetSwipe, false) => ["cab/wiper_swipe_low_a", "cab/wiper_swipe_low_b"],
            (WiperPass::WetSwipe, true) => ["cab/wiper_swipe_high_a", "cab/wiper_swipe_high_b"],
            (WiperPass::DrySqueak, false) => ["cab/wiper_squeak_low_a", "cab/wiper_squeak_low_b"],
            (WiperPass::DrySqueak, true) => ["cab/wiper_squeak_high_a", "cab/wiper_squeak_high_b"],
        };
        pair[usize::from(!self.motion.alternate)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wiper_speed_change_finishes_the_return_but_skips_the_intermittent_delay() {
        let mut m = WiperMotion::default();
        assert!(m.start_cycle(0.01, Wipers::Intermittent, 0.0, true));
        m.change_speed();
        assert!(!m.start_cycle(0.6, Wipers::High, 0.0, true));
        assert!(m.start_cycle(0.8, Wipers::High, 0.0, true));
        assert!(!m.start_cycle(0.74, Wipers::High, 0.0, true));
        assert!(m.start_cycle(0.01, Wipers::High, 0.0, true));
    }

    #[test]
    fn wiper_restart_during_a_sweep_does_not_stack_two_motors() {
        let mut m = WiperMotion::default();
        assert!(m.start_cycle(0.01, Wipers::Low, 0.0, true));
        assert!(!m.start_cycle(0.2, Wipers::Off, 0.0, true));
        assert!(!m.start_cycle(0.4, Wipers::High, 0.0, true));
        assert!(m.start_cycle(0.8, Wipers::High, 0.0, true));
        assert!(!m.start_cycle(1.0, Wipers::High, 0.0, false));
        assert!(m.start_cycle(0.01, Wipers::High, 0.0, true));
    }

    #[test]
    fn wiper_intermittent_pause_counts_from_the_start_of_the_sweep() {
        let mut m = WiperMotion::default();
        assert!(m.start_cycle(0.01, Wipers::Intermittent, 0.0, true));
        assert!(!m.start_cycle(4.49, Wipers::Intermittent, 0.0, true));
        assert!(m.start_cycle(0.01, Wipers::Intermittent, 30.0, true));
        assert!(m.start_cycle(2.6, Wipers::Intermittent, 30.0, true));
    }
}
