use super::*;

// @req SCS-SCAN-001
#[test]
fn each_grammar_reports_distinct_comment_lines_and_preserves_repeated_ids() {
    let mut parser = Parser::new();
    for ext in ["rs", "ts", "js", "dart", "go", "py"] {
        let name = format!("example.{ext}");
        let prefix = if ext == "py" { "#" } else { "//" };
        let source = format!("{prefix} @req A @req B\r\n{prefix} @req A\r\n");
        let found = annotations(
            &name,
            &source,
            Kind::Impl,
            language(Path::new(&name)).unwrap(),
            &mut parser,
        )
        .unwrap();
        let locations: Vec<_> = found.iter().map(|a| (a.line, a.req_id.as_str())).collect();
        assert_eq!(locations, [(1, "A"), (1, "B"), (2, "A")], "{ext}");
    }
}

// @req SCS-SCAN-001
#[test]
fn ignores_block_comments_and_strings_but_reads_trailing_line_comments() {
    let source = r###"/* // @req BLOCK */
fn sample() { let _ = r#"/// @req STRING"#; } // @req REAL"###;
    let found = annotations(
        "demo.rs",
        source,
        Kind::Impl,
        tree_sitter_rust::LANGUAGE.into(),
        &mut Parser::new(),
    )
    .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!((&*found[0].req_id, found[0].line), ("REAL", 2));
}

// @req SCS-SCAN-002
#[test]
fn file_patterns_apply_to_filename_only() {
    for name in ["test_demo.py", "demo_test.go", "demo.test.ts"] {
        assert!(test_filename(Path::new(name)));
    }
    for name in ["test_helpers/demo.rs", "contest.py", "demo_tests.rs"] {
        assert!(!test_filename(Path::new(name)));
    }
}
