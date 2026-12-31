use std::fs;
use std::path::{Path, PathBuf};

const MAX_INDEXED_FILES: usize = 400;
const SKIP_DIRS: &[&str] = &[".git", "target", "node_modules", ".cargo", ".vs"];

#[derive(Clone, Debug)]
pub struct ProjectIndex {
    pub root: PathBuf,
    pub files: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequireResolution {
    pub path: PathBuf,
    /// True when the file was found only by matching a final file stem
    /// somewhere in the project, rather than by resolving a real path.
    pub is_guess: bool,
}

impl ProjectIndex {
    pub fn scan(root: PathBuf) -> Self {
        let mut files = Vec::new();
        walk_dir(&root, &mut files);
        files.sort();
        Self { root, files }
    }

    pub fn relative_label(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/")
    }

    /// Resolves common Roblox and string-based `require(...)` arguments against indexed files.
    /// A match made only by a non-unique/suffix-free stem lookup is reported as a guess.
    pub fn resolve_require(
        &self,
        from_file: Option<&Path>,
        raw_arg: &str,
    ) -> Option<RequireResolution> {
        let cleaned = raw_arg.trim();
        if cleaned.is_empty() {
            return None;
        }

        let base_dir = from_file.and_then(|p| p.parent()).unwrap_or(&self.root);

        // 1. String literal require: "./Foo", "../Bar", "@self/Baz", "Module"
        if (cleaned.starts_with('"') && cleaned.ends_with('"'))
            || (cleaned.starts_with('\'') && cleaned.ends_with('\''))
        {
            let inner = &cleaned[1..cleaned.len().saturating_sub(1)];
            let rel = inner.strip_prefix("@self/").unwrap_or(inner);
            let candidate_base = base_dir.join(rel);
            if let Some(hit) = self.match_luau_target(&candidate_base) {
                return Some(RequireResolution {
                    path: hit,
                    is_guess: false,
                });
            }
            let from_root = self.root.join(rel);
            if let Some(hit) = self.match_luau_target(&from_root) {
                return Some(RequireResolution {
                    path: hit,
                    is_guess: false,
                });
            }
            // A bare module name has no path information to resolve against;
            // only accept it as an explicitly-marked guess when the stem is unique.
            if !rel.contains(['/', '\\']) {
                return self.guess_by_leaf(rel);
            }
            return None;
        }

        // 2. Roblox-style instance path: script.Parent.Foo, script.Bar, ReplicatedStorage.Modules.Baz
        let segments: Vec<&str> = cleaned
            .split('.')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if segments.is_empty() {
            return None;
        }

        if segments[0] == "script" {
            let mut dir = base_dir.to_path_buf();
            // If current file is `init.luau` / `init.lua`, `script.Parent` refers to its parent folder
            let is_init = from_file
                .and_then(|p| p.file_stem())
                .and_then(|s| s.to_str())
                .map(|s| s.eq_ignore_ascii_case("init"))
                .unwrap_or(false);
            let mut idx = 1;
            while idx < segments.len() && segments[idx] == "Parent" {
                if is_init || idx > 1 {
                    if let Some(parent) = dir.parent() {
                        dir = parent.to_path_buf();
                    }
                }
                idx += 1;
            }
            for seg in &segments[idx..] {
                dir = dir.join(seg);
            }
            if let Some(hit) = self.match_luau_target(&dir) {
                return Some(RequireResolution {
                    path: hit,
                    is_guess: false,
                });
            }
        }

        // 3. Fallback: a name-only match is only safe as a clearly marked guess
        // when exactly one indexed file has that stem. Ambiguous names stay unresolved.
        let leaf = segments.last().copied()?;
        self.guess_by_leaf(leaf)
    }

    fn guess_by_leaf(&self, leaf: &str) -> Option<RequireResolution> {
        let matches: Vec<PathBuf> = self
            .files
            .iter()
            .filter(|path| {
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .map(|s| s.eq_ignore_ascii_case(leaf))
                    .unwrap_or(false)
            })
            .cloned()
            .collect();
        if matches.len() == 1 {
            Some(RequireResolution {
                path: matches[0].clone(),
                is_guess: true,
            })
        } else {
            None
        }
    }

    fn match_luau_target(&self, base: &Path) -> Option<PathBuf> {
        let normalized = normalize_lexical(base);
        let candidates = [
            normalized.clone(),
            normalized.with_extension("luau"),
            normalized.with_extension("lua"),
            normalized.join("init.luau"),
            normalized.join("init.lua"),
        ];

        for candidate in candidates {
            if let Some(found) = self.files.iter().find(|f| paths_equal_ci(f, &candidate)) {
                return Some(found.clone());
            }
        }
        None
    }
}

fn walk_dir(dir: &Path, out: &mut Vec<PathBuf>) {
    if out.len() >= MAX_INDEXED_FILES {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_INDEXED_FILES {
            return;
        }
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if path.is_dir() {
            if !SKIP_DIRS.iter().any(|s| s.eq_ignore_ascii_case(name)) {
                walk_dir(&path, out);
            }
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            if ext.eq_ignore_ascii_case("luau") || ext.eq_ignore_ascii_case("lua") {
                out.push(path);
            }
        }
    }
}

fn normalize_lexical(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn paths_equal_ci(a: &Path, b: &Path) -> bool {
    let sa = normalize_lexical(a).to_string_lossy().to_lowercase();
    let sb = normalize_lexical(b).to_string_lossy().to_lowercase();
    sa == sb
}

#[cfg(test)]
mod tests {
    use super::ProjectIndex;
    use std::path::PathBuf;

    #[test]
    fn resolves_roblox_and_string_requires() {
        let root = PathBuf::from("C:/proj");
        let main = root.join("src/main.server.luau");
        let util = root.join("src/util.luau");
        let shared = root.join("shared/config/init.luau");

        let index = ProjectIndex {
            root: root.clone(),
            files: vec![main.clone(), util.clone(), shared.clone()],
        };

        assert_eq!(
            index.resolve_require(Some(&main), "script.Parent.util"),
            Some(super::RequireResolution {
                path: util.clone(),
                is_guess: false,
            })
        );
        assert_eq!(
            index.resolve_require(Some(&main), "\"./util\""),
            Some(super::RequireResolution {
                path: util,
                is_guess: false,
            })
        );
        assert_eq!(
            index.resolve_require(Some(&main), "\"../shared/config\""),
            Some(super::RequireResolution {
                path: shared,
                is_guess: false,
            })
        );
    }

    #[test]
    fn reports_name_only_require_matches_as_guesses_and_rejects_ambiguity() {
        let root = PathBuf::from("C:/proj");
        let main = root.join("src/main.luau");
        let shared = root.join("shared/Config.luau");
        let a = root.join("a/Util.luau");
        let b = root.join("b/Util.luau");
        let index = ProjectIndex {
            root: root.clone(),
            files: vec![main.clone(), shared, a, b],
        };

        let guessed = index.resolve_require(Some(&main), "\"Config\"").unwrap();
        assert!(guessed.is_guess);
        assert_eq!(guessed.path, root.join("shared/Config.luau"));

        assert_eq!(index.resolve_require(Some(&main), "\"Util\""), None);
    }
}
