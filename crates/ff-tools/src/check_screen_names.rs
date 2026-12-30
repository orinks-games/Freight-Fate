//! `screen-names`: static check over every game screen under
//! `crates/freight-fate/src/states/`.
//!
//! Freight Fate keeps its own `State` / `Menu` stack rather than Hearken's app
//! shell. This check catches broken or duplicated screen definitions before
//! merge without compiling the game:
//!
//! - every non-test `impl State for <Type>` and `impl_state_for_menu!(<Type>)`
//!   must have a unique type name ending in `State`;
//! - every static `MenuCore::new("...", ...)` or `SimpleMenuState::new("...", ...)`
//!   title literal must be non-empty.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use regex::Regex;

use crate::util::{self, rel, Result};

const STATES_DIR: &str = "crates/freight-fate/src/states";

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    util::sort_paths(&mut paths);
    for path in paths {
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

/// Drop `//` line comments and `#[cfg(test)] mod ... { ... }` blocks so
/// throwaway test screens do not register as game screens.
fn strip_comments_and_tests(source: &str) -> String {
    let mut without_comments = String::with_capacity(source.len());
    for line in source.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("//") {
            without_comments.push('\n');
        } else {
            without_comments.push_str(line);
            without_comments.push('\n');
        }
    }

    let test_mod = Regex::new(r"(?m)#\[cfg\(test\)\]\s*(?:pub\s+)?mod\s+\w+\s*\{").unwrap();
    let mut out = without_comments;
    while let Some((start, open)) = test_mod.find(&out).map(|m| (m.start(), m.end() - 1)) {
        let bytes = out.as_bytes();
        let mut depth = 0usize;
        let mut i = open;
        let mut in_string = false;
        let mut end = None;
        while i < bytes.len() {
            let b = bytes[i];
            if in_string {
                if b == b'\\' {
                    i += 2;
                    continue;
                }
                if b == b'"' {
                    in_string = false;
                }
            } else {
                match b {
                    b'"' => in_string = true,
                    b'{' => depth += 1,
                    b'}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = Some(i + 1);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            i += 1;
        }
        if let Some(end) = end {
            out.replace_range(start..end, "");
        } else {
            out.truncate(start);
            break;
        }
    }
    out
}

pub fn check(root: &Path) -> Result<Vec<String>> {
    let states_dir = root.join(STATES_DIR);
    if !states_dir.is_dir() {
        return Err(format!(
            "states directory missing: {}",
            rel(&states_dir, root)
        ));
    }

    let impl_state =
        Regex::new(r"\bimpl(?:<[^>]*>)?\s+State\s+for\s+([A-Za-z_][A-Za-z0-9_]*)").unwrap();
    let impl_menu = Regex::new(r"\bimpl_state_for_menu!\s*\(\s*([A-Za-z_][A-Za-z0-9_]*)").unwrap();
    let empty_title =
        Regex::new(r#"\b(?:MenuCore|SimpleMenuState)::new\s*\(\s*""\s*[,\)]"#).unwrap();

    let mut files = Vec::new();
    collect_rs_files(&states_dir, &mut files);

    let mut seen: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut errors: Vec<String> = Vec::new();

    for file in &files {
        let raw =
            std::fs::read_to_string(file).map_err(|e| format!("read {}: {e}", rel(file, root)))?;
        let text = strip_comments_and_tests(&raw);
        let where_str = rel(file, root);

        for cap in impl_state
            .captures_iter(&text)
            .chain(impl_menu.captures_iter(&text))
        {
            let name = cap[1].to_string();
            if !name.ends_with("State") {
                errors.push(format!(
                    "{where_str}: screen `{name}` must end with `State`"
                ));
            }
            seen.entry(name).or_default().push(where_str.clone());
        }

        if empty_title.is_match(&text) {
            errors.push(format!(
                "{where_str}: MenuCore::new / SimpleMenuState::new has an empty static title"
            ));
        }
    }

    for (name, locations) in &seen {
        if locations.len() > 1 {
            errors.push(format!(
                "duplicate screen `{name}` defined in: {}",
                locations.join(", ")
            ));
        }
    }

    if seen.is_empty() {
        errors.push(format!("no State implementations found under {STATES_DIR}"));
    }

    if errors.is_empty() {
        println!(
            "screen-names: ok ({} unique screens across {} files)",
            seen.len(),
            files.len()
        );
    }
    Ok(errors)
}

pub fn main(_args: &[String]) -> Result<i32> {
    let root = util::repo_root();
    let errors = check(&root)?;
    if errors.is_empty() {
        return Ok(0);
    }
    for err in &errors {
        eprintln!("screen-names: {err}");
    }
    Ok(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_screens_pass() {
        let root = util::repo_root();
        let errors = check(&root).expect("check should run");
        assert!(errors.is_empty(), "screen-names errors: {errors:#?}");
    }

    #[test]
    fn strip_ignores_cfg_test_modules() {
        let src = r#"
impl State for RealState {}
#[cfg(test)]
mod tests {
    impl State for RealState {}
    impl State for BadName {}
}
"#;
        let stripped = strip_comments_and_tests(src);
        assert!(stripped.contains("RealState"));
        assert!(!stripped.contains("BadName"));
    }
}
