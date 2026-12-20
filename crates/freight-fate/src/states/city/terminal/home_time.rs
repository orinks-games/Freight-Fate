use ff_core::models::carrier_home_time::{CarrierHomeTime, HomeTimeEvent};

use super::*;

impl CityMenuState {
    pub(super) fn park_for_home_time_items(ctx: &GameContext) -> Vec<MenuItem<Self>> {
        [
            (
                HomeTimeEvent::ParkAtTerminalAndGoHome,
                "Park at the terminal and go home",
                "Leave the truck at your carrier terminal and go to your home city.",
            ),
            (
                HomeTimeEvent::ParkAtHomeAndGoHome,
                "Park the truck at home",
                "Your carrier lets you park here for home time. Return the truck to the terminal when you go back to work.",
            ),
        ]
        .into_iter()
        .filter(|(event, _, _)| profile(ctx).can_start_carrier_home_time(ctx.world, *event))
        .map(|(event, label, help)| {
            MenuItem::new(label, move |s: &mut Self, ctx| s.go_home(ctx, event)).help(help)
        })
        .collect()
    }

    fn go_home(&mut self, ctx: &mut GameContext, event: HomeTimeEvent) {
        let world = ctx.world;
        if profile_mut(ctx).apply_carrier_home_time(world, event) {
            ctx.save_profile();
            ctx.replace_state(Self::new(ctx, false));
        }
    }

    fn return_to_work(&mut self, ctx: &mut GameContext) {
        let p = profile(ctx);
        let terminal = ctx.world.resolve_city_key(&p.home_terminal_city);
        if p.carrier_home_time() == CarrierHomeTime::AtHomeTruckAtHome
            && terminal != ctx.world.resolve_city_key(&p.current_city)
        {
            crate::states::city::travel::launch_empty_drive(ctx, &terminal, false);
            return;
        }
        let world = ctx.world;
        if profile_mut(ctx).apply_carrier_home_time(world, HomeTimeEvent::ReturnToWork) {
            ctx.save_profile();
            ctx.replace_state(Self::new(ctx, false));
        }
    }

    pub(super) fn announce_home_time(&mut self, ctx: &mut GameContext, interrupt: bool) {
        let p = profile(ctx);
        let home = ctx.world.spoken_city(p.driver_city(), None);
        let line = if p.carrier_home_time() == CarrierHomeTime::AtHomeTruckAtHome {
            format!("You're home in {home}. Your truck is parked at home.")
        } else {
            let parked = parked_at(ctx);
            format!(
                "You're home in {home}. Your truck is parked at {}.",
                parked.name
            )
        };
        ctx.say_with(line, Say::new().interrupt(interrupt));
    }

    pub(super) fn home_time_items(ctx: &GameContext) -> Vec<MenuItem<Self>> {
        let mut items = vec![
            MenuItem::new("Return to work", |s: &mut Self, ctx| s.return_to_work(ctx)).help(
                "Return to your carrier terminal. If your truck is at home, take it back with you.",
            ),
            MenuItem::new("Sleep 10 hours", |s: &mut Self, ctx| s.sleep(ctx))
                .help("Rest off duty at home."),
            Self::time_off_item(ctx),
        ];
        if let Some(item) = Self::wait_out_suspension_item(ctx) {
            items.insert(1, item);
        }
        items.extend(Self::restart_items(ctx));
        items.extend([
            MenuItem::new("Logbook", |s: &mut Self, ctx| s.logbook(ctx)),
            MenuItem::new("Settings", |s: &mut Self, ctx| s.settings(ctx)),
            MenuItem::new("Quit to main menu", |s: &mut Self, ctx| {
                s.quit_to_main_menu(ctx)
            }),
        ]);
        items
    }
}
