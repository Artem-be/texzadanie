use crate::{Annotation, Kind};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use tree_sitter::{Language, Parser};
use walkdir::WalkDir;

#[cfg(test)]
#[path = "../tests/unit/comments.rs"]
mod comment_tests;

#[derive(Default)]
pub(crate) struct ScannedFiles {
    pub annotations: Vec<Annotation>,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

// @req SCS-SCAN-001
fn language(path: &Path) -> Option<Language> {
    Some(match path.extension()?.to_str()? {
        "rs" => tree_sitter_rust::LANGUAGE.into(),
        "ts" => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        "js" => tree_sitter_javascript::LANGUAGE.into(),
        "dart" => tree_sitter_dart::LANGUAGE.into(),
        "go" => tree_sitter_go::LANGUAGE.into(),
        "py" => tree_sitter_python::LANGUAGE.into(),
        _ => return None,
    })
}

// @req SCS-SCAN-002
fn test_filename(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    name.starts_with("test_") || name.contains("_test.") || name.contains(".test.")
}

// @req SCS-SCAN-001
fn annotations(
    file: &str,
    source: &str,
    kind: Kind,
    grammar: Language,
    parser: &mut Parser,
) -> Result<Vec<Annotation>, String> {
    parser.set_language(&grammar).map_err(|e| e.to_string())?;
    let tree = parser.parse(source, None).ok_or("could not parse source")?;
    let lines: Vec<_> = source.lines().collect();
    let mut result = Vec::new();
    let mut cursor = tree.walk();
    loop {
        let node = cursor.node();
        let comment = node.kind().contains("comment");
        if comment {
            let text = &source[node.byte_range()];
            if text.starts_with("//") || text.starts_with('#') {
                let row = node.start_position().row;
                let mut words = text
                    .trim_start_matches(['/', '#', '!'])
                    .split_whitespace()
                    .peekable();
                while let Some(word) = words.next() {
                    if word == "@req"
                        && let Some(&id) = words.peek()
                        && id != "@req"
                    {
                        result.push(Annotation {
                            file: file.to_owned(),
                            line: row + 1,
                            req_id: id.to_string(),
                            kind,
                            snippet: lines[row.saturating_sub(1)..lines.len().min(row + 2)]
                                .join("\n"),
                        });
                        words.next();
                    }
                }
            }
        } else if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return Ok(result);
            }
        }
    }
}

// @req SCS-ERR-002
// @req SCS-SCAN-002
pub(crate) fn collect(project: &Path, source: &Path, tests: &Path) -> ScannedFiles {
    let mut result = ScannedFiles::default();
    let mut files: BTreeMap<PathBuf, bool> = BTreeMap::new();
    for (dir, is_test_root) in [(source, false), (tests, true)] {
        let root = match dir.canonicalize().and_then(|root| {
            if root.is_dir() {
                Ok(root)
            } else {
                Err(std::io::Error::other("expected a directory"))
            }
        }) {
            Ok(path) => path,
            Err(e) => {
                result.errors.push(format!("{}: {e}", dir.display()));
                continue;
            }
        };
        let mut found = false;
        for entry in WalkDir::new(&root).sort_by_file_name() {
            match entry {
                Ok(entry) if entry.file_type().is_file() && language(entry.path()).is_some() => {
                    found = true;
                    let test = files.entry(entry.into_path()).or_default();
                    *test |= is_test_root;
                }
                Ok(_) => {}
                Err(e) => result.errors.push(e.to_string()),
            }
        }
        if !found && !is_test_root {
            result
                .warnings
                .push(format!("{}: no supported source files", dir.display()));
        }
    }
    let mut parser = Parser::new();
    for (path, in_tests) in files {
        let Some(relative) = pathdiff::diff_paths(&path, project) else {
            result.errors.push(format!(
                "{}: cannot form project-relative path",
                path.display()
            ));
            continue;
        };
        let file = relative
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let kind = if in_tests || test_filename(&path) {
            Kind::Test
        } else {
            Kind::Impl
        };
        let Some(grammar) = language(&path) else {
            continue;
        };
        match fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|src| annotations(&file, &src, kind, grammar, &mut parser))
        {
            Ok(items) => result.annotations.extend(items),
            Err(e) => result.errors.push(format!("{file}: {e}")),
        }
    }
    result
        .annotations
        .sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
    result
}
