//! A station pack's state machine: what the player chose about it, and what
//! is on disk; and [`Packs`], which runs one machine per pack and lets one
//! download run at a time.
//!
//! [`PackState::next`] moves one pack and [`Packs::next`] moves the set;
//! nothing else moves either. Each returns the [`Effect`]s the game then
//! carries out (save the choice, hash the file, start or stop a download,
//! mount, swap or delete the pack, speak one line), so the rules read, and
//! test, as one table without a game.
//!
//! - **The choice** is saved per pack: undecided, yes or no. The Sticky's
//!   update offer asks only while its choice is undecided. The Settings
//!   row changes it any time: adding sets yes, removing sets no.
//! - **One download at a time.** A pack added while another downloads waits
//!   in [`Install::Queued`] and starts when the slot frees, in the order
//!   the packs were queued. Removing a queued pack takes it out and says
//!   nothing.
//! - **The download** runs when the choice is yes and the copy on disk is
//!   missing or is not the pinned pack: at startup (so a pack that changed
//!   with an update is replaced without a question) or when the player adds
//!   it. A failed download leaves any installed copy alone.
//! - **An update keeps the old copy playing.** A copy that opens as a pack
//!   but is not the pin stays mounted while its replacement downloads
//!   ([`Install::Updating`]); the verified file then takes its place. A
//!   failed update leaves the old copy mounted, and the next start tries
//!   again.
//! - **Speech**: one line when a download the player started from its row
//!   finishes or fails, and one line for a whole Download all batch when
//!   its last pack ends. A startup download or an update says nothing.

use super::RadioPack;

/// What the player chose about a pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Choice {
    /// Never asked, or never answered.
    #[default]
    Undecided,
    Yes,
    No,
}

impl Choice {
    /// The value saved in settings.
    pub fn as_setting(self) -> &'static str {
        match self {
            Self::Undecided => "",
            Self::Yes => "yes",
            Self::No => "no",
        }
    }

    /// Read the saved value; anything unknown is undecided.
    pub fn from_setting(value: &str) -> Self {
        match value {
            "yes" => Self::Yes,
            "no" => Self::No,
            _ => Self::Undecided,
        }
    }
}

/// Why a download or a check did not end with the pack installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The server could not be reached, refused, or the connection dropped.
    Network,
    /// The bytes that arrived are not the pinned pack.
    Digest,
    /// The packs folder could not be written.
    Disk,
}

/// What is on disk, as the game knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Install {
    #[default]
    NotInstalled,
    /// A copy with no recorded digest is being hashed, off the game loop.
    Checking,
    /// Waiting for another pack's download to end.
    Queued {
        /// Started from a Settings row.
        player_started: bool,
        /// Started by Download all.
        batch: bool,
        /// An outdated copy is installed and mounted; this is its update.
        update: bool,
    },
    Downloading {
        done: u64,
        total: u64,
        /// Started from the Settings row, so its end gets one spoken line.
        player_started: bool,
        /// Part of a Download all batch, which gets one line at its end.
        batch: bool,
    },
    /// An outdated copy plays while its replacement downloads.
    Updating {
        done: u64,
        total: u64,
    },
    Installed,
    /// The older copy still plays after a failed update.
    InstalledStale,
    Failed(Failure),
}

/// What the startup check found in the packs folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskCheck {
    /// The file, the pinned size, and a recorded digest equal to the pin.
    Valid,
    /// The file at the pinned size with no recorded digest: hash it.
    Unrecorded,
    /// A file that will not open as a pack (a cut-off copy).
    Stale,
    /// A file that opens as a pack but is not the pinned one: an older
    /// pack, kept playing while the pinned one downloads.
    Outdated,
    Missing,
}

/// Something that happened to a pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The update offer was answered: true for yes.
    OfferAnswered(bool),
    /// The Settings list added the pack; `batch` when Download all did.
    Add {
        batch: bool,
    },
    /// The Settings row removed the pack, or cancelled its download.
    Remove,
    Startup(DiskCheck),
    /// The off-loop hash of an unrecorded copy: true when it is the pin.
    Hashed(bool),
    Progress {
        done: u64,
        total: u64,
    },
    /// The download finished and matched the pin; the file is in place
    /// (an update's file is beside the pack, waiting for the swap).
    Verified,
    Failed(Failure),
    /// The download slot is free: a queued pack starts.
    SlotFree,
}

/// The line [`Effect::Announce`] speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    Installed,
    Failed,
    /// A Download all batch ended; `failed` packs did not download.
    BatchDone {
        failed: u32,
    },
}

/// What the game does after a transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// The choice changed: save settings.
    SaveChoice,
    /// Hash the installed copy off the loop, then send [`Event::Hashed`].
    Hash,
    /// Start a download that puts the pack in place.
    Download,
    /// Start a download that leaves the pack beside the mounted copy.
    Update,
    /// Stop the download worker; its temporary file is removed.
    Cancel,
    /// Point the pack slot at the installed file.
    Mount,
    /// Clear the pack slot, closing the file.
    Unmount,
    /// Move a verified update over the installed file (after
    /// [`Effect::Unmount`]).
    Swap,
    /// Delete the installed file and its record (after [`Effect::Unmount`]).
    Delete,
    /// Write the checked digest beside the file.
    RecordDigest,
    Announce(Line),
}

/// One pack's choice and install, moved only by [`PackState::next`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PackState {
    pub choice: Choice,
    pub install: Install,
}

impl PackState {
    /// A pack as the settings left it, before the startup check.
    pub fn with_choice(choice: Choice) -> Self {
        Self {
            choice,
            install: Install::NotInstalled,
        }
    }

    /// Whether the pack's stations can be put on the dial: a copy is
    /// mounted (an update in flight keeps the old one).
    pub fn installed(&self) -> bool {
        matches!(
            self.install,
            Install::Installed
                | Install::InstalledStale
                | Install::Updating { .. }
                | Install::Queued { update: true, .. }
        )
    }

    /// Whether this pack holds the download slot.
    pub fn downloading(&self) -> bool {
        matches!(
            self.install,
            Install::Downloading { .. } | Install::Updating { .. }
        )
    }

    /// Whether the pack waits for the slot.
    pub fn queued(&self) -> bool {
        matches!(self.install, Install::Queued { .. })
    }

    /// Whether Download all would add it: nothing installed, queued or
    /// downloading.
    pub fn addable(&self) -> bool {
        matches!(self.install, Install::NotInstalled | Install::Failed(_))
    }

    /// Whether the pack is part of a Download all batch still running.
    pub fn in_batch(&self) -> bool {
        matches!(
            self.install,
            Install::Queued { batch: true, .. } | Install::Downloading { batch: true, .. }
        )
    }

    /// Whether the update offer should ask.
    pub fn offer_due(&self) -> bool {
        self.choice == Choice::Undecided && !self.installed()
    }

    fn download_or_wait(player_started: bool, batch: bool, total: u64, busy: bool) -> Install {
        if busy {
            Install::Queued {
                player_started,
                batch,
                update: false,
            }
        } else {
            Install::Downloading {
                done: 0,
                total,
                player_started,
                batch,
            }
        }
    }

    /// Apply `event`. `total` is the pinned size a new download expects;
    /// `busy` is whether another pack holds the download slot.
    pub fn next(self, event: Event, total: u64, busy: bool) -> (Self, Vec<Effect>) {
        use Effect::*;
        let mut next = self;
        let mut effects = Vec::new();
        let choose = |next: &mut Self, effects: &mut Vec<Effect>, choice: Choice| {
            if next.choice != choice {
                next.choice = choice;
                effects.push(SaveChoice);
            }
        };
        // A new download, or a wait for the slot.
        let fetch = |next: &mut Self, effects: &mut Vec<Effect>, player: bool, batch: bool| {
            next.install = Self::download_or_wait(player, batch, total, busy);
            if !busy {
                effects.push(Download);
            }
        };
        match event {
            Event::OfferAnswered(yes) => {
                // Asked once: an answer that arrives after a choice is made
                // changes nothing.
                if self.choice == Choice::Undecided {
                    choose(
                        &mut next,
                        &mut effects,
                        if yes { Choice::Yes } else { Choice::No },
                    );
                }
            }
            Event::Add { batch } => {
                if self.addable() {
                    choose(&mut next, &mut effects, Choice::Yes);
                    fetch(&mut next, &mut effects, true, batch);
                }
            }
            Event::Remove => {
                choose(&mut next, &mut effects, Choice::No);
                match self.install {
                    Install::Downloading { .. } => effects.push(Cancel),
                    Install::Updating { .. } => effects.extend([Cancel, Unmount, Delete]),
                    Install::Installed
                    | Install::InstalledStale
                    | Install::Queued { update: true, .. } => effects.extend([Unmount, Delete]),
                    Install::Queued { .. }
                    | Install::Checking
                    | Install::NotInstalled
                    | Install::Failed(_) => effects.push(Delete),
                }
                next.install = Install::NotInstalled;
            }
            Event::Startup(check) => match (check, self.choice) {
                (DiskCheck::Missing, Choice::No | Choice::Undecided) => {}
                (_, Choice::No) => effects.push(Delete),
                (DiskCheck::Valid, _) => {
                    // A copy put there by hand counts as a yes.
                    choose(&mut next, &mut effects, Choice::Yes);
                    next.install = Install::Installed;
                    effects.push(Mount);
                }
                (DiskCheck::Outdated, _) => {
                    choose(&mut next, &mut effects, Choice::Yes);
                    effects.push(Mount);
                    if busy {
                        next.install = Install::Queued {
                            player_started: false,
                            batch: false,
                            update: true,
                        };
                    } else {
                        next.install = Install::Updating { done: 0, total };
                        effects.push(Update);
                    }
                }
                (DiskCheck::Unrecorded, _) => {
                    next.install = Install::Checking;
                    effects.push(Hash);
                }
                (DiskCheck::Stale | DiskCheck::Missing, Choice::Yes) => {
                    fetch(&mut next, &mut effects, false, false);
                }
                (DiskCheck::Stale, Choice::Undecided) => {}
            },
            Event::Hashed(matches) => {
                if self.install == Install::Checking {
                    if matches {
                        choose(&mut next, &mut effects, Choice::Yes);
                        next.install = Install::Installed;
                        effects.extend([RecordDigest, Mount]);
                    } else if self.choice == Choice::Yes {
                        fetch(&mut next, &mut effects, false, false);
                    } else {
                        next.install = Install::NotInstalled;
                    }
                }
            }
            Event::Progress { done, total } => match self.install {
                Install::Downloading {
                    player_started,
                    batch,
                    ..
                } => {
                    next.install = Install::Downloading {
                        done,
                        total,
                        player_started,
                        batch,
                    };
                }
                Install::Updating { .. } => next.install = Install::Updating { done, total },
                _ => {}
            },
            Event::Verified => match self.install {
                Install::Downloading {
                    player_started,
                    batch,
                    ..
                } => {
                    next.install = Install::Installed;
                    effects.push(Mount);
                    if player_started && !batch {
                        effects.push(Announce(Line::Installed));
                    }
                }
                Install::Updating { .. } => {
                    next.install = Install::Installed;
                    effects.extend([Unmount, Swap, Mount]);
                }
                _ => {}
            },
            Event::Failed(why) => match self.install {
                Install::Downloading {
                    player_started,
                    batch,
                    ..
                } => {
                    next.install = Install::Failed(why);
                    if player_started && !batch {
                        effects.push(Announce(Line::Failed));
                    }
                }
                // The old copy keeps playing; the next start tries again.
                Install::Updating { .. } => next.install = Install::InstalledStale,
                Install::Checking => next.install = Install::Failed(why),
                _ => {}
            },
            Event::SlotFree => {
                if let Install::Queued {
                    player_started,
                    batch,
                    update,
                } = self.install
                {
                    if update {
                        next.install = Install::Updating { done: 0, total };
                        effects.push(Update);
                    } else {
                        next.install = Install::Downloading {
                            done: 0,
                            total,
                            player_started,
                            batch,
                        };
                        effects.push(Download);
                    }
                }
            }
        }
        (next, effects)
    }

    /// For the agent server's `status`: `choice=<..> install=<..>`.
    pub fn status(&self) -> String {
        let choice = match self.choice {
            Choice::Undecided => "undecided",
            Choice::Yes => "yes",
            Choice::No => "no",
        };
        let install = match self.install {
            Install::NotInstalled => "not installed".to_string(),
            Install::Checking => "checking".to_string(),
            Install::Queued { update: true, .. } => "waiting to update".to_string(),
            Install::Queued { .. } => "waiting".to_string(),
            Install::Downloading { done, total, .. } => {
                format!("downloading {done} of {total} bytes")
            }
            Install::Updating { done, total } => format!("updating {done} of {total} bytes"),
            Install::Installed | Install::InstalledStale => "installed".to_string(),
            Install::Failed(Failure::Network) => "failed: network".to_string(),
            Install::Failed(Failure::Digest) => "failed: digest".to_string(),
            Install::Failed(Failure::Disk) => "failed: disk".to_string(),
        };
        format!("choice={choice} install={install}")
    }

    /// The download's progress as a whole percent, while one runs.
    pub fn percent(&self) -> Option<u64> {
        match self.install {
            Install::Downloading { done, total, .. } | Install::Updating { done, total }
                if total > 0 =>
            {
                Some((done.min(total) * 100) / total)
            }
            Install::Downloading { .. } | Install::Updating { .. } => Some(0),
            _ => None,
        }
    }
}

/// Every pack's machine, the queue of packs waiting for the download slot,
/// and the running Download all batch. Moved only by [`Packs::next`] and
/// [`Packs::add_all`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Packs {
    states: [PackState; super::RadioPack::ALL.len()],
    /// Packs waiting for the slot, first come first served.
    queue: Vec<RadioPack>,
    /// Packs of the running batch that ended, and how many failed.
    batch_ended: u32,
    batch_failed: u32,
}

impl Packs {
    pub fn get(&self, pack: RadioPack) -> PackState {
        self.states[pack.index()]
    }

    /// Set one pack's state outright: the startup choices, before any
    /// event, and nothing else.
    pub fn reset(&mut self, pack: RadioPack, state: PackState) {
        self.states[pack.index()] = state;
        self.queue.retain(|queued| *queued != pack);
    }

    /// The packs waiting for the slot, in the order they will start.
    pub fn queue(&self) -> &[RadioPack] {
        &self.queue
    }

    fn busy_except(&self, pack: RadioPack) -> bool {
        RadioPack::ALL
            .iter()
            .any(|other| *other != pack && self.states[other.index()].downloading())
    }

    /// Apply `event` to `pack`. `total` gives each pack's pinned size.
    /// Returns every pack's effects, in the order to carry them out: the
    /// event's own, then a queued pack starting when the slot frees, then
    /// the batch's line when its last pack ended.
    pub fn next(
        &mut self,
        pack: RadioPack,
        event: Event,
        total: &dyn Fn(RadioPack) -> u64,
    ) -> Vec<(RadioPack, Effect)> {
        let batch_running = self.batch_running();
        let mut out = self.step(pack, event, total);
        // The slot freed: the first queued pack starts.
        while !RadioPack::ALL
            .iter()
            .any(|p| self.states[p.index()].downloading())
        {
            let Some(first) = self.queue.first().copied() else {
                break;
            };
            out.extend(self.step(first, Event::SlotFree, total));
            if self.queue.first() == Some(&first) {
                self.queue.remove(0); // a pack no longer queued
            }
        }
        if batch_running && !self.batch_running() && self.batch_ended > 0 {
            out.push((
                pack,
                Effect::Announce(Line::BatchDone {
                    failed: self.batch_failed,
                }),
            ));
            self.batch_ended = 0;
            self.batch_failed = 0;
        }
        if !self.batch_running() {
            self.batch_ended = 0;
            self.batch_failed = 0;
        }
        out
    }

    /// Download all: add every pack in `packs` that has nothing installed,
    /// queued or downloading. The first starts; the rest wait.
    pub fn add_all(
        &mut self,
        packs: &[RadioPack],
        total: &dyn Fn(RadioPack) -> u64,
    ) -> Vec<(RadioPack, Effect)> {
        let mut out = Vec::new();
        for pack in packs {
            if self.states[pack.index()].addable() {
                out.extend(self.next(*pack, Event::Add { batch: true }, total));
            }
        }
        out
    }

    fn batch_running(&self) -> bool {
        self.states.iter().any(PackState::in_batch)
    }

    fn step(
        &mut self,
        pack: RadioPack,
        event: Event,
        total: &dyn Fn(RadioPack) -> u64,
    ) -> Vec<(RadioPack, Effect)> {
        let before = self.states[pack.index()];
        let busy = self.busy_except(pack);
        let (after, effects) = before.next(event, total(pack), busy);
        self.states[pack.index()] = after;
        if before.in_batch() && matches!(after.install, Install::Installed) {
            self.batch_ended += 1;
        }
        if before.in_batch() && matches!(after.install, Install::Failed(_)) {
            self.batch_ended += 1;
            self.batch_failed += 1;
        }
        if after.queued() {
            if !self.queue.contains(&pack) {
                self.queue.push(pack);
            }
        } else {
            self.queue.retain(|queued| *queued != pack);
        }
        effects.into_iter().map(|effect| (pack, effect)).collect()
    }

    /// For the agent server's `status`: one `slug: choice=.. install=..`
    /// per pack in `packs`.
    pub fn status(&self, packs: &[RadioPack]) -> String {
        packs
            .iter()
            .map(|pack| format!("{}: {}", pack.slug(), self.get(*pack).status()))
            .collect::<Vec<_>>()
            .join("; ")
    }
}
