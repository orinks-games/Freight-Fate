//! The drive running under the status screens (`State::keeps_drive_running`).
//!
//! Tab's status menu, and everything opened from it, leaves the truck on the
//! road: cruise and lane keeping carry it while the player reads the map or
//! the newspaper. Each frame the app runs the drive's own update before the
//! screen on top, with three rules that keep it honest:
//!
//! - The player's keys, touch holds, pedals and stick are hidden from the
//!   truck. Up and Down move the menu; they never press the gas or brake.
//! - A screen the road puts up (an exit, a scale, an arrival) first closes
//!   the screens over the drive, so it lands on the drive as it always has.
//! - A hazard that asks for the brakes or a lane, and a nod at the wheel,
//!   close them too: both want a key the menu would take. Every other road
//!   line, a bend call or a new limit, is heard over the menu.
//!
//! The Escape pause menu, the command list and every other screen still
//! stop the drive. So does a co-driver's shift, which has its own hands on
//! the screens (`app::co_driver`).

use crate::states::driving::DrivingState;

use super::{App, SharedState};

impl App {
    /// Run the drive under the status screens for this frame, when a
    /// screen over it keeps it running. The drive it ran, so the frame does
    /// not update it a second time after the road closed the screens.
    pub(super) fn run_covered_drive(&mut self, dt: f64) -> Option<SharedState> {
        if self.ctx.co_driver_away || self.ctx.co_driver_fast_forward {
            return None;
        }
        let index = self.ctx.drive_kept_running()?;
        let drive = self.ctx.stack_state(index)?;
        let Ok(mut state) = drive.try_borrow_mut() else {
            return None;
        };
        self.ctx.covered_drive = Some(index);
        self.ctx.sync_cue_mute();
        self.ctx.controller.hide_wheel(true);
        state.update(&mut self.ctx, dt);
        self.ctx.controller.hide_wheel(false);
        self.ctx.covered_drive = None;
        self.ctx.sync_cue_mute();
        if let Some(d) = state.as_any_mut().downcast_mut::<DrivingState>() {
            d.ran_under_screen = true;
        }
        drop(state);
        self.ctx.run_deferred();
        Some(drive)
    }
}
