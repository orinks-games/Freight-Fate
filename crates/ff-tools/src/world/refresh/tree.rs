//! A `world_source` tree the gate can read: a folder on disk, or the tree
//! of a git commit. The gate reads one leg shard at a time from each side,
//! so two whole maps never sit in memory at once.

use std::path::PathBuf;

use serde_json::Value;

use crate::util::{self, Result};

#[derive(Debug, Clone)]
pub enum Tree {
    /// A `world_source` folder.
    Dir(PathBuf),
    /// `data/world_source` as commit `rev` of the checkout at `root` holds it.
    Git { root: PathBuf, rev: String },
}

const GIT_SOURCE: &str = "data/world_source";

impl Tree {
    pub fn describe(&self) -> String {
        match self {
            Tree::Dir(p) => p.display().to_string(),
            Tree::Git { rev, .. } => format!("{GIT_SOURCE} at {rev}"),
        }
    }

    /// The text of a file under the tree, or `None` when it has none.
    pub fn read(&self, rel: &str) -> Result<Option<String>> {
        match self {
            Tree::Dir(root) => {
                let path = root.join(rel);
                if !path.is_file() {
                    return Ok(None);
                }
                util::read_text(&path).map(Some)
            }
            Tree::Git { root, rev } => {
                let spec = format!("{rev}:{GIT_SOURCE}/{rel}");
                if !util::git_ok(root, &["cat-file", "-e", &spec]) {
                    return Ok(None);
                }
                let out = std::process::Command::new("git")
                    .args(["show", &spec])
                    .current_dir(root)
                    .output()
                    .map_err(|e| format!("could not run git: {e}"))?;
                if !out.status.success() {
                    return Err(format!("git show {spec} failed"));
                }
                String::from_utf8(out.stdout)
                    .map(Some)
                    .map_err(|e| format!("{spec}: {e}"))
            }
        }
    }

    /// The leg shard names (`TX.json`), sorted.
    pub fn shards(&self) -> Result<Vec<String>> {
        let mut names: Vec<String> = match self {
            Tree::Dir(root) => util::glob_suffix(&root.join("legs"), ".json")
                .iter()
                .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                .collect(),
            Tree::Git { root, rev } => util::git(
                root,
                &[
                    "ls-tree",
                    "--name-only",
                    rev,
                    &format!("{GIT_SOURCE}/legs/"),
                ],
            )?
            .lines()
            .filter_map(|l| l.rsplit('/').next())
            .filter(|n| n.ends_with(".json"))
            .map(str::to_string)
            .collect(),
        };
        names.sort();
        Ok(names)
    }

    /// The legs of one shard; none when the tree lacks it.
    pub fn legs(&self, shard: &str) -> Result<Vec<Value>> {
        let Some(text) = self.read(&format!("legs/{shard}"))? else {
            return Ok(Vec::new());
        };
        let value: Value = serde_json::from_str(&text).map_err(|e| format!("legs/{shard}: {e}"))?;
        match value.get("legs") {
            Some(Value::Array(legs)) => Ok(legs.clone()),
            _ => Ok(Vec::new()),
        }
    }
}
