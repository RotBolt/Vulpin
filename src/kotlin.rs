//! On-demand source navigation for Kotlin and Kotlin scripts. This is lexical
//! analysis, not compiler resolution. Overloads, receiver types, dependencies
//! and Gradle variants can require choosing between several candidates.
use crate::{Project, err};
use std::{
    collections::HashSet,
    fmt::Display,
    io,
    ops::{ControlFlow, Range},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use tree_sitter::{Node, ParseOptions, Parser};

const FILE_LIMIT: usize = 2 * 1024 * 1024;
const BYTE_LIMIT: usize = 24 * 1024 * 1024;
const SOURCE_LIMIT: usize = 2048;
const HIT_LIMIT: usize = 256;
const NAME_LIMIT: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Query {
    Symbols,
    Definition,
    Usages,
    Completion,
    Diagnostics,
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub path: PathBuf,
    /// One-based line and half-open UTF-8 byte range.
    pub line: usize,
    pub range: Range<usize>,
    /// Exact text at range. Also the insertion for a completion.
    pub text: String,
    pub detail: String,
    pub preview: String,
}

#[derive(Debug, Default)]
pub struct Results {
    pub hits: Vec<Hit>,
    /// Original cursor token. Recheck the revision before replacing it.
    pub replace: Range<usize>,
    pub subject: String,
    pub truncated: bool,
    pub skipped: usize,
}

fn kotlin(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|s| s.to_str()),
        Some("kt" | "kts")
    ) && path.components().all(|c| matches!(c, Component::Normal(_)))
}

impl Project {
    /// Blocking. Read the active buffer first, then other live snapshots,
    /// finally closed files. Never substitute a disk copy for a live buffer.
    pub fn kotlin_query<T: Display>(
        &self,
        active: &Path,
        offset: usize,
        live: &[(PathBuf, T)],
        query: Query,
        cancel: &AtomicBool,
    ) -> io::Result<Results> {
        self.kotlin_query_in(active, offset, live, query, cancel, &[])
    }

    /// Restrict project navigation to the selected compilation's source roots.
    pub fn kotlin_query_in<T: Display>(
        &self,
        active: &Path,
        offset: usize,
        live: &[(PathBuf, T)],
        query: Query,
        cancel: &AtomicBool,
        roots: &[PathBuf],
    ) -> io::Result<Results> {
        let included = |p: &Path| roots.is_empty() || roots.iter().any(|dir| p.starts_with(dir));
        if !kotlin(active) {
            return Err(err("Open a project Kotlin file"));
        }
        if !included(active) && query != Query::Diagnostics {
            return Err(err(
                "File outside the active compilation · switch variant in Build",
            ));
        }
        let cancelled = || cancel.load(Ordering::Relaxed);
        if cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let mut parser = Parser::new();
        parser
            .set_language(&tree_sitter_kotlin_sg::LANGUAGE.into())
            .map_err(io::Error::other)?;
        let mut search = Search {
            query,
            offset,
            results: Results::default(),
            ranks: vec![],
            prefix: String::new(),
            package: String::new(),
            imports: vec![],
            qualified: false,
            receiver_type: None,
            local: None,
            sources: 0,
            bytes: 0,
        };
        let source = match live.iter().find(|(path, _)| path == active) {
            Some((_, snapshot)) => snapshot.to_string(),
            None => self.read(active)?.saved,
        };
        if source.len() > FILE_LIMIT || !source.is_char_boundary(offset) {
            return Err(err(
                "Kotlin lookup needs a valid cursor in a file up to 2 MiB",
            ));
        }
        let mut scan = |s: &mut Search, path: &Path, source: String, current: bool| {
            s.sources += 1;
            s.bytes += source.len();
            if source.len() > FILE_LIMIT {
                s.results.skipped += 1;
                return Ok(());
            }
            if s.bytes > BYTE_LIMIT {
                s.results.truncated = true;
                return Ok(());
            }
            // Stop pathological parses too, even when the worker is cancelled
            // in the middle of one source file.
            let mut progress = |_: &tree_sitter::ParseState| {
                if cancelled() {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            };
            let tree = parser
                .parse_with_options(
                    &mut |i, _| source.as_bytes().get(i..).unwrap_or_default(),
                    None,
                    Some(ParseOptions::new().progress_callback(&mut progress)),
                )
                .ok_or(io::ErrorKind::Interrupted)?;
            s.collect(path, &source, tree.root_node(), current, cancel)
        };
        scan(&mut search, active, source, true)?;
        if query != Query::Diagnostics && search.local.is_none() && !search.full() {
            let mut open = HashSet::from([active]);
            for (path, snapshot) in live {
                if cancelled() || search.full() {
                    break;
                }
                if kotlin(path) && included(path) && open.insert(path) {
                    scan(&mut search, path, snapshot.to_string(), false)?;
                }
            }
            if !search.full() {
                let skipped = self
                    .walk_files(&cancelled, |path| {
                        if kotlin(&path) && included(&path) && !open.contains(path.as_path()) {
                            match self.read(&path) {
                                Ok(file) => {
                                    if scan(&mut search, &path, file.saved, false).is_err() {
                                        search.results.skipped += 1
                                    }
                                }
                                Err(_) => search.results.skipped += 1,
                            }
                        }
                        !search.full()
                    })
                    .ok_or(io::ErrorKind::Interrupted)?;
                search.results.skipped += skipped;
            }
        }
        if cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok(search.finish())
    }
}

struct Search {
    query: Query,
    offset: usize,
    results: Results,
    ranks: Vec<u8>,
    prefix: String,
    package: String,
    imports: Vec<String>,
    qualified: bool,
    receiver_type: Option<String>,
    local: Option<usize>,
    sources: usize,
    bytes: usize,
}

fn identifier(n: Node) -> bool {
    matches!(
        n.kind(),
        "simple_identifier" | "type_identifier" | "interpolated_identifier"
    )
}

fn cursor_token(root: Node, offset: usize) -> Option<Node> {
    [Some(offset), offset.checked_sub(1)]
        .into_iter()
        .flatten()
        .find_map(|at| {
            let mut node = root.descendant_for_byte_range(at, at + 1)?;
            while !identifier(node) {
                if node.end_byte() - node.start_byte() > NAME_LIMIT {
                    return None;
                }
                node = node.parent()?;
            }
            Some(node)
        })
}

fn qualified(n: Node) -> bool {
    n.parent().is_some_and(|p| p.kind() == "navigation_suffix")
}

// Restrict member candidates for a direct receiver such as "trail.name".
// Only infer simple parameter annotations and direct constructor calls.
fn receiver_type(root: Node, token: Node, source: &str, cancel: &AtomicBool) -> Option<String> {
    let receiver = token.parent()?.prev_named_sibling()?;
    if receiver.kind() != "simple_identifier" {
        return None;
    }
    let name = &source[receiver.byte_range()];
    let at = receiver.start_byte();
    let mut ty = None;
    walk(root, cancel, |n| {
        if n.start_byte() >= at {
            return false;
        }
        if n.kind() == "simple_identifier"
            && &source[n.byte_range()] == name
            && let Some(d) = declaration(n)
            && d.local
            && d.scope.is_some_and(|r| r.contains(&at))
            && let Some(parent) = n.parent()
        {
            let annotation = n
                .next_named_sibling()
                .filter(|t| t.kind() == "user_type")
                .and_then(|t| t.named_child(0));
            let constructor = parent
                .next_named_sibling()
                .filter(|t| t.kind() == "call_expression")
                .and_then(|t| t.named_child(0))
                .filter(|t| {
                    t.kind() == "simple_identifier"
                        && source[t.byte_range()].starts_with(char::is_uppercase)
                });
            ty = annotation
                .or(constructor)
                .filter(|t| t.byte_range().len() <= NAME_LIMIT)
                .map(|t| source[t.byte_range()].to_owned());
        }
        true
    });
    ty
}

// Iterative traversal keeps deeply nested input off the Rust call stack.
fn walk<'a>(root: Node<'a>, cancel: &AtomicBool, mut visit: impl FnMut(Node<'a>) -> bool) {
    let mut cursor = root.walk();
    while !cancel.load(Ordering::Relaxed) && visit(cursor.node()) {
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

struct Decl<'a> {
    name: Node<'a>,
    class: Option<Node<'a>>,
    kind: &'static str,
    /// Scope for a local binding or class member. Top-level names have none.
    scope: Option<Range<usize>>,
    local: bool,
    private: bool,
}

fn declaration(n: Node) -> Option<Decl> {
    let parent = n.parent()?;
    let kind = match parent.kind() {
        "function_declaration" => "function",
        "class_declaration" => "class",
        "object_declaration" | "companion_object" => "object",
        "enum_entry" => "enum entry",
        "type_alias" => "type alias",
        "variable_declaration" => "property",
        "type_parameter" => "type parameter",
        "class_parameter"
            if parent
                .named_children(&mut parent.walk())
                .any(|c| c.kind() == "binding_pattern_kind") =>
        {
            "property"
        }
        "parameter" | "class_parameter" | "parameter_with_optional_type" | "catch_block" => {
            "parameter"
        }
        _ => return None,
    };
    let mut decl = Decl {
        name: n,
        class: None,
        kind,
        scope: None,
        local: false,
        private: false,
    };
    // The declaration's containing body, not the symbol's own body.
    let mut owner = parent;
    for _ in 0..64 {
        if owner.named_child(0).is_some_and(|m| {
            m.kind() == "modifiers"
                && m.named_children(&mut m.walk()).any(|v| {
                    v.kind() == "visibility_modifier"
                        && v.child(0).is_some_and(|c| c.kind() == "private")
                })
        }) {
            decl.private = true;
        }
        if owner.kind() == "catch_block" {
            decl.scope = Some(owner.byte_range());
            decl.local = true;
            break;
        }
        let outer = owner.parent()?;
        match outer.kind() {
            "source_file" => break,
            "class_body" | "enum_class_body" => {
                decl.class = outer.parent();
                decl.scope = Some(outer.byte_range());
                break;
            }
            "class_declaration"
            | "class_parameter"
            | "function_declaration"
            | "anonymous_function"
            | "secondary_constructor"
            | "setter"
            | "for_statement"
            | "lambda_literal"
            | "statements"
            | "type_alias" => {
                decl.local = kind != "property" || outer.kind() != "class_declaration";
                if !decl.local {
                    decl.class = Some(outer);
                }
                let mut scope = outer.byte_range();
                if outer.kind() == "statements" {
                    scope.start = owner.end_byte();
                }
                decl.scope = Some(scope);
                break;
            }
            _ => owner = outer,
        }
    }
    Some(decl)
}

impl Search {
    fn full(&mut self) -> bool {
        self.results.truncated |=
            self.sources >= SOURCE_LIMIT || self.results.hits.len() >= HIT_LIMIT;
        self.results.truncated
    }

    fn finish(mut self) -> Results {
        if matches!(self.query, Query::Definition | Query::Completion) {
            let mut rows: Vec<_> = self.ranks.into_iter().zip(self.results.hits).collect();
            rows.sort_by_key(|(rank, _)| *rank);
            let mut seen = HashSet::new();
            self.results.hits = rows
                .into_iter()
                .map(|(_, hit)| hit)
                .filter(|hit| self.query != Query::Completion || seen.insert(hit.text.clone()))
                .collect();
        }
        self.results
    }

    fn add(&mut self, path: &Path, source: &str, node: Node, detail: &str, rank: u8) {
        let start = node.start_byte();
        let end = source.floor_char_boundary(node.end_byte().min(start + NAME_LIMIT));
        let left = source.ceil_char_boundary(start.saturating_sub(60));
        let right = source.floor_char_boundary((start + 120).min(source.len()));
        let before = source[left..start].rsplit('\n').next().unwrap_or_default();
        let after = source[start..right].split('\n').next().unwrap_or_default();
        self.ranks.push(rank);
        self.results.hits.push(Hit {
            path: path.to_owned(),
            line: node.start_position().row + 1,
            range: start..end,
            text: source[start..end].to_owned(),
            detail: detail.to_owned(),
            preview: format!("{before}{after}").trim().to_owned(),
        });
    }

    fn collect(
        &mut self,
        path: &Path,
        source: &str,
        root: Node,
        current: bool,
        cancel: &AtomicBool,
    ) -> io::Result<()> {
        if self.query == Query::Diagnostics {
            if root.has_error() {
                walk(root, cancel, |n| {
                    if n.is_missing() {
                        self.add(path, source, n, &format!("Expected {}", n.kind()), 0);
                    } else if n.is_error() {
                        self.add(path, source, n, "Unrecognized syntax", 0);
                    }
                    !self.full()
                });
            }
            return Ok(());
        }
        if current && self.query != Query::Symbols {
            if let Some(token) = cursor_token(root, self.offset) {
                self.results.replace = token.byte_range();
                self.results.subject = source[token.byte_range()].to_owned();
                self.prefix = source[token.start_byte()..self.offset].to_owned();
                self.qualified = qualified(token);
                if self.qualified && matches!(self.query, Query::Definition | Query::Completion) {
                    self.receiver_type = receiver_type(root, token, source, cancel);
                }
            } else if self.query == Query::Completion {
                self.results.replace = self.offset..self.offset;
                self.qualified = source[..self.offset].ends_with('.');
            } else {
                return Err(err("Place the cursor on a Kotlin identifier"));
            }
        }
        let mut package = "";
        let mut declarations = vec![];
        walk(root, cancel, |n| {
            let raw = &source[n.byte_range()];
            if n.kind() == "package_header" && raw.len() <= NAME_LIMIT {
                package = raw
                    .trim_start_matches("package")
                    .trim()
                    .trim_end_matches(';');
            }
            if current && n.kind() == "import_header" && raw.len() <= NAME_LIMIT {
                self.imports.push(
                    raw.trim_start_matches("import")
                        .trim()
                        .trim_end_matches(';')
                        .to_owned(),
                );
            }
            if !identifier(n) || raw.is_empty() || raw.len() > NAME_LIMIT {
                return true;
            }
            match self.query {
                Query::Definition | Query::Usages if raw != self.results.subject => return true,
                Query::Completion
                    if !raw.starts_with(&self.prefix) || raw == self.results.subject =>
                {
                    return true;
                }
                _ => {}
            }
            if let Some(decl) = declaration(n) {
                declarations.push(decl);
            }
            if declarations.len() > 4096 {
                self.results.truncated = true;
                return false;
            }
            true
        });
        if current {
            self.package = package.to_owned();
        }
        // At the declaration itself and in nested scopes, the innermost
        // binding shadows older locals and same-named top-level declarations.
        let binding = |start| {
            declarations
                .iter()
                .rev()
                .find(|d| {
                    d.local
                        && (d.name.start_byte() == start
                            || d.scope.as_ref().is_some_and(|s| s.contains(&start)))
                })
                .map(|d| d.name.start_byte())
        };
        if current && !self.qualified && matches!(self.query, Query::Definition | Query::Usages) {
            self.local = binding(self.results.replace.start);
        }
        if self.query == Query::Usages {
            walk(root, cancel, |n| {
                if identifier(n)
                    && source[n.byte_range()] == self.results.subject
                    && declaration(n).is_none()
                    && !n
                        .parent()
                        .is_some_and(|p| matches!(p.kind(), "identifier" | "import_alias"))
                    && (if qualified(n) {
                        None
                    } else {
                        binding(n.start_byte())
                    }) == self.local
                {
                    self.add(path, source, n, "use", 0);
                }
                !self.full()
            });
            return Ok(());
        }
        for d in &declarations {
            if self.results.hits.len() >= HIT_LIMIT {
                self.results.truncated = true;
                break;
            }
            let token = &source[d.name.byte_range()];
            if let Some(expected) = &self.receiver_type
                && let Some(class) = d.class
                && let Some(name) = class
                    .named_children(&mut class.walk())
                    .find(|c| c.kind() == "type_identifier")
                && source[name.byte_range()] != *expected
            {
                continue;
            }
            let in_scope = current
                && d.scope.as_ref().is_some_and(|s| {
                    s.contains(&self.offset) || self.results.replace.start == d.name.start_byte()
                });
            let rank = if self.query == Query::Symbols {
                0
            } else if let Some(local) = self.local {
                if d.name.start_byte() != local {
                    continue;
                }
                0
            } else if d.local {
                if !in_scope || self.qualified {
                    continue;
                }
                0
            } else if d.scope.is_some() && in_scope {
                1
            } else if d.private && (!current || d.scope.is_some()) {
                continue;
            } else if d.scope.is_some() {
                if self.qualified { 2 } else { 6 }
            } else if current {
                2
            } else if self.imports.iter().any(|item| {
                item.strip_prefix(package)
                    .and_then(|tail| tail.strip_prefix('.'))
                    .is_some_and(|id| id == token || id == "*")
            }) {
                3
            } else if self.package == package {
                4
            } else {
                5
            };
            self.add(path, source, d.name, d.kind, rank);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MAIN: &str = "package trails\nfun walk() { println(trailLabel()) }\n";
    const OTHER: &str = "package trails\nfun trailLabel() = \"peak\"\n";

    fn query(text: &str, offset: usize, kind: Query) -> Results {
        let dir = tempfile::tempdir().unwrap();
        let p = Project::open(dir.path()).unwrap();
        std::fs::write(dir.path().join("Labels.kt"), "fun old() = 1").unwrap();
        let live = [("Main.kt".into(), text), ("Labels.kt".into(), OTHER)];
        p.kotlin_query(
            Path::new("Main.kt"),
            offset,
            &live,
            kind,
            &AtomicBool::new(false),
        )
        .unwrap()
    }

    #[test]
    fn symbols_definitions_and_completion_use_live_declarations() {
        let offset = MAIN.find("trail").unwrap_or_default();
        let symbols = query(MAIN, offset, Query::Symbols);
        assert!(symbols.hits.iter().any(|h| h.text == "trailLabel"));
        assert!(!symbols.hits.iter().any(|h| h.text == "old"));
        let offset = MAIN.find("trailLabel").unwrap();
        let results = query(MAIN, offset + 5, Query::Definition);
        assert_eq!(results.hits.len(), 1);
        let h = &results.hits[0];
        assert_eq!(h.line, 2);
        assert_eq!(&OTHER[h.range.clone()], "trailLabel");
        let partial = MAIN.replace("trailLabel", "trai");
        let r = query(&partial, offset + 4, Query::Completion);
        assert_eq!(&partial[r.replace], "trai");
        assert_eq!(r.hits[0].text, "trailLabel");
    }

    #[test]
    fn scoped_usages_exclude_comments_strings_and_other_parameters() {
        let source = "fun one(step: Int) { println(step) }\n// step\nfun two(step: Int) { println(\"step\"); println(step) }\n";
        let r = query(source, source.find("step").unwrap(), Query::Usages);
        assert_eq!(r.hits.len(), 1);
        assert_eq!(r.hits[0].line, 1);
        let r = query(source, source.rfind("step").unwrap(), Query::Definition);
        assert_eq!(r.hits.len(), 1);
        assert_eq!(r.hits[0].line, 3);
    }

    #[test]
    fn member_candidates_follow_simple_receiver_types() {
        for binding in ["fun walk(t: Trail) {", "fun walk() { val t = Trail(2);"] {
            let text = format!(
                "class Lake(val size: Int)\nclass Trail(val size: Int)\n{binding} println(t.size) }}\n"
            );
            let r = query(&text, text.rfind("size").unwrap() + 2, Query::Definition);
            assert_eq!(r.hits.len(), 1, "{text} {:?}", r.hits);
            assert_eq!(r.hits[0].line, 2);
        }
    }

    #[test]
    fn scoped_queries_skip_inactive_sources_even_when_open() {
        let dir = tempfile::tempdir().unwrap();
        let p = Project::open(dir.path()).unwrap();
        std::fs::create_dir(dir.path().join("demo")).unwrap();
        std::fs::write(dir.path().join("demo/Edition.kt"), "val edition = 1").unwrap();
        let main = Path::new("main/Entry.kt");
        let live = [
            (main.to_owned(), "fun label() = edition"),
            ("full/Edition.kt".into(), "val edition = 2"),
        ];
        for flavor in ["demo", "full"] {
            let found = p
                .kotlin_query_in(
                    main,
                    16,
                    &live,
                    Query::Definition,
                    &AtomicBool::new(false),
                    &["main".into(), flavor.into()],
                )
                .unwrap();
            assert_eq!(found.hits.len(), 1);
            assert!(found.hits[0].path.starts_with(flavor));
        }
    }

    #[test]
    fn syntax_and_cancellation() {
        assert!(query(OTHER, 0, Query::Diagnostics).hits.is_empty());
        assert!(
            !query("fun broken( {", 0, Query::Diagnostics)
                .hits
                .is_empty()
        );
        let p = Project::open(".").unwrap();
        let e = p
            .kotlin_query::<String>(
                Path::new("File.kt"),
                0,
                &[],
                Query::Symbols,
                &AtomicBool::new(true),
            )
            .unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::Interrupted);
    }
}
