//! Cutting one pack into several without touching its entries.
//!
//! The station packs were cut from `music.pak`: [`split_pack`] opens a pack,
//! asks `route` which output each entry belongs in, and copies the entry's
//! compressed bytes and header across unchanged, so a clip in a station
//! pack is byte for byte the clip that was in `music.pak`. Entries are
//! written in name order, so the same source always gives the same files.

use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use zip::ZipWriter;

use super::{archive, mask_in_place, PackError, PACK_MAGIC};

/// Why a cut stopped.
#[derive(Debug)]
pub enum SplitError {
    Pack(PackError),
    /// `route` refused an entry, with its reason.
    Unrouted {
        name: String,
        reason: String,
    },
    /// `route` named an output that does not exist.
    NoSuchOutput {
        name: String,
        index: usize,
    },
    /// An output that no entry went to.
    EmptyOutput(PathBuf),
}

impl std::fmt::Display for SplitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Pack(err) => write!(f, "{err}"),
            Self::Unrouted { name, reason } => write!(f, "{name}: {reason}"),
            Self::NoSuchOutput { name, index } => {
                write!(f, "{name} was sent to output {index}, which does not exist")
            }
            Self::EmptyOutput(path) => write!(f, "nothing went into {}", path.display()),
        }
    }
}

impl std::error::Error for SplitError {}

impl From<PackError> for SplitError {
    fn from(err: PackError) -> Self {
        Self::Pack(err)
    }
}

impl From<std::io::Error> for SplitError {
    fn from(err: std::io::Error) -> Self {
        Self::Pack(err.into())
    }
}

impl From<zip::result::ZipError> for SplitError {
    fn from(err: zip::result::ZipError) -> Self {
        Self::Pack(err.into())
    }
}

/// Cut the pack at `source` into `outputs`. `route` gives each entry name
/// the index of its output, or a reason it has none, which stops the cut.
/// Returns the names each output received, in output order. Nothing is
/// written unless every entry has a home and every output gets one.
pub fn split_pack(
    source: &Path,
    outputs: &[PathBuf],
    route: &dyn Fn(&str) -> Result<usize, String>,
) -> Result<Vec<Vec<String>>, SplitError> {
    let raw = std::fs::read(source)?;
    if !raw.starts_with(PACK_MAGIC) {
        return Err(PackError::NotAPack(source.to_path_buf()).into());
    }
    let mut payload = raw;
    payload.drain(..PACK_MAGIC.len());
    mask_in_place(&mut payload);
    let mut archive = archive::open_pack_archive(Cursor::new(payload))?;

    let mut entries: Vec<(String, usize)> = Vec::with_capacity(archive.len());
    for index in 0..archive.len() {
        let name = archive.by_index_raw(index)?.name()?.into_owned();
        entries.push((name, index));
    }
    entries.sort();

    let mut names: Vec<Vec<String>> = vec![Vec::new(); outputs.len()];
    let mut routed: Vec<(usize, usize)> = Vec::with_capacity(entries.len());
    for (name, index) in &entries {
        let to = route(name).map_err(|reason| SplitError::Unrouted {
            name: name.clone(),
            reason,
        })?;
        let slot = names.get_mut(to).ok_or_else(|| SplitError::NoSuchOutput {
            name: name.clone(),
            index: to,
        })?;
        slot.push(name.clone());
        routed.push((*index, to));
    }
    if let Some(empty) = names.iter().position(Vec::is_empty) {
        return Err(SplitError::EmptyOutput(outputs[empty].clone()));
    }

    let mut writers: Vec<ZipWriter<Cursor<Vec<u8>>>> = outputs
        .iter()
        .map(|_| ZipWriter::new(Cursor::new(Vec::new())))
        .collect();
    for (index, to) in routed {
        writers[to].raw_copy_file(archive.by_index_raw(index)?)?;
    }
    for (writer, path) in writers.into_iter().zip(outputs) {
        let mut payload = writer.finish()?.into_inner();
        mask_in_place(&mut payload);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = std::fs::File::create(path)?;
        file.write_all(PACK_MAGIC)?;
        file.write_all(&payload)?;
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets_pack::{write_pack, SoundPack};

    fn source(dir: &Path) -> PathBuf {
        let tree = dir.join("tree");
        for (name, body) in [
            ("music/a.opus", "alpha"),
            ("music/b.opus", "bravo"),
            ("music/c.opus", "charlie"),
            ("music/d.opus", "delta"),
        ] {
            let path = tree.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, body.repeat(50)).unwrap();
        }
        write_pack(&tree, &dir.join("music.pak"), None, None).unwrap()
    }

    fn route(name: &str) -> Result<usize, String> {
        match name {
            "music/a.opus" | "music/c.opus" => Ok(0),
            "music/b.opus" | "music/d.opus" => Ok(1),
            _ => Err("no home".into()),
        }
    }

    #[test]
    fn entries_land_whole_in_their_outputs_and_the_cut_repeats_exactly() {
        let dir = tempfile::tempdir().unwrap();
        let src = source(dir.path());
        let outs = vec![dir.path().join("one.pak"), dir.path().join("two.pak")];
        let names = split_pack(&src, &outs, &route).unwrap();
        assert_eq!(names[0], vec!["music/a.opus", "music/c.opus"]);
        assert_eq!(names[1], vec!["music/b.opus", "music/d.opus"]);
        let whole = SoundPack::open(&src).unwrap();
        for (out, held) in outs.iter().zip(&names) {
            let pack = SoundPack::open(out).unwrap();
            assert_eq!(&pack.names(), held);
            for name in held {
                assert_eq!(pack.read(name), whole.read(name), "{name}");
            }
        }
        let first: Vec<Vec<u8>> = outs.iter().map(|p| std::fs::read(p).unwrap()).collect();
        split_pack(&src, &outs, &route).unwrap();
        let again: Vec<Vec<u8>> = outs.iter().map(|p| std::fs::read(p).unwrap()).collect();
        assert_eq!(first, again);
    }

    #[test]
    fn an_entry_with_no_home_or_an_empty_output_stops_the_cut() {
        let dir = tempfile::tempdir().unwrap();
        let src = source(dir.path());
        let outs = vec![dir.path().join("one.pak"), dir.path().join("two.pak")];
        let err = split_pack(&src, &outs, &|name| {
            if name == "music/c.opus" {
                Err("no home".into())
            } else {
                route(name)
            }
        })
        .unwrap_err();
        assert!(err.to_string().contains("music/c.opus"), "{err}");
        assert!(!outs[0].exists());
        let three = vec![
            outs[0].clone(),
            outs[1].clone(),
            dir.path().join("three.pak"),
        ];
        let err = split_pack(&src, &three, &route).unwrap_err();
        assert!(err.to_string().contains("three.pak"), "{err}");
    }
}
