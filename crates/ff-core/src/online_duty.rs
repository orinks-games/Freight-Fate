//! Whether the player is on duty on the public drivers list, and what the
//! list should say about them.
//!
//! The rule, as a player would say it: you are on duty from the moment you
//! start a drive until you quit to the main menu, close the game, or nothing
//! happens for half an hour. Pausing, loading at a pickup and standing at the
//! terminal between loads do not take you off.
//!
//! The screens report one of four kinds each frame ([`Report`]); the truck
//! covering ground, or the drive's own line changing, is a sign of life; the
//! app reaching the background and the service closing are events of their
//! own; and the clock moves the rest. [`OnlineDuty::next`] answers each with
//! the new state and what the site should hear ([`Tell`]). Nothing else moves
//! the state. Getting the listing to the server (the change throttle, the
//! heartbeat, the retry after a failed post) is the presence service's job,
//! driven by [`OnlineDuty::listing`]; the machine runs whether or not online
//! presence is switched on, so the agent sandbox still has a state to report.

/// A signed-off driver stays listed this long after the screens stop
/// reporting, so a two-second detour through a screen with nothing to say
/// does not bounce them off the list and back on.
pub const OFF_DUTY_GRACE_S: f64 = 20.0;

/// Half an hour without a sign of life (the truck covering ground, or the
/// drive's line changing), half an hour paused, or half an hour at the
/// terminal takes a driver off the list. The server hides rows on the same
/// clock (PRESENCE_IDLE_MS in orinks-net's freightFate.ts).
pub const IDLE_SIGNOFF_S: f64 = 30.0 * 60.0;

/// A pause menu open for less than this tells the site nothing: the driver
/// stays listed with the drive's own line. Past it they show as paused.
pub const PAUSE_HOLD_S: f64 = 60.0;

/// What the screens report, read down the state stack to the first screen
/// with something to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Report {
    /// Driving, pulled over, resting at a stop, delivering, loading at a
    /// pickup, the driving school.
    Hauling,
    /// The pause menu over any of them.
    PauseMenu,
    /// The terminal, and every screen opened over it.
    Terminal,
    /// The main menu and everything outside a career.
    Nothing,
}

/// Where the player stands on the list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DutyState {
    /// Not on duty.
    #[default]
    Off,
    /// On a job: driving, stopped, resting, at a dock.
    On,
    /// The pause menu open for less than [`PAUSE_HOLD_S`]: still listed with
    /// the drive's line, still beating.
    PauseHeld,
    /// Paused for the hold or longer, or the app left the foreground:
    /// listed as paused, with no beats.
    Paused,
    /// Between loads, after a drive this session.
    AtTerminal,
    /// A listed driver reached a screen that reports nothing; still listed,
    /// unchanged, for [`OFF_DUTY_GRACE_S`].
    Leaving,
    /// Still in the career, but nothing has happened for [`IDLE_SIGNOFF_S`].
    Away,
}

impl DutyState {
    /// The name the agent server's `status` reports.
    pub fn key(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::On => "on",
            Self::PauseHeld => "pause_held",
            Self::Paused => "paused",
            Self::AtTerminal => "at_terminal",
            Self::Leaving => "leaving",
            Self::Away => "away",
        }
    }

    /// Whether the list shows the driver in this state.
    pub fn listed(self) -> bool {
        !matches!(self, Self::Off | Self::Away)
    }
}

/// Something that can move the duty state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DutyEvent {
    /// This frame's report. `line_changed` is set on a hauling report whose
    /// drive text (the radio clause aside) differs from the last hauling
    /// line, which is a sign of life of its own.
    Report { report: Report, line_changed: bool },
    /// The truck covered ground since the last report.
    SignOfLife,
    /// The app reached the background (a phone call, the home screen).
    Background,
    /// Online presence switched off, or the game closing.
    Close,
    /// Only time has passed.
    Tick,
}

/// What the site should hear about a transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tell {
    Nothing,
    /// Post the new listing, through the change throttle.
    List,
    /// Post the new listing now, skipping the change throttle.
    ListNow,
    /// Leave the list.
    SignOff,
}

/// What the list line says, by where it comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listing {
    /// Not on the list.
    None,
    /// The last hauling screen's own line.
    Hauling,
    /// Paused, with the drive's detail.
    Paused,
    /// "At the terminal", with the terminal's detail.
    Terminal,
}

/// The windows the machine keeps, in seconds. The service passes its own
/// (tests shorten them); [`Default`] is the shipped set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DutyTimes {
    pub grace_s: f64,
    pub idle_s: f64,
    pub hold_s: f64,
}

impl Default for DutyTimes {
    fn default() -> Self {
        Self {
            grace_s: OFF_DUTY_GRACE_S,
            idle_s: IDLE_SIGNOFF_S,
            hold_s: PAUSE_HOLD_S,
        }
    }
}

/// The duty state and its clocks, as times on the service's clock.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OnlineDuty {
    pub state: DutyState,
    /// The last sign of life (the quiet clock).
    pub life_t: f64,
    /// When the pause menu opened (PauseHeld and Paused).
    pub pause_t: f64,
    /// When the driver reached the terminal (AtTerminal).
    pub terminal_t: f64,
    /// When the screens stopped reporting (Leaving).
    pub leaving_t: f64,
    /// The listed state Leaving left, which a report inside the grace goes
    /// on from.
    pub leaving_from: DutyState,
}

impl OnlineDuty {
    /// The state after `event` at `now`, and what the site should hear.
    ///
    /// The clock is read first on every event, so a report that arrives
    /// after a window ran out is judged against the state the window left.
    pub fn next(self, event: DutyEvent, now: f64, times: DutyTimes) -> (Self, Tell) {
        let (after_clock, clock_tell) = self.run_clock(now, times);
        if event == DutyEvent::Tick {
            return (after_clock, clock_tell);
        }
        let (next, tell) = after_clock.on_event(event, now);
        (
            next,
            if tell == Tell::Nothing {
                clock_tell
            } else {
                tell
            },
        )
    }

    /// Seconds until the clock alone would move the state, or `None` when it
    /// never will.
    pub fn until_clock(self, now: f64, times: DutyTimes) -> Option<f64> {
        let left = |start: f64, window: f64| (window - (now - start)).max(0.0);
        match self.state {
            DutyState::On => Some(left(self.life_t, times.idle_s)),
            DutyState::PauseHeld => Some(left(self.pause_t, times.hold_s)),
            DutyState::Paused => Some(left(self.pause_t, times.idle_s)),
            DutyState::AtTerminal => Some(left(self.terminal_t, times.idle_s)),
            DutyState::Leaving => Some(left(self.leaving_t, times.grace_s)),
            DutyState::Off | DutyState::Away => None,
        }
    }

    /// What the list line should say now.
    pub fn listing(self) -> Listing {
        Self::listing_of(match self.state {
            DutyState::Leaving => self.leaving_from,
            state => state,
        })
    }

    fn listing_of(state: DutyState) -> Listing {
        match state {
            DutyState::On | DutyState::PauseHeld => Listing::Hauling,
            DutyState::Paused => Listing::Paused,
            DutyState::AtTerminal => Listing::Terminal,
            DutyState::Off | DutyState::Away | DutyState::Leaving => Listing::None,
        }
    }

    /// Whether the listing keeps the server's row alive with heartbeats. A
    /// paused game has said its one word and goes quiet; the server holds a
    /// paused row for the idle window.
    pub fn beats(self) -> bool {
        !matches!(self.listing(), Listing::None | Listing::Paused)
    }

    /// The clocks `status` reports, in whole seconds at `now`: since the
    /// last sign of life, paused, and at the terminal (zero outside those
    /// states).
    pub fn clocks(self, now: f64) -> (f64, f64, f64) {
        let since = |t: f64| (now - t).max(0.0);
        let state = match self.state {
            DutyState::Leaving => self.leaving_from,
            state => state,
        };
        let paused = match state {
            DutyState::PauseHeld | DutyState::Paused => since(self.pause_t),
            _ => 0.0,
        };
        let terminal = match state {
            DutyState::AtTerminal => since(self.terminal_t),
            _ => 0.0,
        };
        // Off has no quiet clock of its own: it reads zero until a drive starts it.
        let quiet = if self.state == DutyState::Off {
            0.0
        } else {
            since(self.life_t)
        };
        (quiet, paused, terminal)
    }

    /// Set the clocks to read these many seconds at `now` (the agent
    /// server's `scenario` levers). The state itself moves on the next
    /// event, as the clock would have moved it.
    pub fn set_clocks(
        &mut self,
        now: f64,
        quiet_s: Option<f64>,
        paused_s: Option<f64>,
        terminal_s: Option<f64>,
    ) {
        if let Some(s) = quiet_s {
            self.life_t = now - s.max(0.0);
        }
        if let Some(s) = paused_s {
            self.pause_t = now - s.max(0.0);
        }
        if let Some(s) = terminal_s {
            self.terminal_t = now - s.max(0.0);
        }
    }

    /// Every window that has run out by `now`, in order.
    fn run_clock(self, now: f64, times: DutyTimes) -> (Self, Tell) {
        let mut duty = self;
        let mut tell = Tell::Nothing;
        // A pause past its hold may also be past the idle window (a scenario
        // lever, or a worker that slept): at most two steps.
        for _ in 0..2 {
            let ran_out = |start: f64, window: f64| now - start >= window;
            let (state, step) = match duty.state {
                DutyState::On if ran_out(duty.life_t, times.idle_s) => {
                    (DutyState::Away, Tell::SignOff)
                }
                DutyState::PauseHeld if ran_out(duty.pause_t, times.hold_s) => {
                    (DutyState::Paused, Tell::List)
                }
                DutyState::Paused if ran_out(duty.pause_t, times.idle_s) => {
                    (DutyState::Away, Tell::SignOff)
                }
                DutyState::AtTerminal if ran_out(duty.terminal_t, times.idle_s) => {
                    (DutyState::Away, Tell::SignOff)
                }
                DutyState::Leaving if ran_out(duty.leaving_t, times.grace_s) => {
                    (DutyState::Off, Tell::SignOff)
                }
                _ => break,
            };
            duty.state = state;
            tell = step;
        }
        (duty, tell)
    }

    fn on_event(self, event: DutyEvent, now: f64) -> (Self, Tell) {
        use DutyState::*;
        let mut duty = self;
        match event {
            DutyEvent::Tick => (duty, Tell::Nothing),
            DutyEvent::Close => {
                let tell = if self.state.listed() {
                    Tell::SignOff
                } else {
                    Tell::Nothing
                };
                duty.state = Off;
                (duty, tell)
            }
            DutyEvent::Background => match self.state {
                On => {
                    duty.state = Paused;
                    duty.pause_t = now;
                    (duty, Tell::ListNow)
                }
                PauseHeld => {
                    duty.state = Paused;
                    (duty, Tell::ListNow)
                }
                _ => (duty, Tell::Nothing),
            },
            DutyEvent::SignOfLife => match self.state {
                On => {
                    duty.life_t = now;
                    (duty, Tell::Nothing)
                }
                Away => {
                    duty.state = On;
                    duty.life_t = now;
                    (duty, Tell::List)
                }
                _ => (duty, Tell::Nothing),
            },
            DutyEvent::Report {
                report,
                line_changed,
            } => self.on_report(report, line_changed, now),
        }
    }

    fn on_report(self, report: Report, line_changed: bool, now: f64) -> (Self, Tell) {
        use DutyState::*;
        let mut duty = self;
        match (self.state, report) {
            // Neither a terminal nor a pause menu starts a listing, and
            // neither re-lists an idle driver.
            (Off, Report::Terminal | Report::PauseMenu | Report::Nothing) => (duty, Tell::Nothing),
            (Away, Report::Terminal | Report::PauseMenu) => (duty, Tell::Nothing),
            (Away, Report::Nothing) => {
                duty.state = Off;
                (duty, Tell::Nothing)
            }
            (Off | AtTerminal, Report::Hauling) => {
                duty.state = On;
                duty.life_t = now;
                (duty, Tell::List)
            }
            (Away, Report::Hauling) if line_changed => {
                duty.state = On;
                duty.life_t = now;
                (duty, Tell::List)
            }
            (Away, Report::Hauling) => (duty, Tell::Nothing),
            (On, Report::Hauling) => {
                if line_changed {
                    duty.life_t = now;
                }
                (duty, Tell::Nothing)
            }
            // Back inside the hold: the site never heard of the pause.
            (PauseHeld, Report::Hauling) => {
                duty.state = On;
                (duty, Tell::Nothing)
            }
            // Back from a pause the site was told about: listed again, and
            // the quiet clock starts over rather than signing the driver off
            // a moment after the list heard them come back.
            (Paused, Report::Hauling) => {
                duty.state = On;
                duty.life_t = now;
                (duty, Tell::List)
            }
            (On, Report::PauseMenu) => {
                duty.state = PauseHeld;
                duty.pause_t = now;
                (duty, Tell::Nothing)
            }
            (PauseHeld | Paused, Report::PauseMenu) => (duty, Tell::Nothing),
            (AtTerminal, Report::PauseMenu | Report::Terminal) => (duty, Tell::Nothing),
            (On | PauseHeld | Paused, Report::Terminal) => {
                duty.state = AtTerminal;
                duty.terminal_t = now;
                (duty, Tell::List)
            }
            (On | PauseHeld | Paused | AtTerminal, Report::Nothing) => {
                duty.leaving_from = self.state;
                duty.leaving_t = now;
                duty.state = Leaving;
                (duty, Tell::Nothing)
            }
            (Leaving, Report::Nothing) => (duty, Tell::Nothing),
            // A report inside the grace goes on from the state Leaving left,
            // whose listing the site still shows.
            (Leaving, report) => {
                let from = Self {
                    state: self.leaving_from,
                    ..self
                };
                let (next, tell) = from.on_report(report, line_changed, now);
                // Back to exactly what the list already shows: nothing new.
                if next.state == self.leaving_from {
                    (next, Tell::Nothing)
                } else {
                    (next, tell)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
