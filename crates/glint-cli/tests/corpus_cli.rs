#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::PathBuf;
use std::process::{Command, Output};

use glint_corpus::{
    CorpusData, CorpusInfo, Exports, ModuleRecord, ModuleSource, ParseStatus, SourceKind, SyntaxEra,
};

/// Dated in the future so that it is never stale, which every command would warn about.
const BUILD: &str = "2999-01-01.0123abcd";

const CLASSES: &str = "Classes DEFINITIONS ::= BEGIN
ATTRIBUTE ::= CLASS { &id INTEGER } WITH
  SYNTAX { ID &id }
END";
const USER: &str = "User DEFINITIONS ::= BEGIN
IMPORTS ATTRIBUTE FROM Classes;
a ATTRIBUTE ::= { ID 1 }
END";
const OTHER: &str = "Other DEFINITIONS ::= BEGIN
ATTRIBUTE ::= SEQUENCE { attribute ATTRIBUTE OPTIONAL }
END";
const LOST: &str = "Lost DEFINITIONS ::= BEGIN
IMPORTS ATTRIBUTE FROM Nowhere;
END";

fn module(rfc: u32, name: &str, oid: Option<&str>, text: &str) -> ModuleRecord {
    ModuleRecord {
        name: name.to_owned(),
        oid: oid.map(|oid| oid.parse().unwrap()),
        source: ModuleSource::rfc(rfc, None, SourceKind::Extracted),
        rfc_status: None,
        obsoleted_by: if rfc == 3 { vec![4] } else { Vec::new() },
        syntax_era: SyntaxEra::Neutral,
        text: text.to_owned(),
        exports: Exports::All,
        parse_status: ParseStatus::Clean,
        sha256: String::new(),
    }
}

/// Runs `glint corpus search` with `args` on the test corpus, in a directory named for the test.
fn search(test: &str, args: &[&str]) -> Output {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("glint-corpus-cli-{test}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let data = CorpusData {
        info: CorpusInfo {
            build: BUILD.to_owned(),
            notices: Vec::new(),
        },
        modules: vec![
            module(1, "Classes", None, CLASSES),
            module(2, "User", None, USER),
            module(3, "Other", None, OTHER),
            module(4, "Lost", None, LOST),
            module(5, "Twin", Some("1.2.1"), "Twin DEFINITIONS ::= BEGIN END"),
            module(5, "Twin", Some("1.2.2"), "Twin DEFINITIONS ::= BEGIN END"),
        ],
        ..CorpusData::default()
    };
    let path = dir.join("corpus.json");
    std::fs::write(&path, data.to_json()).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_glint"))
        .env("GLINT_CACHE_DIR", &dir)
        .args(["corpus", "search", "--corpus"])
        .arg(&path)
        .args(args)
        .output()
        .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    output
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

#[test]
fn unquoted_words_find_a_clause_that_is_split_over_lines() {
    let output = search("clause", &["WITH", "SYNTAX"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout(&output),
        "rfc1#Classes:2: ATTRIBUTE ::= CLASS { &id INTEGER } WITH SYNTAX { ID &id }

1 match in 1 module
"
    );
}

#[test]
fn a_name_lists_its_definitions_first_and_says_what_each_match_is() {
    let output = search("name", &["ATTRIBUTE"]);
    assert_eq!(
        stdout(&output),
        "rfc1#Classes:2: [class] ATTRIBUTE ::= CLASS { &id INTEGER } WITH
rfc3#Other:2: [type, obsoleted RFC] ATTRIBUTE ::= SEQUENCE { attribute ATTRIBUTE OPTIONAL }
rfc4#Lost:2: [import] IMPORTS ATTRIBUTE FROM Nowhere;
rfc2#User:2: [import] IMPORTS ATTRIBUTE FROM Classes;
rfc2#User:3: a ATTRIBUTE ::= { ID 1 }
rfc3#Other:2: [obsoleted RFC] ATTRIBUTE ::= SEQUENCE { attribute ATTRIBUTE OPTIONAL }

2 definitions, 4 other matches in 3 modules
"
    );
}

#[test]
fn a_definition_narrows_the_uses_and_sets_the_undetermined_apart() {
    let output = search("narrow", &["ATTRIBUTE", "--definition", "rfc1#Classes"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout(&output),
        "rfc1#Classes:2: [class] ATTRIBUTE ::= CLASS { &id INTEGER } WITH
rfc2#User:2: [import] IMPORTS ATTRIBUTE FROM Classes;
rfc2#User:3: a ATTRIBUTE ::= { ID 1 }

may use this or another definition (unresolved import or syntax error):
rfc4#Lost:2: [import] IMPORTS ATTRIBUTE FROM Nowhere;

1 definition, 2 other matches in 1 module, 1 undetermined in 1 module
"
    );
}

#[test]
fn json_has_the_same_matches() {
    let output = search("json", &["ATTRIBUTE", "--format", "json"]);
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["definitions"].as_array().unwrap().len(), 2);
    assert_eq!(json["definitions"][0]["kind"], "class");
    assert_eq!(json["matches"]["total"], 4);
    assert_eq!(json["matches"]["modules"].as_array().unwrap().len(), 3);
}

#[test]
fn nothing_found_is_exit_1_and_suggests_the_spelling_the_corpus_has() {
    let output = search("none", &["with", "syntax"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout(&output), "");
    assert!(stderr(&output).contains("did you mean `WITH SYNTAX`?"));
}

#[test]
fn a_query_or_definition_that_cannot_be_used_is_exit_2() {
    for (args, message) in [
        (&["{"][..], "needs a word"),
        (
            &["WITH", "SYNTAX", "--definition", "rfc1#Classes"],
            "single name",
        ),
        (
            &["ATTRIBUTE", "--definition", "rfc2#User"],
            "does not define",
        ),
        (
            &["ATTRIBUTE", "--definition", "rfc9#None"],
            "not in the corpus",
        ),
        (
            &["T", "--definition", "rfc5#Twin"],
            "add @OID (1.2.1, 1.2.2)",
        ),
    ] {
        let output = search("bad", args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(stderr(&output).contains(message), "{}", stderr(&output));
    }
}
