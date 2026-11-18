use sdd_coverage::{Kind, ScanPaths, scan};
use std::{collections::HashSet, fs, path::Path};
use tree_sitter::{Parser, Query, QueryCursor, StreamingIterator};
use walkdir::WalkDir;

// @req SCS-SELF-001
#[test]
fn every_rust_test_has_its_own_known_requirement() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let paths = ScanPaths {
        requirements: root.join("requirements.yaml"),
        tasks: root.join("tasks.yaml"),
        source: root.join("src"),
        tests: root.join("tests"),
    };
    let report = scan(&paths).unwrap();
    let linked: HashSet<_> = report
        .annotations
        .iter()
        .filter(|a| a.kind == Kind::Test && !a.orphan)
        .map(|a| (a.file.as_str(), a.line))
        .collect();
    let grammar = tree_sitter_rust::LANGUAGE.into();
    let mut parser = Parser::new();
    parser.set_language(&grammar).unwrap();
    let functions = Query::new(&grammar, "(function_item) @function").unwrap();
    for dir in [&paths.source, &paths.tests] {
        for entry in WalkDir::new(dir) {
            let entry = entry.unwrap();
            let path = entry.path();
            if path.extension().is_none_or(|ext| ext != "rs") {
                continue;
            }
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/");
            let source = fs::read_to_string(path).unwrap();
            let tree = parser.parse(&source, None).unwrap();
            let mut cursor = QueryCursor::new();
            let mut matches = cursor.matches(&functions, tree.root_node(), source.as_bytes());
            while let Some(found) = matches.next() {
                let function = found.captures[0].node;
                let mut is_test = false;
                let mut has_link = false;
                let mut previous = function.prev_named_sibling();
                while let Some(node) = previous {
                    match node.kind() {
                        "attribute_item" => {
                            let name = node.named_child(0).and_then(|attr| attr.named_child(0));
                            is_test |= name.is_some_and(|n| {
                                source[n.byte_range()].rsplit("::").next() == Some("test")
                            });
                        }
                        "line_comment" => {
                            has_link |=
                                linked.contains(&(relative.as_str(), node.start_position().row + 1))
                        }
                        "block_comment" => {}
                        _ => break,
                    }
                    previous = node.prev_named_sibling();
                }
                assert!(
                    !is_test || has_link,
                    "{relative}:{}: test needs its own @req",
                    function.start_position().row + 1
                );
            }
        }
    }
}
