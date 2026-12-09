use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

const CURRENT: &str = "ios-crash.current";
const PENDING: &str = "ios-crash.pending";

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Crash {
    Panic = b'P',
    FatalError = b'F',
    // Written by the native signal handler.
    Signal = b'S',
}

impl Crash {
    fn matches(byte: u8) -> bool {
        [Self::Panic, Self::FatalError, Self::Signal]
            .iter()
            .any(|&kind| byte == kind as u8)
    }
}

struct Evidence {
    current: File,
    // Keep unoffered evidence separate so acknowledging it can't erase a
    // crash from this process, and a silent prewarm can't lose it.
    pending: Option<PathBuf>,
}

impl Evidence {
    fn prepare(data_dir: &Path, build: &[u8]) -> io::Result<Self> {
        fs::create_dir_all(data_dir)?;
        let current = data_dir.join(CURRENT);
        let pending = data_dir.join(PENDING);
        if noted(&current, build)? {
            fs::rename(&current, &pending)?;
        }
        let pending = if noted(&pending, build)? {
            Some(pending)
        } else {
            remove_if_present(&pending)?;
            None
        };
        fs::write(&current, build)?;
        Ok(Self {
            current: OpenOptions::new().append(true).open(current)?,
            pending,
        })
    }

    fn acknowledge(&self) -> io::Result<()> {
        if let Some(path) = &self.pending {
            remove_if_present(path)?;
        }
        Ok(())
    }
}

fn noted(path: &Path, build: &[u8]) -> io::Result<bool> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err),
    };
    let mut prefix = Vec::with_capacity(build.len() + 1);
    file.take((build.len() + 1) as u64)
        .read_to_end(&mut prefix)?;
    Ok(prefix.len() == build.len() + 1
        && prefix.starts_with(build)
        && Crash::matches(prefix[build.len()]))
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

#[cfg(target_os = "ios")]
pub(crate) mod native {
    use std::io::Write;
    use std::os::fd::AsRawFd;
    use std::path::Path;
    use std::sync::OnceLock;

    use super::{Crash, Evidence};

    static EVIDENCE: OnceLock<Evidence> = OnceLock::new();

    extern "C" {
        fn ff_crash_build(buffer: *mut u8, capacity: usize) -> usize;
        fn ff_crash_install(fd: i32);
        fn ff_crash_app_active() -> i32;
    }

    pub(crate) fn begin(data_dir: &Path) -> bool {
        if EVIDENCE.get().is_some() {
            return false;
        }
        let mut build = [0; 256];
        // SAFETY: main thread, with a writable buffer of the given size.
        let len = unsafe { ff_crash_build(build.as_mut_ptr(), build.len()) };
        let Some(build) = build.get(..len).filter(|build| !build.is_empty()) else {
            log::warn!("iOS crash evidence: bundle version is unavailable");
            return false;
        };
        let evidence = match Evidence::prepare(data_dir, build) {
            Ok(evidence) => evidence,
            Err(err) => {
                log::warn!("iOS crash evidence: {err}");
                return false;
            }
        };
        let pending = evidence.pending.is_some();
        if EVIDENCE.set(evidence).is_ok() {
            if let Some(evidence) = EVIDENCE.get() {
                // SAFETY: this append-only descriptor lives until process exit.
                unsafe { ff_crash_install(evidence.current.as_raw_fd()) };
            }
        }
        pending
    }

    pub(crate) fn record(crash: Crash) {
        if let Some(evidence) = EVIDENCE.get() {
            if let Err(err) = (&evidence.current).write_all(&[crash as u8]) {
                log::warn!("iOS crash evidence: {err}");
            }
        }
    }

    pub(crate) fn acknowledge_when_active() -> bool {
        // SAFETY: called by the menu on the main thread; no arguments.
        if unsafe { ff_crash_app_active() } == 0 {
            return false;
        }
        if let Some(evidence) = EVIDENCE.get() {
            if let Err(err) = evidence.acknowledge() {
                log::warn!("iOS crash evidence: could not clear the offer: {err}");
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const BUILD: &[u8] = b"FFCrash1\n1.9.8\n42\n";

    #[test]
    fn a_legacy_running_marker_and_silent_ends_are_not_crashes() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(super::super::SESSION_MARKER), "running").unwrap();
        for _ in 0..3 {
            let run = Evidence::prepare(dir.path(), BUILD).unwrap();
            assert!(run.pending.is_none());
        }
        fs::write(dir.path().join(CURRENT), [BUILD, b"?" as &[u8]].concat()).unwrap();
        assert!(Evidence::prepare(dir.path(), BUILD)
            .unwrap()
            .pending
            .is_none());
    }

    #[test]
    fn real_crash_evidence_waits_until_the_player_can_be_offered_a_report() {
        for crash in [Crash::Panic, Crash::FatalError, Crash::Signal] {
            let dir = tempfile::tempdir().unwrap();
            let mut run = Evidence::prepare(dir.path(), BUILD).unwrap();
            run.current.write_all(&[crash as u8]).unwrap();
            drop(run);

            // iOS can discard an unseen launch without showing its menu.
            let prewarmed = Evidence::prepare(dir.path(), BUILD).unwrap();
            assert!(prewarmed.pending.is_some());
            drop(prewarmed);

            let reopened = Evidence::prepare(dir.path(), BUILD).unwrap();
            assert!(reopened.pending.is_some());
            // A new crash must survive acknowledging the old offer.
            (&reopened.current).write_all(&[crash as u8]).unwrap();
            reopened.acknowledge().unwrap();
            drop(reopened);
            let next = Evidence::prepare(dir.path(), BUILD).unwrap();
            assert!(next.pending.is_some());
            next.acknowledge().unwrap();
            drop(next);
            assert!(Evidence::prepare(dir.path(), BUILD)
                .unwrap()
                .pending
                .is_none());
        }
    }

    #[test]
    fn neither_persisted_nor_current_evidence_crosses_a_version_change() {
        for new_build in [b"FFCrash1\n1.9.9\n42\n" as &[u8], b"FFCrash1\n1.9.8\n43\n"] {
            let dir = tempfile::tempdir().unwrap();
            fs::write(dir.path().join(PENDING), [BUILD, b"P" as &[u8]].concat()).unwrap();
            fs::write(dir.path().join(CURRENT), [BUILD, b"S" as &[u8]].concat()).unwrap();
            assert!(Evidence::prepare(dir.path(), new_build)
                .unwrap()
                .pending
                .is_none());
            assert!(Evidence::prepare(dir.path(), BUILD)
                .unwrap()
                .pending
                .is_none());
        }
    }
}
