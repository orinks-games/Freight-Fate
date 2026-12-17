//! Ten-speed truck transmission with manual and automatic modes.
//!
//! Manual shifting follows the real sequence: press the clutch, pick the target
//! gear, release the clutch. Shifting without the clutch grinds and is refused.
//! Automatic mode shifts on RPM thresholds with a truck-like torque-interrupt delay.
//!
//! Port of `freight_fate/sim/transmission.py`.

/// Eaton-style overdrive 10-speed spread. The top range uses direct 9th and
/// overdrive 10th so the automatic does not reach top gear at city speeds.
pub const GEAR_RATIOS: [f64; 10] = [12.69, 9.29, 6.75, 4.90, 3.62, 2.59, 1.90, 1.38, 1.00, 0.74];
pub const REVERSE_RATIO: f64 = 13.9;
pub const FINAL_DRIVE: f64 = 3.55;
pub const REVERSE: i32 = -1;
pub const NEUTRAL: i32 = 0;

pub const AUTO_UPSHIFT_RPM: f64 = 1750.0;
pub const AUTO_DOWNSHIFT_RPM: f64 = 1050.0;
// Torque-interrupt length. Real AMTs are quickest in the low box -- small
// inertia steps and launch urgency -- and take the longest up top, so the
// time scales with the gear being ENGAGED (owner's ear after the Camp
// Verde-Kingman run, then tightened to modern-AMT figures 2026-07-23:
// power upshifts run 0.25 through the low box to 0.5 in 10th). Downshifts
// keep their own full-second figure: a real box has to rev-match UP into
// the lower gear, which is genuinely slower than a power upshift -- and
// that deliberateness is also what keeps a jake descent from cycling the
// retarder fast enough to break a chained truck loose (physics bench).
// DOWNSHIFT_TIME is also the conservative figure the grade-loss estimate
// uses.
/// Seconds of torque interruption, 10th-gear power-upshift ceiling.
pub const SHIFT_TIME: f64 = 0.5;
/// Through gear 4.
pub const SHIFT_TIME_LOW: f64 = 0.25;
/// Rev-matched downshifts, and the jake preselect.
pub const DOWNSHIFT_TIME: f64 = 1.0;
// Manual shifts: the player's clutch is already the torque interruption, so
// the box only charges the lever's own travel through neutral. Stacking the
// AMT interrupt on top left up to 0.6 s of dead pedal AFTER the clutch was
// out in the top gears (Josh's "manual needs tuning", measured 2026-07-23).
pub const MANUAL_LEVER_TIME: f64 = 0.25;

/// Seconds of torque interruption for a shift engaging `gear`.
pub fn shift_time_for(gear: i32) -> f64 {
    let g = gear.clamp(1, 10);
    if g <= 4 {
        return SHIFT_TIME_LOW;
    }
    SHIFT_TIME_LOW + (SHIFT_TIME - SHIFT_TIME_LOW) * (g - 4) as f64 / 6.0
}

// With the engine brake working, a real automatic pre-selects a lower range
// to put the engine where the retarder bites (high RPM) instead of upshifting
// away from it. Downshift while below the target band, but never into a gear
// that would spin the engine past the ceiling.
pub const JAKE_PRESELECT_RPM: f64 = 1700.0;
pub const JAKE_MAX_RPM: f64 = 2150.0;
/// A pre-select has to land this far under the ceiling, not on it. Landing at
/// 2149 on a twelve percent grade, the box upshifted straight back out of the
/// gear it had just found -- six, five, six, over and over, a second apart
/// (descent bench, 2026-09-24). Assumed: a few percent of the ceiling, room
/// for the speed a held truck still gains through the one-second downshift.
pub const JAKE_PRESELECT_LANDING_MARGIN_RPM: f64 = 100.0;
pub const PROGRESSIVE_UPSHIFT_RPM: [f64; 10] = [
    1450.0, 1550.0, 1650.0, 1700.0, 1750.0, 1800.0, 1800.0, 1800.0, 1800.0, 1850.0,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransmissionRange {
    #[default]
    Low,
    High,
}

impl TransmissionRange {
    /// Active range for an engaged gear: Low for reverse and 1st-5th, High for
    /// 6th-10th, and `None` for neutral (which leaves the selector where it was).
    pub fn for_gear(gear: i32) -> Option<Self> {
        if gear >= 6 {
            Some(Self::High)
        } else if gear == REVERSE || (1..=5).contains(&gear) {
            Some(Self::Low)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShiftResult {
    pub ok: bool,
    pub message: String,
    pub grind: bool,
    pub range_split: bool,
}

impl ShiftResult {
    fn refused(message: &str) -> Self {
        ShiftResult {
            ok: false,
            message: message.to_string(),
            grind: false,
            range_split: false,
        }
    }
}

/// Everything `auto_update` wants to know about the truck this frame, in
/// the order the Python keyword arguments were declared. `Default` carries
/// the Python defaults so a caller (or a test) names only what it changes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutoUpdateArgs {
    pub rpm: f64,
    pub throttle: f64,
    pub moving: bool,
    pub braking: bool,
    pub can_upshift: bool,
    pub minimum_shift_interval_s: f64,
    pub upshift_rpm: f64,
    pub start_gear: i32,
    pub upshift_steps: i32,
    pub downshift_target: Option<i32>,
    pub engine_braking: bool,
    pub downshift_rpm: f64,
    pub retarder_slipping: bool,
}

impl Default for AutoUpdateArgs {
    fn default() -> Self {
        AutoUpdateArgs {
            rpm: 0.0,
            throttle: 0.0,
            moving: false,
            braking: false,
            can_upshift: true,
            minimum_shift_interval_s: 0.0,
            upshift_rpm: AUTO_UPSHIFT_RPM,
            start_gear: 1,
            upshift_steps: 1,
            downshift_target: None,
            engine_braking: false,
            downshift_rpm: AUTO_DOWNSHIFT_RPM,
            retarder_slipping: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Transmission {
    pub automatic: bool,
    /// -1 = reverse, 0 = neutral, 1..10
    pub gear: i32,
    /// Active range of the 10-speed pneumatic range/splitter selector.
    /// Preserved across neutral so shifting through neutral between low
    /// (1st-5th) and high (6th-10th) still detects the range change.
    pub range: TransmissionRange,
    /// Most recent engaged forward gear (1..=10) before entering neutral.
    /// Cleared on reverse or stopped recovery so shifting out of neutral while
    /// rolling can step to the adjacent gear (`5 -> N -> 6`, `6 -> N -> 5`).
    pub last_forward_gear: Option<i32>,
    /// 0 engaged .. 1 fully pressed
    pub clutch: f64,
    /// Seconds of torque interruption left on the shift in progress.
    pub shift_timer: f64,
    /// Seconds since the last gear change (the automatic's comfort hold).
    pub gear_hold_timer: f64,
    /// A manual downshift with the clutch still held: the engine matches the
    /// new gear's road speed, as the automatic's shift does, until the clutch
    /// comes back out.
    pub rev_match: bool,
}

impl Default for Transmission {
    fn default() -> Self {
        Transmission {
            automatic: false,
            gear: NEUTRAL,
            range: TransmissionRange::Low,
            last_forward_gear: None,
            clutch: 0.0,
            shift_timer: 0.0,
            gear_hold_timer: 999.0,
            rev_match: false,
        }
    }
}

impl Transmission {
    pub fn num_gears(&self) -> i32 {
        GEAR_RATIOS.len() as i32
    }

    pub fn in_neutral(&self) -> bool {
        self.gear == NEUTRAL
    }

    pub fn in_reverse(&self) -> bool {
        self.gear == REVERSE
    }

    pub fn shifting(&self) -> bool {
        self.shift_timer > 0.0
    }

    /// Overall ratio engine->wheels; zero when no torque path exists.
    pub fn drive_ratio(&self) -> f64 {
        if self.in_neutral() || self.shifting() || self.clutch > 0.5 {
            return 0.0;
        }
        if self.in_reverse() {
            return -REVERSE_RATIO * FINAL_DRIVE;
        }
        GEAR_RATIOS[(self.gear - 1) as usize] * FINAL_DRIVE
    }

    pub fn ratio_for(&self, gear: i32) -> f64 {
        if gear == REVERSE {
            return -REVERSE_RATIO * FINAL_DRIVE;
        }
        if gear != 0 {
            GEAR_RATIOS[(gear - 1) as usize] * FINAL_DRIVE
        } else {
            0.0
        }
    }

    // -- manual ----------------------------------------------------------------

    /// Manual gear selection. Requires the clutch to be pressed.
    pub fn request_gear(&mut self, target: i32) -> ShiftResult {
        if self.automatic {
            return ShiftResult::refused("Transmission is in automatic mode");
        }
        if !(REVERSE <= target && target <= self.num_gears()) {
            return ShiftResult::refused(&format!("No gear {target}"));
        }
        if target == self.gear {
            return ShiftResult::refused(&format!("Already in {}", Self::gear_name(target)));
        }
        if self.clutch < 0.8 && target != NEUTRAL {
            return ShiftResult {
                ok: false,
                message: "Clutch not pressed".to_string(),
                grind: true,
                range_split: false,
            };
        }
        // Sync from the currently engaged gear so callers/tests that mutate
        // `transmission.gear` directly still report the right range split.
        let from_range = TransmissionRange::for_gear(self.gear).unwrap_or(self.range);
        let (next_range, range_split) = match TransmissionRange::for_gear(target) {
            Some(to_range) => (to_range, to_range != from_range),
            None => (from_range, false),
        };
        let from_forward = if self.gear >= 1 {
            Some(self.gear)
        } else if self.gear == NEUTRAL {
            self.last_forward_gear
        } else {
            None
        };
        self.range = next_range;
        if target >= 1 {
            self.last_forward_gear = Some(target);
        } else if target == NEUTRAL && self.gear >= 1 {
            self.last_forward_gear = Some(self.gear);
        } else if target == REVERSE || self.gear == REVERSE {
            self.last_forward_gear = None;
        }
        self.rev_match = target >= 1 && from_forward.is_some_and(|from| target < from);
        self.gear = target;
        self.shift_timer = MANUAL_LEVER_TIME;
        ShiftResult {
            ok: true,
            message: Self::gear_name(target),
            grind: false,
            range_split,
        }
    }

    pub fn shift_up(&mut self) -> ShiftResult {
        self.request_gear((self.gear + 1).min(self.num_gears()))
    }

    pub fn shift_down(&mut self) -> ShiftResult {
        self.request_gear((self.gear - 1).max(NEUTRAL))
    }

    // -- automatic ---------------------------------------------------------------

    /// Pick a gear in automatic mode. Returns the new gear when it changes.
    ///
    /// While braking the box never upshifts -- a real automatic holds the gear
    /// for engine braking instead of grabbing a taller one as you slow, which
    /// otherwise read as "geared up while stopping". With the engine brake
    /// active it goes further and pre-selects DOWN toward the retard band,
    /// because a jake in overdrive at low RPM is barely a brake at all.
    pub fn auto_update(&mut self, args: AutoUpdateArgs) -> Option<i32> {
        let AutoUpdateArgs {
            rpm,
            throttle,
            moving,
            braking,
            can_upshift,
            minimum_shift_interval_s,
            upshift_rpm,
            start_gear,
            upshift_steps,
            downshift_target,
            engine_braking,
            downshift_rpm,
            retarder_slipping,
        } = args;
        if !self.automatic || self.shifting() {
            return None;
        }
        if self.in_reverse() {
            return None;
        }
        if self.gear == NEUTRAL {
            if throttle > 0.05 {
                self.gear = start_gear.min(self.num_gears()).max(1);
                self.sync_range_to_gear();
                self.shift_timer = shift_time_for(self.gear);
                self.gear_hold_timer = 0.0;
                return Some(self.gear);
            }
            return None;
        }
        let restart_gear = start_gear.min(self.num_gears()).max(1);
        if !moving && self.gear > restart_gear {
            // Stopped (or knocked to a crawl by a collision) in a high gear:
            // a real automatic returns to its starting gear -- first when
            // grossed out, third when light -- instead of lugging until the
            // engine dies on every restart. Snapping all the way to first
            // regardless used to throw away the light rig's start gear
            // before the truck had rolled a foot.
            self.gear = restart_gear;
            self.sync_range_to_gear();
            self.shift_timer = shift_time_for(self.gear);
            self.gear_hold_timer = 0.0;
            return Some(self.gear);
        }
        // The comfort hold between shifts never delays engine protection
        // (road past the jake ceiling upshifts NOW), and never delays an
        // upshift the revs have earned under power, in any gear. Past gear
        // five the hold left the engine hanging at the crest of the pull
        // (owner report, 2026-07-23); through the low box it held each gear
        // on the 2,200 limiter for half a second, which read as an engine
        // revving with the truck not moving (Orinks, 2026-11-30, overruling
        // the July "each gear revs out, then a beat"). After an upshift the
        // rpm falls a whole ratio step, so the rev-out time is all the
        // anti-hunt spacing a power upshift needs. The hold still spaces
        // everything else: downshifts, shifts while braking or on the jake,
        // a grade hold, and light-throttle upshifts.
        let earned_upshift = throttle > 0.2 && rpm > upshift_rpm && can_upshift && !braking;
        if self.gear_hold_timer < minimum_shift_interval_s
            && !(engine_braking && rpm > JAKE_MAX_RPM)
            && !earned_upshift
        {
            return None;
        }
        // Braking or engine-braking holds the gear -- except that a real
        // automatic protects its engine: once the road spins it past the
        // ceiling, the box upshifts anyway. On a downgrade that trades
        // engine safety for a taller gear and a weaker jake, which is
        // exactly the runaway spiral a mismanaged descent earns.
        let hold_gear = (braking || engine_braking) && rpm < JAKE_MAX_RPM;
        if rpm > upshift_rpm && self.gear < self.num_gears() && !hold_gear && can_upshift {
            self.gear = self.num_gears().min(self.gear + upshift_steps.max(1));
            self.sync_range_to_gear();
            self.shift_timer = shift_time_for(self.gear);
            self.gear_hold_timer = 0.0;
            return Some(self.gear);
        }
        if engine_braking
            && moving
            && self.gear > 1
            && rpm < JAKE_PRESELECT_RPM
            && !retarder_slipping
        {
            // Never pre-select DEEPER while the drive axle is already breaking
            // loose: a lower gear multiplies the retard torque that broke it.
            // Real retarder management is traction-linked for the same reason.
            let lower = GEAR_RATIOS[(self.gear - 2) as usize];
            let current = GEAR_RATIOS[(self.gear - 1) as usize];
            if rpm * lower / current <= JAKE_MAX_RPM - JAKE_PRESELECT_LANDING_MARGIN_RPM {
                self.gear -= 1;
                self.sync_range_to_gear();
                // Downshifts stay deliberate at the full interruption: the
                // quick low-box time is a POWER-shift feel. On a jake
                // descent the box cycles preselect-down against
                // engine-protect-up, and quick downshifts doubled that
                // cycle rate -- enough extra jake-connected time to break
                // a chained truck loose on ice (physics bench regression).
                self.shift_timer = DOWNSHIFT_TIME;
                self.gear_hold_timer = 0.0;
                return Some(self.gear);
            }
        }
        if rpm < downshift_rpm && self.gear > 1 && moving && !retarder_slipping {
            // The anti-lugging downshift also respects traction while the
            // retarder works: on a low-grip descent the road spins the
            // engine, there is no stall to protect against, and the lower
            // gear would multiply the retard past what the drives can hold.
            let target = match downshift_target {
                None => self.gear - 1,
                Some(t) => t,
            };
            self.gear = (self.gear - 1).min(target).max(1);
            self.sync_range_to_gear();
            self.shift_timer = DOWNSHIFT_TIME;
            self.gear_hold_timer = 0.0;
            return Some(self.gear);
        }
        None
    }

    /// Emergency single downshift to keep an automatic out of a lugging
    /// gear while still rolling. The normal RPM-threshold downshift can be
    /// outrun by a hard deceleration during the shift delay; this forces the
    /// drop so the engine kicks down instead of stalling. No-op in manual.
    pub fn kickdown(&mut self) -> Option<i32> {
        if !self.automatic || self.gear <= 1 {
            return None;
        }
        self.gear -= 1;
        self.sync_range_to_gear();
        self.shift_timer = shift_time_for(self.gear);
        self.gear_hold_timer = 0.0;
        Some(self.gear)
    }

    pub fn update(&mut self, dt: f64) {
        self.gear_hold_timer += dt.max(0.0);
        if self.shift_timer > 0.0 {
            self.shift_timer = (self.shift_timer - dt).max(0.0);
        }
        if self.clutch <= 0.5 && self.shift_timer <= 0.0 {
            self.rev_match = false;
        }
    }

    fn sync_range_to_gear(&mut self) {
        if let Some(range) = TransmissionRange::for_gear(self.gear) {
            self.range = range;
        }
        if self.gear >= 1 {
            self.last_forward_gear = Some(self.gear);
        } else if self.gear == REVERSE {
            self.last_forward_gear = None;
        }
    }

    /// Clear a stopped recovery's drive state without a simulated shift.
    pub fn reset_to_neutral(&mut self) {
        self.rev_match = false;
        self.gear = NEUTRAL;
        self.range = TransmissionRange::Low;
        self.last_forward_gear = None;
        self.shift_timer = 0.0;
        self.gear_hold_timer = 0.0;
    }

    pub fn gear_name(gear: i32) -> String {
        if gear == REVERSE {
            return "reverse".to_string();
        }
        if gear == NEUTRAL {
            "neutral".to_string()
        } else {
            format!("gear {gear}")
        }
    }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    //! Port of `tests/test_transmission.py`.
    use super::*;
    use crate::sim::vehicle::TruckSpecs;

    fn auto(gear: i32) -> Transmission {
        Transmission {
            automatic: true,
            gear,
            ..Default::default()
        }
    }

    #[test]
    fn test_starts_in_neutral() {
        let tr = Transmission::default();
        assert!(tr.in_neutral());
        assert_eq!(tr.drive_ratio(), 0.0);
    }

    #[test]
    fn test_manual_shift_requires_clutch() {
        let mut tr = Transmission::default();
        let result = tr.request_gear(1);
        assert!(!result.ok);
        assert!(result.grind);
        tr.clutch = 1.0;
        let result = tr.request_gear(1);
        assert!(result.ok);
        assert_eq!(tr.gear, 1);
    }

    #[test]
    fn test_no_torque_path_while_clutch_pressed_or_shifting() {
        let mut tr = Transmission::default();
        tr.clutch = 1.0;
        tr.request_gear(1);
        assert_eq!(tr.drive_ratio(), 0.0); // still shifting + clutch in
        tr.update(1.0); // shift completes
        assert_eq!(tr.drive_ratio(), 0.0); // clutch still pressed
        tr.clutch = 0.0;
        assert!(tr.drive_ratio() > 0.0);
    }

    #[test]
    fn test_shift_to_neutral_never_needs_clutch() {
        let mut tr = Transmission::default();
        tr.clutch = 1.0;
        tr.request_gear(3);
        tr.update(1.0);
        tr.clutch = 0.0;
        let result = tr.request_gear(NEUTRAL);
        assert!(result.ok);
        assert!(tr.in_neutral());
    }

    #[test]
    fn test_manual_reverse_requires_clutch() {
        let mut tr = Transmission::default();
        let result = tr.request_gear(REVERSE);
        assert!(!result.ok);
        assert!(result.grind);
        tr.clutch = 1.0;
        let result = tr.request_gear(REVERSE);
        assert!(result.ok);
        assert!(tr.in_reverse());
        assert_eq!(result.message, "reverse");
        tr.update(1.0);
        tr.clutch = 0.0;
        assert!(tr.drive_ratio() < 0.0);
    }

    #[test]
    fn test_invalid_gears_rejected() {
        let mut tr = Transmission::default();
        tr.clutch = 1.0;
        assert!(!tr.request_gear(11).ok);
        assert!(!tr.request_gear(-2).ok);
    }

    #[test]
    fn test_manual_rejected_in_automatic_mode() {
        let mut tr = Transmission {
            automatic: true,
            ..Default::default()
        };
        tr.clutch = 1.0;
        assert!(!tr.request_gear(2).ok);
    }

    #[test]
    fn test_auto_upshifts_at_high_rpm() {
        // The upshift point now comes from the caller (the vehicle passes its
        // progressive per-gear schedule); at exactly the threshold the box holds,
        // one RPM over it shifts.
        let mut tr = auto(3);
        assert_eq!(
            tr.auto_update(AutoUpdateArgs {
                rpm: AUTO_UPSHIFT_RPM,
                throttle: 0.8,
                moving: true,
                upshift_rpm: AUTO_UPSHIFT_RPM,
                ..Default::default()
            }),
            None
        );
        assert_eq!(
            tr.auto_update(AutoUpdateArgs {
                rpm: AUTO_UPSHIFT_RPM + 1.0,
                throttle: 0.8,
                moving: true,
                upshift_rpm: AUTO_UPSHIFT_RPM,
                ..Default::default()
            }),
            Some(4)
        );
    }

    #[test]
    fn test_auto_downshifts_at_low_rpm() {
        let mut tr = auto(5);
        assert_eq!(
            tr.auto_update(AutoUpdateArgs {
                rpm: 900.0,
                throttle: 0.1,
                moving: true,
                ..Default::default()
            }),
            Some(4)
        );
    }

    #[test]
    fn test_auto_holds_gear_while_braking_instead_of_upshifting() {
        // High rpm would normally upshift, but braking from speed must not gear up.
        let mut tr = auto(5);
        assert_eq!(
            tr.auto_update(AutoUpdateArgs {
                rpm: 1800.0,
                throttle: 0.0,
                moving: true,
                braking: true,
                ..Default::default()
            }),
            None
        );
        // Still allowed to downshift as the brake scrubs speed and rpm falls.
        assert_eq!(
            tr.auto_update(AutoUpdateArgs {
                rpm: 900.0,
                throttle: 0.0,
                moving: true,
                braking: true,
                ..Default::default()
            }),
            Some(4)
        );
        // Without braking the same high rpm still upshifts (default unchanged).
        let mut tr = auto(5);
        assert_eq!(
            tr.auto_update(AutoUpdateArgs {
                rpm: 1800.0,
                throttle: 0.8,
                moving: true,
                ..Default::default()
            }),
            Some(6)
        );
    }

    #[test]
    fn test_engine_brake_preselects_down_and_holds_the_retard_band() {
        // Below the retard band with the jake on: drop a gear to make it bite.
        let mut tr = auto(8);
        assert_eq!(
            tr.auto_update(AutoUpdateArgs {
                rpm: 1400.0,
                throttle: 0.0,
                moving: true,
                engine_braking: true,
                ..Default::default()
            }),
            Some(7)
        );
        tr.update(2.0); // let the shift finish
                        // In the band: hold the gear even though plain RPM rules would upshift.
        assert_eq!(
            tr.auto_update(AutoUpdateArgs {
                rpm: 2000.0,
                throttle: 0.0,
                moving: true,
                engine_braking: true,
                ..Default::default()
            }),
            None
        );
        // Never preselect into a gear that would spin the engine past the ceiling.
        let mut tr = auto(7);
        let rpm = JAKE_PRESELECT_RPM - 50.0;
        assert!(rpm * GEAR_RATIOS[5] / GEAR_RATIOS[6] > JAKE_MAX_RPM);
        assert_eq!(
            tr.auto_update(AutoUpdateArgs {
                rpm,
                throttle: 0.0,
                moving: true,
                engine_braking: true,
                ..Default::default()
            }),
            None
        );
    }

    #[test]
    fn test_engine_protection_upshifts_past_the_rpm_ceiling() {
        // The road spinning the engine past the ceiling beats the jake hold:
        // a real automatic protects its engine even mid-descent.
        let mut tr = auto(7);
        assert_eq!(
            tr.auto_update(AutoUpdateArgs {
                rpm: JAKE_MAX_RPM + 10.0,
                throttle: 0.0,
                moving: true,
                engine_braking: true,
                ..Default::default()
            }),
            Some(8)
        );
        let mut tr = auto(7);
        assert_eq!(
            tr.auto_update(AutoUpdateArgs {
                rpm: JAKE_MAX_RPM + 10.0,
                throttle: 0.0,
                moving: true,
                braking: true,
                ..Default::default()
            }),
            Some(8)
        );
    }

    #[test]
    fn test_auto_engages_first_from_neutral_on_throttle() {
        let mut tr = auto(NEUTRAL);
        assert_eq!(
            tr.auto_update(AutoUpdateArgs {
                rpm: 600.0,
                throttle: 0.5,
                moving: false,
                ..Default::default()
            }),
            Some(1)
        );
    }

    #[test]
    fn test_auto_drops_to_first_when_stopped_in_high_gear() {
        // Regression: a collision can stop the truck while the box is still in a
        // high gear. The automatic must return to first instead of leaving the
        // engine to lug and stall on every restart (a soft-lock).
        let mut tr = auto(7);
        assert_eq!(
            tr.auto_update(AutoUpdateArgs {
                rpm: 400.0,
                throttle: 0.0,
                moving: false,
                ..Default::default()
            }),
            Some(1)
        );
        tr.update(1.0);
        assert_eq!(
            tr.auto_update(AutoUpdateArgs {
                rpm: 600.0,
                throttle: 0.0,
                moving: false,
                ..Default::default()
            }),
            None
        ); // stays put
    }

    #[test]
    fn test_auto_waits_for_shift_to_finish() {
        let mut tr = auto(3);
        tr.auto_update(AutoUpdateArgs {
            rpm: AUTO_UPSHIFT_RPM + 1.0,
            throttle: 0.8,
            moving: true,
            ..Default::default()
        });
        assert!(tr.shifting());
        assert_eq!(
            tr.auto_update(AutoUpdateArgs {
                rpm: 1800.0,
                throttle: 0.8,
                moving: true,
                ..Default::default()
            }),
            None
        );
        let duration = shift_time_for(tr.gear);
        tr.update(duration * 0.7);
        assert!(tr.shifting());
        tr.update(duration * 0.4);
        assert!(!tr.shifting());
    }

    #[test]
    fn test_shift_time_scales_with_gear() {
        // Real AMTs are quickest in the low box and slowest up top.
        assert_eq!(shift_time_for(1), SHIFT_TIME_LOW);
        assert_eq!(shift_time_for(4), SHIFT_TIME_LOW);
        assert!(SHIFT_TIME_LOW < shift_time_for(7) && shift_time_for(7) < SHIFT_TIME);
        assert_eq!(shift_time_for(10), SHIFT_TIME);
    }

    #[test]
    fn test_auto_respects_minimum_interval_between_shifts() {
        // Light throttle: the hold spaces upshifts the pedal has not earned.
        let mut tr = auto(2);
        let args = AutoUpdateArgs {
            rpm: 1800.0,
            throttle: 0.15,
            moving: true,
            minimum_shift_interval_s: 3.5,
            ..Default::default()
        };
        assert_eq!(tr.auto_update(args), Some(3));
        tr.update(1.0);
        assert!(!tr.shifting());
        assert_eq!(tr.auto_update(args), None);
        tr.update(2.5);
        assert_eq!(tr.auto_update(args), Some(4));
    }

    #[test]
    fn test_an_earned_power_upshift_skips_the_hold_in_the_low_box() {
        // Under power the revs past the shift point earn the gear at once, so
        // a low gear never waits on the limiter for the comfort interval.
        let mut tr = auto(2);
        let args = AutoUpdateArgs {
            rpm: 1800.0,
            throttle: 0.8,
            moving: true,
            minimum_shift_interval_s: 3.5,
            ..Default::default()
        };
        assert_eq!(tr.auto_update(args), Some(3));
        tr.update(0.5);
        assert!(!tr.shifting());
        assert_eq!(tr.auto_update(args), Some(4));
        // Braking still holds the gear through the interval.
        tr.update(0.5);
        let braking = AutoUpdateArgs {
            braking: true,
            ..args
        };
        assert_eq!(tr.auto_update(braking), None);
    }

    #[test]
    fn test_auto_does_not_shift_out_of_reverse() {
        let mut tr = auto(REVERSE);
        assert_eq!(
            tr.auto_update(AutoUpdateArgs {
                rpm: 1900.0,
                throttle: 0.5,
                moving: true,
                ..Default::default()
            }),
            None
        );
        assert!(tr.in_reverse());
    }

    fn rpm_at_speed_mph(speed_mph: f64, gear: i32) -> f64 {
        let specs = TruckSpecs::default();
        let meters_per_second = speed_mph / 2.23694;
        let wheel_rps = meters_per_second / (2.0 * std::f64::consts::PI * specs.wheel_radius_m);
        wheel_rps * 60.0 * GEAR_RATIOS[(gear - 1) as usize] * FINAL_DRIVE
    }

    #[test]
    fn test_upper_automatic_gears_are_not_reached_at_city_speed() {
        // Regression for issue #15: the previous hybrid ratio set shifted from
        // 9th into 10th in the mid-40 mph range, making the upper gears feel
        // compressed. At 46 mph, 9th should still be below the upshift threshold.
        assert!(rpm_at_speed_mph(46.0, 9) < AUTO_UPSHIFT_RPM);
        assert!(rpm_at_speed_mph(58.0, 9) >= AUTO_UPSHIFT_RPM);
    }

    #[test]
    fn test_top_gear_cruises_in_diesel_rpm_band() {
        let rpm = rpm_at_speed_mph(60.0, 10);
        assert!((1200.0..=1500.0).contains(&rpm));
    }

    #[test]
    fn test_range_split_direct_and_through_neutral() {
        let mut tr = Transmission::default();
        tr.clutch = 1.0;

        // Fresh neutral (Low) -> 1..5 stays Low.
        assert!(!tr.request_gear(1).range_split);
        assert_eq!(tr.range, TransmissionRange::Low);
        assert!(!tr.request_gear(5).range_split);
        assert_eq!(tr.range, TransmissionRange::Low);

        // Direct 5 -> 6 and 6 -> 5 cross the range split.
        assert!(tr.request_gear(6).range_split);
        assert_eq!(tr.range, TransmissionRange::High);
        assert!(tr.request_gear(5).range_split);
        assert_eq!(tr.range, TransmissionRange::Low);

        // 5 -> N -> 6: entering neutral keeps Low without splitting; engaging 6 splits.
        let to_neutral = tr.request_gear(NEUTRAL);
        assert!(to_neutral.ok);
        assert!(!to_neutral.range_split);
        assert_eq!(tr.range, TransmissionRange::Low);
        let to_sixth = tr.request_gear(6);
        assert!(to_sixth.ok);
        assert!(to_sixth.range_split);
        assert_eq!(tr.range, TransmissionRange::High);

        // 6 -> N -> 5: entering neutral keeps High without splitting; engaging 5 splits.
        let to_neutral = tr.request_gear(NEUTRAL);
        assert!(to_neutral.ok);
        assert!(!to_neutral.range_split);
        assert_eq!(tr.range, TransmissionRange::High);
        let to_fifth = tr.request_gear(5);
        assert!(to_fifth.ok);
        assert!(to_fifth.range_split);
        assert_eq!(tr.range, TransmissionRange::Low);

        // Same-range trips through neutral (5 -> N -> 5 and 6 -> N -> 6) never split.
        assert!(!tr.request_gear(NEUTRAL).range_split);
        assert!(!tr.request_gear(5).range_split);
        assert!(tr.request_gear(6).range_split);
        assert!(!tr.request_gear(NEUTRAL).range_split);
        assert!(!tr.request_gear(6).range_split);
    }

    #[test]
    fn test_range_split_preserved_after_grind_and_direct_gear_setup() {
        let mut tr = Transmission::default();
        tr.gear = 6; // direct setup without calling request_gear
        let to_neutral = tr.request_gear(NEUTRAL);
        assert!(to_neutral.ok);
        assert!(!to_neutral.range_split);
        assert_eq!(tr.range, TransmissionRange::High);

        // Grinding without clutch leaves range High so the valid shift still splits.
        let grind = tr.request_gear(5);
        assert!(!grind.ok);
        assert!(grind.grind);
        assert!(!grind.range_split);
        assert_eq!(tr.range, TransmissionRange::High);

        tr.clutch = 1.0;
        let to_fifth = tr.request_gear(5);
        assert!(to_fifth.ok);
        assert!(to_fifth.range_split);
        assert_eq!(tr.range, TransmissionRange::Low);
    }

    #[test]
    fn test_last_forward_gear_tracks_through_neutral_and_clears_on_reverse_or_reset() {
        let mut tr = Transmission::default();
        assert_eq!(tr.last_forward_gear, None);

        tr.clutch = 1.0;
        assert!(tr.request_gear(5).ok);
        assert_eq!(tr.last_forward_gear, Some(5));

        // Dropping into neutral preserves the forward gear we came from.
        assert!(tr.request_gear(NEUTRAL).ok);
        assert_eq!(tr.last_forward_gear, Some(5));

        // A failed grind from neutral keeps last_forward_gear intact.
        tr.clutch = 0.0;
        assert!(tr.request_gear(6).grind);
        assert_eq!(tr.last_forward_gear, Some(5));

        // Reverse and reset clear last_forward_gear.
        tr.clutch = 1.0;
        assert!(tr.request_gear(REVERSE).ok);
        assert_eq!(tr.last_forward_gear, None);
        assert!(tr.request_gear(NEUTRAL).ok);
        assert_eq!(tr.last_forward_gear, None);

        assert!(tr.request_gear(6).ok);
        assert_eq!(tr.last_forward_gear, Some(6));
        tr.reset_to_neutral();
        assert_eq!(tr.last_forward_gear, None);
    }

    #[test]
    fn test_rev_match_on_downshift_through_neutral() {
        let mut tr = Transmission::default();
        tr.clutch = 1.0;

        // Fresh neutral -> 1st is not a downshift.
        assert!(tr.request_gear(1).ok);
        assert!(!tr.rev_match);

        // 5 -> N -> 6 is an upshift, not a downshift.
        assert!(tr.request_gear(5).ok);
        assert!(tr.request_gear(NEUTRAL).ok);
        assert!(!tr.rev_match);
        assert!(tr.request_gear(6).ok);
        assert!(!tr.rev_match);

        // 6 -> N -> 5 is a downshift and arms rev matching.
        assert!(tr.request_gear(NEUTRAL).ok);
        assert!(!tr.rev_match);
        assert!(tr.request_gear(5).ok);
        assert!(tr.rev_match);
    }
}
