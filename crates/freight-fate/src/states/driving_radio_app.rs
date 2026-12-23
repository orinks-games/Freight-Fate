//! The Radio app on the driver tablet: search the dial, tune by name, keep
//! favorites (port of `freight_fate/states/driving_radio_app.py`).
//!
//! The dial keys walk the band one station at a time, which never lets a
//! driver ask for a station by name, and with
//! five thousand web stations behind the terrestrial band that is the
//! difference between finding one and never hearing it. This app is three
//! short lists and a text field over the existing `RadioState`: nothing here
//! talks to the network, and every tune goes through the same
//! `select_station` the dial uses, so the streamer-safe gate, the session's
//! dead-stream ban, and the engine-power rule all hold.
//!
//! Owner, 2026-08-22: "add a way to search and tune into stations in the
//! radio tablet app ... and favorite stations in the app too."

use ff_core::models::profile;
use ff_core::radio::{
    search_page_bounds, search_page_count, RadioReception, RadioStation,
    PERSONAL_PLAYLIST_SOURCE_TYPE, PLAYLISTS_DIR_NAME, RADIO_SEARCH_PAGE_SIZE,
};

use crate::app::{GameContext, Say};
use crate::bindings::{MenuCommand, TouchForm};
use crate::states::base::{Key, Menu, MenuCore, MenuItem};
use crate::states::driving::DrivingState;
use crate::states::driving_menu_states::DriveRef;
use crate::states::text_entry::{TextEntry, TextEntryCore};
use crate::{impl_state_for_menu, impl_state_for_text_entry};

/// One search or favorites row: the station, and how it comes in here.
pub type StationRow = (RadioStation, Option<RadioReception>);

/// `data_dir() / "Playlists"`.
fn personal_playlists_dir() -> std::path::PathBuf {
    profile::data_dir().join(PLAYLISTS_DIR_NAME)
}

/// One spoken row: name, band, and how it comes in here. The favorites
/// list leaves off "favorite": every row there is one.
fn hit_label(
    driving: &mut DrivingState,
    station: &RadioStation,
    reception: Option<&RadioReception>,
    say_favorite: bool,
) -> String {
    let band = driving.radio.band_name(station).to_string();
    let mut bits = vec![station.display_name(), band];
    match reception {
        None => bits.push("out of range here".to_string()),
        Some(reception) => bits.push(reception.signal_label().to_string()),
    }
    if station.id == driving.radio.current_station().id {
        bits.push("tuned now".to_string());
    }
    if say_favorite && driving.radio.is_favorite(station) {
        bits.push("favorite".to_string());
    }
    bits.join(", ")
}

/// The app's front page: what is playing, and the three ways in.
pub struct RadioAppState {
    menu: MenuCore<Self>,
    driving: DriveRef,
    /// Opened by its own key at the wheel rather than from Driver apps:
    /// Escape and the last row go back to driving.
    from_wheel: bool,
    /// Pushed from the drive's own key handler, where the drive is still
    /// borrowed: the rows are built on the first frame instead.
    enter_pending: bool,
}

const RADIO_APP_INTRO_HELP: &str = "Enter on a station tunes it. Escape returns to Driver apps.";
const RADIO_APP_WHEEL_INTRO_HELP: &str = "Enter on a station tunes it. Escape returns to driving.";

impl RadioAppState {
    pub fn new(driving: DriveRef) -> Self {
        RadioAppState {
            menu: MenuCore::new("Radio").with_intro_help(RADIO_APP_INTRO_HELP),
            driving,
            from_wheel: false,
            enter_pending: false,
        }
    }

    /// The app from its key at the wheel; push it with `should_enter`
    /// false, and it enters on its first frame.
    pub fn from_wheel(driving: DriveRef) -> Self {
        RadioAppState {
            menu: MenuCore::new("Radio").with_intro_help(RADIO_APP_WHEEL_INTRO_HELP),
            driving,
            from_wheel: true,
            enter_pending: true,
        }
    }

    fn favorite_label(&self, ctx: &mut GameContext) -> String {
        self.driving
            .with(ctx, |d, _| {
                let station = d.radio.current_station();
                if station.fallback {
                    return "Favorites: the safety fallback is always on the dial".to_string();
                }
                if d.radio.is_favorite(&station) {
                    return format!("Remove {} from favorites", station.display_name());
                }
                format!("Save {} to favorites", station.display_name())
            })
            .unwrap_or_default()
    }

    fn toggle_favorite(&mut self, ctx: &mut GameContext) {
        self.driving
            .with(ctx, |d, ctx| d.toggle_radio_favorite(ctx));
        self.refresh(ctx, true);
    }

    fn toggle_power(&mut self, ctx: &mut GameContext) {
        self.driving.with(ctx, |d, ctx| d.toggle_radio(ctx));
        self.refresh(ctx, true);
    }

    /// Synthesized with streamer-safe mode on: the Roadhouse is the only
    /// station, so there is no list to open or search. Does nothing and
    /// says nothing (owner ruling, 2026-09-21).
    fn dial_locked(ctx: &mut GameContext) -> bool {
        ctx.settings.synth_music && ctx.settings.radio_streamer_safe
    }

    /// What the dial carries: the streamer-safe state, a Synthesized music
    /// source, and where playlists go while there are none.
    fn dial_lines(&mut self, ctx: &mut GameContext) -> Vec<String> {
        if Self::dial_locked(ctx) {
            return vec![
                "Streamer-safe mode on, with Music source set to Synthesized. The radio stays on \
                 the Roadhouse."
                    .to_string(),
            ];
        }
        let safe = ctx.settings.radio_streamer_safe;
        let mut lines = vec![match (safe, crate::device::personal_playlists()) {
            (false, true) => {
                "Streamer-safe mode off. Real public streams and personal playlists are on the \
                 dial."
            }
            (true, true) => {
                "Streamer-safe mode on. Real public streams and personal playlists are hidden."
            }
            (false, false) => "Streamer-safe mode off. Real public streams are on the dial.",
            (true, false) => "Streamer-safe mode on. Real public streams are hidden.",
        }
        .to_string()];
        if ctx.settings.synth_music && !safe {
            lines.push(
                "Music source Synthesized: Freight Fate's own stations are off the dial."
                    .to_string(),
            );
        }
        // Players who saw the shuffle setting asked how to get their own
        // music on at all (issue #289): with nothing loaded, say where the
        // files go.
        let has_playlists = self
            .driving
            .read(|d| {
                d.radio
                    .catalog
                    .iter()
                    .any(|s| s.source_type == PERSONAL_PLAYLIST_SOURCE_TYPE)
            })
            .unwrap_or(true);
        if crate::device::personal_playlists() && !safe && !has_playlists {
            lines.push(format!(
                "No playlists of your own yet. Put M3U, M3U8 or PLS playlist files in {}.",
                personal_playlists_dir().display()
            ));
        }
        lines
    }

    fn open_list(&mut self, ctx: &mut GameContext, kind: &str) {
        if Self::dial_locked(ctx) {
            return;
        }
        let state = RadioStationListState::new(self.driving.clone(), kind);
        ctx.push_state(state);
    }
}

impl Menu for RadioAppState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    /// The truck drives on while the player tunes, searches or browses,
    /// however the app was opened: Shift+M at the wheel, Driving commands
    /// or Driver apps (see `State::keeps_drive_running`).
    fn keeps_drive_running(&self) -> bool {
        true
    }

    fn update(&mut self, ctx: &mut GameContext, dt: f64) {
        if std::mem::take(&mut self.enter_pending) {
            Menu::enter(self, ctx);
        }
        ctx.update_music_rotation(dt);
    }

    fn go_back(&mut self, ctx: &mut GameContext) {
        ctx.audio.play("ui/menu_back");
        ctx.pop_state();
        if self.from_wheel {
            ctx.say_with("Back to driving.", Say::queued());
        }
    }

    fn enter(&mut self, ctx: &mut GameContext) {
        // Opening the app re-reads the Playlists folder: a playlist added or
        // repaired mid-run used to need a whole new drive before the radio
        // would look again, and this is where a player comes looking.
        self.driving.with(ctx, |d, ctx| {
            if crate::device::personal_playlists() {
                d.radio.reload_personal_playlists(&personal_playlists_dir());
            }
            d.sync_radio_settings(ctx);
        });
        let items = self.build_items(ctx);
        self.menu.items = items;
        self.menu.index = self.menu.index.min(self.menu.items.len().saturating_sub(1));
        if let Some(key) = self.menu.open_sound_key.clone() {
            ctx.audio.play(&key);
        }
        self.announce_entry(ctx);
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        // Python read these labels through callables so a row could change
        // while the screen was open; every action here calls `refresh`, so
        // rebuilt strings say the same thing.
        let now_playing = self
            .driving
            .with(ctx, |d, ctx| {
                if d.trip.truck.engine_on {
                    d.radio_now_playing_text(ctx)
                } else {
                    "The engine is off. The radio has no power.".to_string()
                }
            })
            .unwrap_or_default();
        let (enabled, tuned) = self
            .driving
            .with(ctx, |d, _| {
                (d.radio.enabled, d.radio.current_station().display_name())
            })
            .unwrap_or((false, String::new()));
        let favorites = self
            .driving
            .with(ctx, |d, _| d.radio.favorites().len())
            .unwrap_or(0);
        let (local, in_range) = self
            .driving
            .with(ctx, |d, _| {
                (
                    d.radio.local_stations().len(),
                    d.radio.receivable_stations().len(),
                )
            })
            .unwrap_or((0, 0));
        let dial_lines = self.dial_lines(ctx);
        let favorite_label = self.favorite_label(ctx);
        let repeat = now_playing.clone();
        let mut items = vec![
            MenuItem::new(now_playing, move |_s: &mut Self, ctx: &mut GameContext| {
                ctx.say(&repeat)
            })
            .help("Now playing on the tuned station. Enter asks again.")
            .touch_help("Now playing on the tuned station. Double tap asks again."),
            MenuItem::new(
                format!(
                    "Radio: {}, tuned to {tuned}",
                    if enabled { "on" } else { "off" }
                ),
                |s: &mut Self, ctx| s.toggle_power(ctx),
            )
            .help("Enter switches the radio on or off.")
            .touch_help("Double tap switches the radio on or off."),
        ];
        // The rows a driver comes for lead; the dial's state lines follow
        // them (Liam Erven's stream, 2026-12-20: Favorites sat sixth and
        // Search seventh, under two or three lines of settings).
        items.extend([
            MenuItem::new(favorite_label, |s: &mut Self, ctx| s.toggle_favorite(ctx))
                .help("Saves or removes the tuned station in favorites."),
            MenuItem::new(
                format!("Favorites: {favorites} saved"),
                |s: &mut Self, ctx| s.open_list(ctx, "favorites"),
            )
            .help("Your saved stations. Enter on one tunes it.")
            .touch_help("Your saved stations. Double tap one to tune it."),
            MenuItem::new("Search stations", |s: &mut Self, ctx| {
                if Self::dial_locked(ctx) {
                    return;
                }
                let state = RadioSearchEntryState::new(s.driving.clone());
                ctx.push_state(state);
            })
            .help("Type part of a name, call sign, or format. Stations in range list first."),
            MenuItem::new(format!("Local stations: {local}"), |s: &mut Self, ctx| {
                s.open_list(ctx, "local")
            })
            .help(
                "Freight Fate stations, your playlists and favorites, and stations nearby. Enter \
                 on one tunes it.",
            )
            .touch_help(if crate::device::personal_playlists() {
                "Freight Fate stations, your playlists and favorites, and stations nearby. \
                 Double tap one to tune it."
            } else {
                "Freight Fate stations, your favorites, and stations nearby. Double tap one to \
                 tune it."
            }),
            MenuItem::new("Browse by category", |s: &mut Self, ctx| {
                if Self::dial_locked(ctx) {
                    return;
                }
                let state = RadioCategoryState::new(s.driving.clone());
                ctx.push_state(state);
            })
            .help(
                "Browse all stations, or one category such as Terrestrial or Web radio. Stations \
                 in range list first.",
            ),
            MenuItem::new(
                format!("Stations in range: {in_range}"),
                |s: &mut Self, ctx| s.open_list(ctx, "range"),
            )
            .help(
                "Local stations, plus the web, AFN and international stations \
                 that come in everywhere. Enter on one tunes it.",
            )
            .touch_help(
                "Local stations, plus the web, AFN and international stations \
                 that come in everywhere. Double tap one to tune it.",
            ),
        ]);
        items.extend(dial_lines.into_iter().map(|line| {
            let spoken = line.clone();
            MenuItem::new(line, move |_s: &mut Self, ctx: &mut GameContext| {
                ctx.say(&spoken)
            })
            .help("What is on the dial. Enter repeats it.")
            .touch_help("What is on the dial. Double tap repeats it.")
        }));
        let back = if self.from_wheel {
            MenuItem::new("Back to driving", |s: &mut Self, ctx| s.go_back(ctx))
                .help("Close the Radio app and resume driving.")
        } else {
            MenuItem::new("Back to Driver apps", |s: &mut Self, ctx| s.go_back(ctx))
                .help("Return to the driver tablet app list.")
        };
        items.extend([
            MenuItem::new("Suggest a station", |_s: &mut Self, ctx| {
                crate::states::driving_radio_suggest::open_station_suggestion(ctx)
            })
            .help(
                "Send a station that is missing from the dial. Accepted stations join the dial \
                 for every driver.",
            ),
            back,
        ]);
        items
    }
}

impl_state_for_menu!(RadioAppState);

/// A tunable list: favorites, the stations in range, or a search's hits.
pub struct RadioStationListState {
    menu: MenuCore<Self>,
    driving: DriveRef,
    pub kind: String,
    pub query: String,
    hits: Option<Vec<StationRow>>,
    /// Zero-based page of a search's hits.
    page: usize,
}

const STATION_LIST_INTRO_HELP: &str = "Enter tunes the station. Escape goes back.";

fn list_title(kind: &str, query: &str) -> String {
    match kind {
        "favorites" => "Favorite stations".to_string(),
        "range" => "Stations in range".to_string(),
        "local" => "Local stations".to_string(),
        _ => format!("Stations matching {query}"),
    }
}

impl RadioStationListState {
    pub fn new(driving: DriveRef, kind: &str) -> Self {
        // Stations in range runs to thousands (every web stream is in range
        // everywhere), so it pages like browse, over the stations as they
        // came in when the list opened (3,862 rows in one list near Chicago,
        // 2026-12-22).
        let hits = (kind == "range").then(|| {
            driving
                .read(|d| {
                    d.radio
                        .receivable_stations()
                        .into_iter()
                        .map(|r| (r.station.clone(), Some(r)))
                        .collect()
                })
                .unwrap_or_default()
        });
        RadioStationListState {
            menu: MenuCore::new(&list_title(kind, "")).with_intro_help(STATION_LIST_INTRO_HELP),
            driving,
            kind: kind.to_string(),
            query: String::new(),
            hits,
            page: 0,
        }
    }

    /// The browse variant: one category (or the whole dial) as a paged list.
    pub fn browse(driving: DriveRef, label: &str, hits: Vec<StationRow>) -> Self {
        RadioStationListState {
            menu: MenuCore::new(label).with_intro_help(STATION_LIST_INTRO_HELP),
            driving,
            kind: "browse".to_string(),
            query: String::new(),
            hits: Some(hits),
            page: 0,
        }
    }

    /// Search, browse and in-range lists page; favorites and local lists
    /// do not.
    fn paged(&self) -> bool {
        matches!(self.kind.as_str(), "search" | "browse" | "range")
    }

    /// The search variant: a fixed list of hits and how many there were.
    pub fn search(driving: DriveRef, query: &str, hits: Vec<StationRow>, _total: usize) -> Self {
        RadioStationListState {
            menu: MenuCore::new(&list_title("search", query))
                .with_intro_help(STATION_LIST_INTRO_HELP),
            driving,
            kind: "search".to_string(),
            query: query.to_string(),
            hits: Some(hits),
            page: 0,
        }
    }

    fn rows(&self) -> Vec<StationRow> {
        match self.kind.as_str() {
            "favorites" => self
                .driving
                .read(|d| d.radio.favorites())
                .unwrap_or_default(),
            "local" => self
                .driving
                .read(|d| {
                    d.radio
                        .local_stations()
                        .into_iter()
                        .map(|r| (r.station.clone(), Some(r)))
                        .collect()
                })
                .unwrap_or_default(),
            _ => {
                let hits = self.hits.as_deref().unwrap_or_default();
                let (start, end) =
                    search_page_bounds(hits.len(), self.page, RADIO_SEARCH_PAGE_SIZE);
                hits[start..end].to_vec()
            }
        }
    }

    /// How many hits the search holds in all.
    fn hit_count(&self) -> usize {
        self.hits.as_ref().map_or(0, Vec::len)
    }

    fn page_count(&self) -> usize {
        search_page_count(self.hit_count(), RADIO_SEARCH_PAGE_SIZE)
    }

    /// "Results 26 to 50 of 52."
    fn page_text(&self) -> String {
        let total = self.hit_count();
        let (start, end) = search_page_bounds(total, self.page, RADIO_SEARCH_PAGE_SIZE);
        format!("Results {} to {} of {}.", start + 1, end, total)
    }

    /// Move to another page of a search; says the range, then the first row.
    fn change_page(&mut self, ctx: &mut GameContext, forward: bool) {
        if !self.paged() {
            return;
        }
        let last = self.page_count() - 1;
        if (forward && self.page >= last) || (!forward && self.page == 0) {
            ctx.audio.play("ui/error");
            let edge = if forward {
                "Last page of results."
            } else {
                "First page of results."
            };
            ctx.say_with(
                format!("{edge} {}", self.page_text()),
                Say::new().review(false),
            );
            return;
        }
        self.page = if forward {
            self.page + 1
        } else {
            self.page - 1
        };
        ctx.audio.play("ui/menu_move");
        self.refresh(ctx, false);
        let current = self.current_text(ctx);
        // Logged on its own (the row is not), so the copy key and message
        // review can reach the range.
        let page = self.page_text();
        ctx.message_log
            .add(&page, ff_core::message_log::MessageCategory::General);
        ctx.say_with(format!("{page} {current}"), Say::new().review(false));
    }

    fn next_page_preview(&self) -> String {
        let (start, end) =
            search_page_bounds(self.hit_count(), self.page + 1, RADIO_SEARCH_PAGE_SIZE);
        format!("Results {} to {} of {}", start + 1, end, self.hit_count())
    }

    fn tune(
        &mut self,
        ctx: &mut GameContext,
        station: &RadioStation,
        reception: Option<&RadioReception>,
    ) {
        if reception.is_none() {
            ctx.audio.play("ui/error");
            ctx.say(&format!("{} is out of range here.", station.display_name()));
            return;
        }
        ctx.audio.play("ui/menu_select");
        let station_id = station.id.clone();
        let message = self
            .driving
            .with(ctx, |d, ctx| d.tune_radio_to(ctx, &station_id))
            .unwrap_or_default();
        // Defensive: a locked dial answers with an empty message (the list
        // that reaches this row is never open while locked, but a command
        // that returns nothing must never be spoken as nothing).
        if !message.is_empty() {
            ctx.say(&message);
        }
        self.refresh(ctx, true);
    }
}

impl Menu for RadioStationListState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let rows = self.rows();
        let mut items: Vec<MenuItem<Self>> = rows
            .into_iter()
            .map(|(station, reception)| {
                let mut label = self
                    .driving
                    .with(ctx, |d, _| {
                        hit_label(d, &station, reception.as_ref(), self.kind != "favorites")
                    })
                    .unwrap_or_default();
                // Nearby stations say how far off they are, as the Tab radio
                // screen this list replaced did.
                if self.kind == "local" {
                    if let Some(miles) = reception.as_ref().and_then(|r| r.distance_miles) {
                        label =
                            format!("{label}, {} away", ctx.settings.distance_text(miles, false));
                    }
                }
                MenuItem::new(label, move |s: &mut Self, ctx: &mut GameContext| {
                    s.tune(ctx, &station, reception.as_ref())
                })
                .help("Enter tunes this station.")
                .touch_help("Double tap tunes this station.")
                .select_sound(None)
            })
            .collect();
        if self.paged() && self.page_count() > 1 {
            if self.page + 1 < self.page_count() {
                items.push(
                    MenuItem::new(
                        format!("Next page. {}", self.next_page_preview()),
                        |s: &mut Self, ctx| s.change_page(ctx, true),
                    )
                    .help("Shows the next results. PageDown does the same.")
                    .touch_help(
                        "Shows the next results. A three-finger flick right does the same.",
                    ),
                );
            }
            if self.page > 0 {
                items.push(
                    MenuItem::new("Previous page", |s: &mut Self, ctx| {
                        s.change_page(ctx, false)
                    })
                    .help("Shows the earlier results. PageUp does the same.")
                    .touch_help(
                        "Shows the earlier results. A three-finger flick left does the same.",
                    ),
                );
            }
        }
        if items.is_empty() {
            let label = if self.kind != "favorites" {
                "No stations here yet."
            } else {
                "No favorites saved yet. The Radio app saves the tuned station."
            };
            items.push(
                MenuItem::new(label, |s: &mut Self, ctx: &mut GameContext| {
                    let text = s.current_text(ctx);
                    ctx.say(&text);
                })
                .help("Nothing to tune on this list."),
            );
        }
        items.push(MenuItem::new("Back", |s: &mut Self, ctx| s.go_back(ctx)).help("Go back."));
        items
    }

    fn handle_extra_key(&mut self, ctx: &mut GameContext, key: Key) -> bool {
        if !self.paged() {
            return false;
        }
        match key {
            Key::PageDown => self.change_page(ctx, true),
            Key::PageUp => self.change_page(ctx, false),
            _ => return false,
        }
        true
    }

    fn announce_entry(&mut self, ctx: &mut GameContext) {
        let rows = self.rows();
        let title = self.menu.title.clone();
        if self.paged() && self.hit_count() > RADIO_SEARCH_PAGE_SIZE {
            // Paged, and said so: a list that quietly stops reads as "that
            // is everything" to someone who cannot see a scrollbar.
            // Each count is a whole sentence, so a language that inflects
            // the noun for the number has the number beside it.
            let count = self.hit_count();
            let page = self.page_text();
            let next_page = ctx
                .bindings
                .menu_moved(MenuCommand::TenForward, TouchForm::Opening);
            ctx.say(&match (self.kind != "search", ctx.touch_hints()) {
                (browse, true) if next_page.is_some() => {
                    let what = if browse { "stations" } else { "matches" };
                    match next_page.as_deref() {
                        Some("") | None => format!("{title}. {count} {what}. {page}"),
                        Some(words) => {
                            format!("{title}. {count} {what}. {page} {words} for the next page.")
                        }
                    }
                }
                (true, false) => {
                    format!("{title}. {count} stations. {page} PageDown for the next page.")
                }
                (false, false) => {
                    format!("{title}. {count} matches. {page} PageDown for the next page.")
                }
                (true, true) => format!(
                    "{title}. {count} stations. {page} Flick right with three fingers for the \
                     next page."
                ),
                (false, true) => format!(
                    "{title}. {count} matches. {page} Flick right with three fingers for the \
                     next page."
                ),
            });
        } else if rows.is_empty() {
            ctx.say(&format!("{title}. Nothing here yet."));
        } else {
            ctx.say(&format!("{title}. {} stations.", rows.len()));
        }
        let current = self.current_text(ctx);
        ctx.say_with(current, Say::queued().review(false));
    }
}

impl_state_for_menu!(RadioStationListState);

/// Type part of a station name; Enter lists the matches.
pub struct RadioSearchEntryState {
    entry: TextEntryCore,
    driving: DriveRef,
    /// The results list was opened from here: coming back from it says
    /// the field and its text, not the whole instruction again.
    from_results: bool,
}

impl RadioSearchEntryState {
    pub fn new(driving: DriveRef) -> Self {
        let mut entry = TextEntryCore::new("Search stations", "Search");
        entry.max_len = 40;
        RadioSearchEntryState {
            entry,
            driving,
            from_results: false,
        }
    }
}

impl TextEntry for RadioSearchEntryState {
    fn entry(&self) -> &TextEntryCore {
        &self.entry
    }

    fn entry_mut(&mut self) -> &mut TextEntryCore {
        &mut self.entry
    }

    fn enter(&mut self, ctx: &mut GameContext) {
        if std::mem::take(&mut self.from_results) {
            ctx.say(&format!("Search stations. {}", self.entry.text()));
            return;
        }
        if let Some(help) = crate::states::text_entry::touch_field_help(ctx) {
            ctx.say(&format!(
                "Search stations. Type part of a name, call sign, or format. {TOUCH_FIELD_HELP}",
                TOUCH_FIELD_HELP = help
            ));
            return;
        }
        ctx.say(
            "Search stations. Type part of a name, call sign, or format, then Enter. Left and \
             Right review the letters, Home and End jump to the ends. Escape cancels.",
        );
    }

    fn confirm(&mut self, ctx: &mut GameContext) {
        let query = self
            .entry
            .text()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if query.is_empty() {
            ctx.audio.play("ui/error");
            ctx.say_with(
                "Type something to search for first.",
                Say::new().review(false),
            );
            return;
        }
        let Some((hits, total)) = self.driving.read(|d| d.radio.search(&query, usize::MAX)) else {
            return;
        };
        if hits.is_empty() {
            ctx.audio.play("ui/error");
            ctx.say_with(
                format!("No stations match {query}."),
                Say::new().review(false),
            );
            return;
        }
        ctx.audio.play("ui/menu_select");
        self.from_results = true;
        let state = RadioStationListState::search(self.driving.clone(), &query, hits, total);
        ctx.push_state(state);
    }
}

impl_state_for_text_entry!(RadioSearchEntryState);

/// The category browser: all stations, or one dial category with its count.
pub struct RadioCategoryState {
    menu: MenuCore<Self>,
    driving: DriveRef,
}

impl RadioCategoryState {
    pub fn new(driving: DriveRef) -> Self {
        RadioCategoryState {
            menu: MenuCore::new("Browse by category")
                .with_intro_help("Enter opens a category. Escape goes back."),
            driving,
        }
    }

    fn open(&mut self, ctx: &mut GameContext, group: Option<i32>, label: &str) {
        let Some(hits) = self.driving.read(|d| d.radio.browse(group)) else {
            return;
        };
        if hits.is_empty() {
            ctx.audio.play("ui/error");
            ctx.say_with(format!("No stations in {label}."), Say::new().review(false));
            return;
        }
        ctx.audio.play("ui/menu_select");
        let state = RadioStationListState::browse(self.driving.clone(), label, hits);
        ctx.push_state(state);
    }
}

impl Menu for RadioCategoryState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let categories = self
            .driving
            .read(|d| d.radio.browse_categories())
            .unwrap_or_default();
        let all: usize = self
            .driving
            .read(|d| d.radio.browse(None).len())
            .unwrap_or(0);
        let _ = ctx;
        let mut items = vec![MenuItem::new(
            format!("All stations: {all}"),
            |s: &mut Self, ctx: &mut GameContext| s.open(ctx, None, "All stations"),
        )
        .help("Every station on the dial. Stations in range list first.")];
        for (group, name, count) in categories {
            items.push(
                MenuItem::new(
                    format!("{name}: {count}"),
                    move |s: &mut Self, ctx: &mut GameContext| s.open(ctx, Some(group), name),
                )
                .help("Enter lists this category. Stations in range list first.")
                .touch_help("Double tap lists this category. Stations in range list first."),
            );
        }
        items.push(MenuItem::new("Back", |s: &mut Self, ctx| s.go_back(ctx)).help("Go back."));
        items
    }
}

impl_state_for_menu!(RadioCategoryState);
