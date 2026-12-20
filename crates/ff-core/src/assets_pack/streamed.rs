//! A pack read from disk one entry at a time.
//!
//! `music.pak` and the radio station packs are hundreds of megabytes of Ogg
//! Opus, so unlike `sounds.pak` they are never read into memory. Opening a
//! [`StreamedPack`] reads only the zip directory at the file's end. Each
//! clip is read and unmasked from its own offset when it is played, so a
//! 15-minute Channel 3000 programme costs its own few megabytes for as long
//! as it plays. `music.pak` is opened at startup (the title theme needs
//! it); a station pack's slot (see [`super::optional`]) opens its file on
//! the first clip asked for.
//!
//! The format is the same FFPK as the other packs (magic, then a zip
//! XOR-masked with the repeating key, see [`super::mask_in_place`]); the
//! mask is a pure function of the byte offset, which is what lets a reader
//! unmask any slice of the file without the bytes before it.

use std::collections::HashSet;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Mutex;

use zip::ZipArchive;

use super::{PackError, PACK_MAGIC, XOR_KEY};

/// The pack file seen through the mask: offset 0 is the first byte after
/// [`PACK_MAGIC`], and every byte read comes back unmasked.
struct MaskedFile {
    inner: BufReader<File>,
    /// Where the next read starts, in payload offsets.
    pos: u64,
}

impl MaskedFile {
    const BASE: u64 = PACK_MAGIC.len() as u64;
    /// Read-ahead per system call. A track is read start to finish in one
    /// go, so a larger buffer means fewer calls for the same bytes.
    const READ_AHEAD: usize = 256 * 1024;
}

impl Read for MaskedFile {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        // One division per read, not per byte: a music track is megabytes.
        let mut key = (self.pos % XOR_KEY.len() as u64) as usize;
        for byte in &mut buf[..n] {
            *byte ^= XOR_KEY[key];
            key += 1;
            if key == XOR_KEY.len() {
                key = 0;
            }
        }
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for MaskedFile {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let file_pos = match to {
            SeekFrom::Start(offset) => self.inner.seek(SeekFrom::Start(offset + Self::BASE))?,
            SeekFrom::End(delta) => self.inner.seek(SeekFrom::End(delta))?,
            SeekFrom::Current(delta) => self.inner.seek(SeekFrom::Current(delta))?,
        };
        if file_pos < Self::BASE {
            // Inside the magic: not part of the zip. Put the file back on
            // the payload's first byte rather than leave it there.
            self.inner.seek(SeekFrom::Start(Self::BASE))?;
            self.pos = 0;
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "seek before the start of the pack payload",
            ));
        }
        self.pos = file_pos - Self::BASE;
        Ok(self.pos)
    }
}

/// A masked pack read entry by entry from its file.
pub struct StreamedPack {
    archive: Mutex<ZipArchive<MaskedFile>>,
    /// Entry names in archive order, and the same names for lookups.
    names: Vec<String>,
    name_set: HashSet<String>,
}

impl StreamedPack {
    /// Open `path`: check the magic, then read the zip directory only.
    pub fn open(path: &Path) -> Result<Self, PackError> {
        let mut file = File::open(path)?;
        let mut magic = [0u8; PACK_MAGIC.len()];
        if file.read_exact(&mut magic).is_err() || &magic != PACK_MAGIC {
            return Err(PackError::NotAPack(path.to_path_buf()));
        }
        let masked = MaskedFile {
            inner: BufReader::with_capacity(MaskedFile::READ_AHEAD, file),
            pos: 0,
        };
        let archive = super::archive::open_pack_archive(masked)?;
        let names = archive
            .file_names()
            .map(|name| name.map(|name| name.into_owned()))
            .collect::<Result<Vec<String>, _>>()?;
        let name_set = names.iter().cloned().collect();
        Ok(Self {
            archive: Mutex::new(archive),
            names,
            name_set,
        })
    }

    pub fn names(&self) -> Vec<String> {
        self.names.clone()
    }

    pub fn has(&self, name: &str) -> bool {
        self.name_set.contains(name)
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// One entry's bytes, or `None` when the pack lacks it or it is
    /// damaged (that clip is lost, not the pack).
    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        if !self.has(name) {
            return None;
        }
        let mut archive = self.archive.lock().unwrap_or_else(|e| e.into_inner());
        let result = archive
            .by_name(name)
            .map_err(PackError::from)
            .and_then(|mut entry| {
                let mut data = Vec::with_capacity(entry.size() as usize);
                entry.read_to_end(&mut data)?;
                Ok(data)
            });
        match result {
            Ok(data) => Some(data),
            Err(err) => {
                log::warn!("Damaged entry in streamed pack: {name} ({err})");
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{write_pack, CombinedPack, PackLoader};
    use super::*;
    use std::path::PathBuf;

    /// A small Channel 3000 pack built here, never the real 110 MB one:
    /// two clips under `c3k/`, one long enough to cross many mask cycles.
    fn fixture_pack(tmp: &Path) -> (PathBuf, Vec<u8>) {
        let src = tmp.join("c3k_src");
        std::fs::create_dir_all(src.join("c3k")).unwrap();
        let long: Vec<u8> = (0..20_000u32).map(|i| (i * 7 % 251) as u8).collect();
        std::fs::write(src.join("c3k").join("day_weigh_in_01.opus"), &long).unwrap();
        std::fs::write(src.join("c3k").join("id_channel3000_01.opus"), b"ident").unwrap();
        let out = write_pack(&src, &tmp.join("channel3000.pak"), None, None).unwrap();
        (out, long)
    }

    fn sounds_pack(tmp: &Path) -> PathBuf {
        let src = tmp.join("sounds_src");
        std::fs::create_dir_all(src.join("ui")).unwrap();
        std::fs::write(src.join("ui").join("menu_select.ogg"), b"menu select").unwrap();
        write_pack(&src, &tmp.join("sounds.pak"), None, None).unwrap()
    }

    #[test]
    fn a_streamed_pack_reads_what_the_writer_packed() {
        let tmp = tempfile::tempdir().unwrap();
        let (path, long) = fixture_pack(tmp.path());
        let pack = StreamedPack::open(&path).unwrap();
        assert_eq!(pack.len(), 2);
        assert_eq!(pack.read("c3k/day_weigh_in_01.opus").unwrap(), long);
        assert_eq!(pack.read("c3k/id_channel3000_01.opus").unwrap(), b"ident");
        assert!(pack.read("c3k/not_there.opus").is_none());
        // Out of order, and twice: every read seeks to its own entry.
        assert_eq!(pack.read("c3k/day_weigh_in_01.opus").unwrap(), long);
    }

    #[test]
    fn a_file_that_is_not_a_pack_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("channel3000.pak");
        std::fs::write(&path, b"PK\x03\x04 a plain zip").unwrap();
        assert!(matches!(
            StreamedPack::open(&path),
            Err(PackError::NotAPack(_))
        ));
    }

    #[test]
    fn a_c3k_clip_reads_from_its_slot_once_pointed_and_is_absent_after_a_clear() {
        use crate::assets_pack::PackSlot;
        use crate::radio_packs::RadioPack;
        let tmp = tempfile::tempdir().unwrap();
        let (c3k, long) = fixture_pack(tmp.path());
        let sounds = sounds_pack(tmp.path());
        let slot = std::sync::Arc::new(PackSlot::for_pack(RadioPack::Channel3000));
        assert_eq!(slot.prefix(), "c3k/");
        let loader = PackLoader::new(&sounds, tmp.path().join("no_music.pak"))
            .with_optional(std::sync::Arc::clone(&slot));
        let combined = loader.open().unwrap();
        // Not installed: absent, and nothing is opened.
        assert!(combined.read("c3k/day_weigh_in_01.opus").is_none());
        assert!(!combined.has("c3k/id_channel3000_01.opus"));
        assert_eq!(slot.opens(), 0);
        // Startup, the menus and every other sound leave the pack shut.
        slot.point(&c3k);
        assert_eq!(combined.read("ui/menu_select.ogg").unwrap(), b"menu select");
        let _ = combined.names();
        assert!(!slot.is_open());
        // Tuning in: the first clip opens it, once.
        assert_eq!(combined.read("c3k/day_weigh_in_01.opus").unwrap(), long);
        assert!(combined.has("c3k/id_channel3000_01.opus"));
        assert_eq!(slot.opens(), 1);
        // Removed: absent again, and the file can go.
        slot.clear();
        assert!(combined.read("c3k/day_weigh_in_01.opus").is_none());
        std::fs::remove_file(&c3k).unwrap();
        // The sounds side is untouched.
        assert_eq!(combined.read("ui/menu_select.ogg").unwrap(), b"menu select");
    }

    #[test]
    fn c3k_names_never_reach_the_sounds_pack() {
        // Without Channel 3000's slot, a c3k name is absent even if some
        // other pack happened to carry it.
        let tmp = tempfile::tempdir().unwrap();
        let (c3k, _) = fixture_pack(tmp.path());
        let combined = CombinedPack::new(
            Some(std::sync::Arc::new(
                super::super::SoundPack::open(&c3k).unwrap(),
            )),
            None,
        );
        assert!(combined.read("c3k/id_channel3000_01.opus").is_none());
    }
}
