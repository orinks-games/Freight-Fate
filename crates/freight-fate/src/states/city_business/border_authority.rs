//! The Canadian (or US) authority rows under Business status: shown only at
//! own authority, directly after "Own authority active". Every line is whole
//! for each base country, so each is translated.

use ff_core::models::border_authority::{BorderAuthority, BORDER_AUTHORITY_FEE};
use ff_core::models::profile::{border_authority_eligibility, Profile};
use ff_core::pyfmt::fmt_grouped;

use super::{save_business_change, BusinessStatusState};
use crate::app::GameContext;
use crate::states::base::{Menu, MenuItem};
use crate::states::city::{profile, profile_mut};

/// Whether the driver is based in Canada and so hears "US authority".
fn canadian(p: &Profile) -> bool {
    p.base_country() == "CA"
}

fn fee() -> String {
    fmt_grouped(BORDER_AUTHORITY_FEE, 0)
}

/// The sentence the activation line ends with.
pub(super) fn activation_sentence(p: &Profile) -> &'static str {
    if canadian(p) {
        "US authority is a separate application on this screen."
    } else {
        "Canadian authority is a separate application on this screen."
    }
}

/// The sentence the first "Go back to company driving" press adds when an
/// application is pending or held; empty otherwise.
pub(super) fn return_sentence(p: &Profile) -> &'static str {
    match (p.border_authority, canadian(p)) {
        (BorderAuthority::NotHeld, _) => "",
        (_, true) => "Your US authority ends with it.",
        (_, false) => "Your Canadian authority ends with it.",
    }
}

impl BusinessStatusState {
    /// The one row for where the application stands.
    pub(super) fn border_authority_item(p: &Profile) -> MenuItem<Self> {
        let ca = canadian(p);
        match p.border_authority {
            BorderAuthority::Held => MenuItem::new(
                if ca {
                    "US authority: active"
                } else {
                    "Canadian authority: active"
                },
                |s: &mut Self, ctx| s.border_authority_held(ctx),
            )
            .help(if ca {
                "Dispatch lists loads into the United States, and through it to other provinces."
            } else {
                "Dispatch lists loads into Canada, and through Canada to Alaska."
            }),
            BorderAuthority::Pending { .. } => {
                let day = p.border_authority_day_text();
                MenuItem::new(
                    if ca {
                        format!("US authority: applied, approval expected {day}")
                    } else {
                        format!("Canadian authority: applied, approval expected {day}")
                    },
                    |s: &mut Self, ctx| s.border_authority_pending(ctx),
                )
                .help(if ca {
                    "Loads into the United States open when the approval comes through."
                } else {
                    "Loads into Canada open when the approval comes through."
                })
            }
            BorderAuthority::NotHeld => {
                let (ok, _reasons) = border_authority_eligibility(p);
                if ok {
                    MenuItem::new(
                        if ca {
                            format!("Apply for US authority: {} dollars", fee())
                        } else {
                            format!("Apply for Canadian authority: {} dollars", fee())
                        },
                        |s: &mut Self, ctx| s.apply_for_border_authority(ctx),
                    )
                    .help(if ca {
                        "Opens loads into the United States, and through it to other provinces. \
                         Approval takes about 10 days."
                    } else {
                        "Opens loads into Canada, and through Canada to Alaska. Approval takes \
                         about 10 days."
                    })
                } else {
                    MenuItem::new(
                        if ca {
                            "US authority locked"
                        } else {
                            "Canadian authority locked"
                        },
                        |s: &mut Self, ctx| s.apply_for_border_authority(ctx),
                    )
                    .help("What the application still needs.")
                }
            }
        }
    }

    /// Enter on the apply row, or on the locked row (which speaks what is
    /// missing).
    fn apply_for_border_authority(&mut self, ctx: &mut GameContext) {
        self.return_armed = false;
        let ca = canadian(profile(ctx));
        let (ok, reasons) = border_authority_eligibility(profile(ctx));
        if !ok {
            ctx.audio.play("ui/error");
            let reasons = reasons.join(" ");
            ctx.say(&if ca {
                format!("US authority locked. {reasons}")
            } else {
                format!("Canadian authority locked. {reasons}")
            });
            self.refresh(ctx, true);
            return;
        }
        let Some(left) = profile_mut(ctx).apply_for_border_authority() else {
            return;
        };
        save_business_change(ctx);
        ctx.audio.play("ui/cash");
        let (fee, left) = (fee(), fmt_grouped(left, 0));
        ctx.say(&if ca {
            format!(
                "Applied for US authority: {fee} dollars. You have {left} dollars left. \
                 Approval takes about 10 days and comes through while you drive."
            )
        } else {
            format!(
                "Applied for Canadian authority: {fee} dollars. You have {left} dollars left. \
                 Approval takes about 10 days and comes through while you drive."
            )
        });
        self.refresh(ctx, true);
    }

    fn border_authority_pending(&mut self, ctx: &mut GameContext) {
        self.return_armed = false;
        let p = profile(ctx);
        let day = p.border_authority_day_text();
        let line = if canadian(p) {
            format!("US authority applied for. Approval expected {day}.")
        } else {
            format!("Canadian authority applied for. Approval expected {day}.")
        };
        ctx.say(&line);
    }

    fn border_authority_held(&mut self, ctx: &mut GameContext) {
        self.return_armed = false;
        let line = if canadian(profile(ctx)) {
            "US authority active."
        } else {
            "Canadian authority active."
        };
        ctx.say(line);
    }
}
