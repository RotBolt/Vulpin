//! Blocking workspace queries. Run off the UI thread and discard cancelled results.
use crate::Project;
use std::{
    collections::{BinaryHeap, HashMap},
    ops::Range,
    path::{Component, Path, PathBuf},
};

const MAX_HITS: usize = 1_024;

#[derive(Clone, Debug)]
pub struct Hit {
    pub path: PathBuf,
    /// One-based source line, or zero for file navigation.
    pub line: usize,
    /// Absolute UTF-8 byte offsets into the searched snapshot.
    pub range: Range<usize>,
    pub preview: String,
}

#[derive(Debug, Default)]
pub struct Results {
    pub hits: Vec<Hit>,
    pub truncated: bool,
    /// Unreadable directories or files, including binary or oversized text.
    pub skipped: usize,
}

impl Project {
    /// Match names and relative paths case-insensitively. Keep only the best
    /// `limit` results (at most 1024), even if a better match arrives last.
    pub fn find_files(
        &self,
        query: &str,
        limit: usize,
        cancelled: impl Fn() -> bool,
    ) -> Option<Results> {
        let query = query.trim().to_lowercase();
        let mut best = BinaryHeap::new();
        let mut truncated = false;
        let skipped = self.walk_files(&cancelled, |path| {
            if let Some(rank) = rank(&path, &query) {
                best.push((rank, path.as_os_str().len(), path));
                if best.len() > limit.min(MAX_HITS) {
                    truncated = true;
                    best.pop();
                }
            }
            true
        })?;
        let hits = best
            .into_sorted_vec()
            .into_iter()
            .map(|(_, _, path)| Hit {
                path,
                line: 0,
                range: 0..0,
                preview: String::new(),
            })
            .collect();
        Some(Results {
            hits,
            truncated,
            skipped,
        })
    }

    /// Case-sensitive, non-overlapping literal matches. Search live buffers
    /// first, even if their files have since been deleted. Never fall back to
    /// disk for an open buffer with no matches. None means cancellation.
    pub fn search_text<T: std::fmt::Display>(
        &self,
        query: &str,
        buffers: &HashMap<PathBuf, T>,
        limit: usize,
        cancelled: impl Fn() -> bool,
    ) -> Option<Results> {
        let mut results = Results::default();
        if query.is_empty() {
            return (!cancelled()).then_some(results);
        }
        let limit = limit.min(MAX_HITS);
        let mut open: Vec<_> = buffers.iter().collect();
        open.sort_unstable_by_key(|(path, _)| *path);
        for (path, text) in open {
            if cancelled() {
                return None;
            }
            if path.file_name().is_none()
                || !path.components().all(|c| matches!(c, Component::Normal(_)))
            {
                results.skipped += 1;
                continue;
            }
            // A snapshot may be a rope. Materialize at most one at a time.
            results.collect_matches(path, &text.to_string(), query, limit, &cancelled);
            if results.truncated {
                return (!cancelled()).then_some(results);
            }
        }
        let skipped = self.walk_files(&cancelled, |path| {
            if !buffers.contains_key(&path) {
                match self.read(&path) {
                    Ok(file) => {
                        results.collect_matches(&path, &file.saved, query, limit, &cancelled)
                    }
                    Err(_) => results.skipped += 1,
                }
            }
            !results.truncated
        })?;
        results.skipped += skipped;
        Some(results)
    }

    // Share explorer exclusions and path checks. Keep only pending folders,
    // processing one directory at a time. Returning false ends traversal early.
    pub(crate) fn walk_files(
        &self,
        cancelled: &impl Fn() -> bool,
        mut visit: impl FnMut(PathBuf) -> bool,
    ) -> Option<usize> {
        let mut skipped = 0;
        let mut folders = vec![PathBuf::new()];
        'walk: while let Some(folder) = folders.pop() {
            if cancelled() {
                return None;
            }
            let Ok(entries) = self.children(&folder) else {
                skipped += 1;
                continue;
            };
            let start = folders.len();
            for entry in entries {
                if cancelled() {
                    return None;
                }
                if entry.folder {
                    folders.push(entry.path);
                } else if !visit(entry.path) {
                    break 'walk;
                }
            }
            folders[start..].reverse();
        }
        (!cancelled()).then_some(skipped)
    }
}

fn rank(path: &Path, query: &str) -> Option<u8> {
    let full = path.to_string_lossy().to_lowercase();
    let name = full.rsplit('/').next()?;
    let subsequence = |text: &str| {
        let mut chars = text.chars();
        query.chars().all(|c| chars.any(|ch| ch == c))
    };
    if name == query {
        Some(0)
    } else if name.starts_with(query) {
        Some(1)
    } else if name.contains(query) {
        Some(2)
    } else if full.contains(query) {
        Some(3)
    } else if subsequence(name) {
        Some(4)
    } else if subsequence(&full) {
        Some(5)
    } else {
        None
    }
}

impl Results {
    fn collect_matches(
        &mut self,
        path: &Path,
        text: &str,
        query: &str,
        limit: usize,
        cancelled: &impl Fn() -> bool,
    ) {
        let mut previous = 0;
        let mut line = 1;
        for (start, _) in text.match_indices(query) {
            if cancelled() {
                return;
            }
            if self.hits.len() == limit {
                self.truncated = true;
                return;
            }
            line += text[previous..start]
                .bytes()
                .filter(|&b| b == b'\n')
                .count();
            previous = start;
            // Bound work per preview even for minified, single-line files.
            let left = text.ceil_char_boundary(start.saturating_sub(48));
            let right = text.floor_char_boundary((start + 128).min(text.len()));
            let prefix = text[left..start].rsplit('\n').next().unwrap_or_default();
            let suffix = text[start..right].split('\n').next().unwrap_or_default();
            self.hits.push(Hit {
                path: path.to_owned(),
                line,
                range: start..start + query.len(),
                preview: format!("{prefix}{suffix}").trim().to_owned(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::Cell,
        fs,
        sync::atomic::{AtomicUsize, Ordering},
    };

    fn fixture(test: impl FnOnce(&Project)) {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "vulpin-navigation-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let project = Project::open(&root).unwrap();
        test(&project);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn file_ranking_keeps_late_exact_match_and_skips_generated_files() {
        fixture(|p| {
            for dir in ["src", ".git", "build"] {
                p.create(Path::new(dir), true).unwrap();
            }
            for file in [
                "SubMain.kt",
                "Main.kt.old",
                "src/Main.kt",
                ".git/Main.kt",
                "build/Main.kt",
                "src/MainActivity.kt",
            ] {
                p.create(Path::new(file), false).unwrap();
            }
            #[cfg(unix)]
            std::os::unix::fs::symlink(p.0.join("src"), p.0.join("alias")).unwrap();
            let result = p.find_files("MAIN.KT", 2, || false).unwrap();
            assert!(result.truncated);
            assert_eq!(result.hits[0].path, Path::new("src/Main.kt"));
            assert_eq!(result.hits[1].path, Path::new("Main.kt.old"));
            let result = p.find_files("src/mact", 5, || false).unwrap();
            assert_eq!(result.hits.len(), 1);
            assert_eq!(result.hits[0].path, Path::new("src/MainActivity.kt"));
            assert_eq!(p.find_files("", 20, || false).unwrap().hits.len(), 4);
        });
    }

    #[test]
    fn live_text_shadows_disk_and_retains_deleted_tabs() {
        fixture(|p| {
            fs::write(p.0.join("A.kt"), "outdated").unwrap();
            fs::write(p.0.join("B.kt"), "🦀\r\nπ π\r\n").unwrap();
            fs::write(p.0.join("binary"), b"\x00\xff").unwrap();
            let buffers = HashMap::from([
                (PathBuf::from("A.kt"), "π".to_owned()),
                (PathBuf::from("Gone.kt"), "val n = π".to_owned()),
                (PathBuf::from("../outside"), "π".to_owned()),
            ]);
            let search = |q| p.search_text(q, &buffers, 10, || false).unwrap();
            assert!(search("outdated").hits.is_empty());
            assert!(search("").hits.is_empty());
            let result = search("π");
            assert_eq!(result.skipped, 2);
            assert_eq!(result.hits.len(), 4);
            assert_eq!(result.hits[0].path, Path::new("A.kt"));
            assert_eq!(result.hits[1].path, Path::new("Gone.kt"));
            assert_eq!(result.hits[2].line, 2);
            assert_eq!(result.hits[2].range, 6..8);
            assert_eq!(result.hits[3].range, 9..11);
            assert_eq!(result.hits[3].preview, "π π");
        });
    }

    #[test]
    fn bound_unicode_previews_and_stop_on_cancellation() {
        fixture(|p| {
            let text = format!("{}{}", "🦀".repeat(101), "a💡".repeat(2048));
            fs::write(p.0.join("Notes.kt"), text).unwrap();
            let buffers = HashMap::<PathBuf, String>::new();
            let result = p.search_text("a", &buffers, usize::MAX, || false).unwrap();
            assert_eq!(result.hits.len(), MAX_HITS);
            assert!(result.truncated);
            assert!(result.hits.iter().all(|hit| hit.preview.len() <= 176));
            let calls = Cell::new(0);
            let result = p.search_text("a", &buffers, 50, || {
                calls.set(calls.get() + 1);
                calls.get() > 10
            });
            assert!(result.is_none());
            assert!(p.find_files("n", 1, || true).is_none());
        });
    }

    #[test]
    #[ignore = "creates a disposable 4096-file project, use --ignored --nocapture"]
    fn large_project_queries() {
        fixture(|p| {
            for module in 0..64 {
                let dir = p.0.join(format!("module{module:02}"));
                fs::create_dir(&dir).unwrap();
                for index in 0..64 {
                    fs::write(
                        dir.join(format!("Screen{index:02}.kt")),
                        format!("package module{module:02}\nclass Screen{index:02}\n"),
                    )
                    .unwrap();
                }
            }
            let buffers = HashMap::<PathBuf, String>::new();
            for _ in 0..6 {
                let start = std::time::Instant::now();
                let files = p.find_files("scr63", 100, || false).unwrap();
                let navigation = start.elapsed();
                assert_eq!(files.hits.len(), 64);
                let start = std::time::Instant::now();
                let matches = p
                    .search_text("class Screen63", &buffers, 100, || false)
                    .unwrap();
                let search = start.elapsed();
                assert_eq!(matches.hits.len(), 64);
                eprintln!("4096 Kotlin files: navigation {navigation:?}, text search {search:?}");
            }
        });
    }
}
