//! The rap pack's one state machine: what the player chose about it, and
//! what is on disk.
//!
//! [`RapPack::next`] is the only place either moves. It returns the
//! [`Effect`]s the game then carries out (save the choice, hash the file,
//! start or stop the download, mount or delete the pack, speak one line),
//! so the rules can be read, and tested, as one table without a game.
//!
//! - **The choice** is saved in settings (`radio_rap_pack`): undecided,
//!   yes or no. The update offer asks only while it is undecided, and
//!   either answer is final there. The Settings row can change it any
//!   time: adding sets yes, removing sets no.
//! - **The download** runs when the choice is yes and the copy on disk is
//!   missing or is not the pinned pack: at startup (so a pack that changed
//!   with an update is replaced without a question) or when the player adds
//!   it. A failed download leaves any installed copy alone.
//! - **Speech**: one line when a download the player started from the
//!   Settings row finishes or fails. A startup download says nothing; the
//!   row shows how it went.

/// What the player chose about the pack.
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
    Downloading {
        done: u64,
        total: u64,
        /// Started from the Settings row, so its end gets one spoken line.
        player_started: bool,
    },
    Installed,
    Failed(Failure),
}

/// What the startup check found in the packs folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskCheck {
    /// The file, the pinned size, and a recorded digest equal to the pin.
    Valid,
    /// The file at the pinned size with no recorded digest: hash it.
    Unrecorded,
    /// A file that is not the pinned pack (an older pack, a cut-off copy).
    Stale,
    Missing,
}

/// Something that happened to the pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The update offer was answered: true for yes.
    OfferAnswered(bool),
    /// The Settings row added the pack.
    Add,
    /// The Settings row removed the pack, or cancelled its download.
    Remove,
    Startup(DiskCheck),
    /// The off-loop hash of an unrecorded copy: true when it is the pin.
    Hashed(bool),
    Progress {
        done: u64,
        total: u64,
    },
    /// The download finished and matched the pin; the file is in place.
    Verified,
    Failed(Failure),
}

/// The one line [`Effect::Announce`] speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    Installed,
    Failed,
}

/// What the game does after a transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// The choice changed: save settings.
    SaveChoice,
    /// Hash the installed copy off the loop, then send [`Event::Hashed`].
    Hash,
    /// Start the download worker.
    Download,
    /// Stop the download worker; its temporary file is removed.
    Cancel,
    /// Point the pack slot at the installed file.
    Mount,
    /// Clear the pack slot, closing the file.
    Unmount,
    /// Delete the installed file and its record (after [`Effect::Unmount`]).
    Delete,
    /// Write the checked digest beside the file.
    RecordDigest,
    Announce(Line),
}

/// The choice and the install, moved only by [`RapPack::next`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RapPack {
    pub choice: Choice,
    pub install: Install,
}

impl RapPack {
    /// A pack as the settings left it, before the startup check.
    pub fn with_choice(choice: Choice) -> Self {
        Self {
            choice,
            install: Install::NotInstalled,
        }
    }

    /// Whether the station can be put on the dial.
    pub fn installed(&self) -> bool {
        self.install == Install::Installed
    }

    /// Whether the update offer should ask.
    pub fn offer_due(&self) -> bool {
        self.choice == Choice::Undecided && !self.installed()
    }

    fn downloading(player_started: bool, total: u64) -> Install {
        Install::Downloading {
            done: 0,
            total,
            player_started,
        }
    }

    /// Apply `event`. `total` is the pinned size a new download expects.
    pub fn next(self, event: Event, total: u64) -> (Self, Vec<Effect>) {
        use Effect::*;
        let mut next = self;
        let mut effects = Vec::new();
        let choose = |next: &mut Self, effects: &mut Vec<Effect>, choice: Choice| {
            if next.choice != choice {
                next.choice = choice;
                effects.push(SaveChoice);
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
            Event::Add => match self.install {
                Install::Installed | Install::Checking | Install::Downloading { .. } => {}
                Install::NotInstalled | Install::Failed(_) => {
                    choose(&mut next, &mut effects, Choice::Yes);
                    next.install = Self::downloading(true, total);
                    effects.push(Download);
                }
            },
            Event::Remove => {
                choose(&mut next, &mut effects, Choice::No);
                match self.install {
                    Install::Downloading { .. } => effects.push(Cancel),
                    Install::Installed => effects.extend([Unmount, Delete]),
                    Install::Checking | Install::NotInstalled | Install::Failed(_) => {
                        effects.push(Delete)
                    }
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
                (DiskCheck::Unrecorded, _) => {
                    next.install = Install::Checking;
                    effects.push(Hash);
                }
                (DiskCheck::Stale | DiskCheck::Missing, Choice::Yes) => {
                    next.install = Self::downloading(false, total);
                    effects.push(Download);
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
                        next.install = Self::downloading(false, total);
                        effects.push(Download);
                    } else {
                        next.install = Install::NotInstalled;
                    }
                }
            }
            Event::Progress { done, total } => {
                if let Install::Downloading { player_started, .. } = self.install {
                    next.install = Install::Downloading {
                        done,
                        total,
                        player_started,
                    };
                }
            }
            Event::Verified => {
                if let Install::Downloading { player_started, .. } = self.install {
                    next.install = Install::Installed;
                    effects.push(Mount);
                    if player_started {
                        effects.push(Announce(Line::Installed));
                    }
                }
            }
            Event::Failed(why) => match self.install {
                Install::Downloading { player_started, .. } => {
                    next.install = Install::Failed(why);
                    if player_started {
                        effects.push(Announce(Line::Failed));
                    }
                }
                Install::Checking => next.install = Install::Failed(why),
                _ => {}
            },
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
            Install::Downloading { done, total, .. } => {
                format!("downloading {done} of {total} bytes")
            }
            Install::Installed => "installed".to_string(),
            Install::Failed(Failure::Network) => "failed: network".to_string(),
            Install::Failed(Failure::Digest) => "failed: digest".to_string(),
            Install::Failed(Failure::Disk) => "failed: disk".to_string(),
        };
        format!("choice={choice} install={install}")
    }

    /// The download's progress as a whole percent, while one runs.
    pub fn percent(&self) -> Option<u64> {
        match self.install {
            Install::Downloading { done, total, .. } if total > 0 => {
                Some((done.min(total) * 100) / total)
            }
            Install::Downloading { .. } => Some(0),
            _ => None,
        }
    }
}
