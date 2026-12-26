#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};
use std::process::Command;

use glint_corpus::{
    CorpusData, CorpusInfo, Exports, ModuleRecord, ModuleSource, ParseStatus, SourceKind, SyntaxEra,
};

/// The build of the test corpus, dated in the future so that it is never stale: data more than 30 days old makes every
/// command warn on stderr, which a test that expects a quiet run would start failing on a month after it was written.
const BUILD: &str = "2999-01-01.0123abcd";

fn glint() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_glint"));
    command.env_remove("GLINT_CORPUS");
    command.env(
        "GLINT_CACHE_DIR",
        std::env::temp_dir().join(format!("glint-no-cache-{}", std::process::id())),
    );
    command
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("glint-closure-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn corpus_file(dir: &Path) -> PathBuf {
    corpus_of(
        dir,
        1000,
        "Base { 1 3 6 1 4 1 99 1 } DEFINITIONS ::= BEGIN Name ::= INTEGER END",
    )
}

/// A corpus of one module, `text`, published in RFC `rfc`.
fn corpus_of(dir: &Path, rfc: u32, text: &str) -> PathBuf {
    corpus_with(dir, &[(rfc, text)])
}

/// A corpus of modules, each the RFC it is published in and its text.
fn corpus_with(dir: &Path, modules: &[(u32, &str)]) -> PathBuf {
    let data = CorpusData {
        info: CorpusInfo {
            build: BUILD.to_owned(),
            notices: Vec::new(),
        },
        modules: modules
            .iter()
            .map(|&(rfc, text)| module_record(rfc, text))
            .collect(),
        ..CorpusData::default()
    };
    let path = dir.join("corpus.json");
    std::fs::write(&path, data.to_json()).unwrap();
    path
}

fn module_record(rfc: u32, text: &str) -> ModuleRecord {
    let header = text.split('}').next().unwrap();
    let (name, arcs) = header.split_once('{').unwrap();
    ModuleRecord {
        name: name.trim().to_owned(),
        oid: Some(
            arcs.split_whitespace()
                .collect::<Vec<_>>()
                .join(".")
                .parse()
                .unwrap(),
        ),
        source: ModuleSource::rfc(rfc, None, SourceKind::Extracted),
        rfc_status: None,
        obsoleted_by: Vec::new(),
        syntax_era: SyntaxEra::Neutral,
        text: text.to_owned(),
        exports: Exports::All,
        parse_status: ParseStatus::Clean,
        sha256: String::new(),
    }
}

const TOP: &str = "Top { 1 3 6 1 4 1 99 3 } DEFINITIONS ::= BEGIN
IMPORTS Name FROM Base { 1 3 6 1 4 1 99 1 };
Thing ::= SEQUENCE { name Name }
END
";

/// The names in `dir`, sorted.
fn entries(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn closure_writes_one_file_per_module_with_the_order_and_sources() {
    let dir = scratch("ok");
    let corpus = corpus_file(&dir);
    let top = dir.join("top.asn");
    std::fs::write(&top, TOP).unwrap();
    let out = dir.join("out");
    let output = glint()
        .arg("closure")
        .arg("--corpus")
        .arg(&corpus)
        .arg(&top)
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert_eq!(stderr, "");
    assert_eq!(entries(&out), ["combined.asn", "modules", "modules.tsv"]);
    assert_eq!(entries(&out.join("modules")), ["Base.asn", "Top.asn"]);
    let table = std::fs::read_to_string(out.join("modules.tsv")).unwrap();
    assert_eq!(
        table,
        format!(
            "Base\tdependency\trfc1000#Base\nTop\tinput\t{}\n",
            top.display()
        )
    );
    assert_eq!(
        std::fs::read_to_string(out.join("modules/Top.asn")).unwrap(),
        TOP
    );
    let combined = std::fs::read_to_string(out.join("combined.asn")).unwrap();
    assert!(combined.contains("Base { 1 3 6 1 4 1 99 1 } DEFINITIONS"));
    assert!(combined.ends_with(TOP), "{combined}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_dependency_with_the_name_of_an_input_is_written_under_a_name_of_its_own() {
    let dir = scratch("same-name");
    let corpus = corpus_file(&dir);
    let base = dir.join("base.asn");
    std::fs::write(
        &base,
        "Base { 1 3 6 1 4 1 99 2 } DEFINITIONS ::= BEGIN\nOther ::= BOOLEAN\nEND\n",
    )
    .unwrap();
    let top = dir.join("top.asn");
    std::fs::write(
        &top,
        "Top { 1 3 6 1 4 1 99 3 } DEFINITIONS ::= BEGIN\nIMPORTS Name FROM Base { 1 3 6 1 4 1 99 1 }\n\
         Other FROM Base { 1 3 6 1 4 1 99 2 };\nThing ::= SEQUENCE { name Name, other Other }\nEND\n",
    )
    .unwrap();
    let out = dir.join("out");
    let output = glint()
        .arg("closure")
        .arg("--corpus")
        .arg(&corpus)
        .arg(&base)
        .arg(&top)
        .arg("--rename")
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(
        stderr.contains(
            "rfc1000#Base: renamed to Base-rfc1000, since the set needs another module named Base"
        ),
        "{stderr}"
    );
    assert_eq!(
        entries(&out.join("modules")),
        ["Base-rfc1000.asn", "Base.asn", "Top.asn"]
    );
    let table = std::fs::read_to_string(out.join("modules.tsv")).unwrap();
    assert!(
        table.contains("Base-rfc1000\tdependency\trfc1000#Base\n"),
        "{table}"
    );
    let top = std::fs::read_to_string(out.join("modules/Top.asn")).unwrap();
    assert!(
        top.contains("FROM Base-rfc1000 { 1 3 6 1 4 1 99 1 }"),
        "{top}"
    );
    assert!(top.contains("FROM Base { 1 3 6 1 4 1 99 2 }"), "{top}");
    let dependency = std::fs::read_to_string(out.join("modules/Base-rfc1000.asn")).unwrap();
    assert!(
        dependency.starts_with("Base-rfc1000 { 1 3 6 1 4 1 99 1 }"),
        "{dependency}"
    );
    let combined = std::fs::read_to_string(out.join("combined.asn")).unwrap();
    assert!(
        combined.contains(
            "-- Modules renamed, since the set needs two modules of their name:\n--   rfc1000#Base: Base -> Base-rfc1000"
        ),
        "{combined}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

const PLACEHOLDER: &str = "Top { 1 3 6 1 4 1 99 TBD } DEFINITIONS ::= BEGIN
IMPORTS Name FROM Base { 1 3 6 1 4 1 99 1 };
Thing ::= SEQUENCE { name Name }
END
";

#[test]
fn renumber_gives_a_placeholder_arc_a_number() {
    let dir = scratch("renumber");
    let corpus = corpus_file(&dir);
    let top = dir.join("top.asn");
    std::fs::write(&top, PLACEHOLDER).unwrap();
    let out = dir.join("out");
    let output = glint()
        .arg("closure")
        .arg("--corpus")
        .arg(&corpus)
        .arg(&top)
        .arg("--renumber")
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(
        stderr.contains("OID: module Top gets arc 10000 (auto-assigned) in Top (TBD)"),
        "{stderr}"
    );
    let module = std::fs::read_to_string(out.join("modules/Top.asn")).unwrap();
    assert!(
        module.starts_with("Top { 1 3 6 1 4 1 99 10000 }"),
        "{module}"
    );
    let combined = std::fs::read_to_string(out.join("combined.asn")).unwrap();
    assert!(
        combined.contains("--   module Top: 10000, auto-assigned, in Top (TBD)"),
        "{combined}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn without_renumber_a_placeholder_arc_is_left_with_a_warning() {
    let dir = scratch("no-renumber");
    let corpus = corpus_file(&dir);
    let top = dir.join("top.asn");
    std::fs::write(&top, PLACEHOLDER).unwrap();
    let out = dir.join("out");
    let output = glint()
        .arg("closure")
        .arg("--corpus")
        .arg(&corpus)
        .arg(&top)
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    let warning = "OID: module Top has no number for its last arc in Top (TBD)";
    assert!(
        stderr.contains(&format!(
            "glint: warning: {warning} (--renumber gives it a number)"
        )),
        "{stderr}"
    );
    assert_eq!(
        std::fs::read_to_string(out.join("modules/Top.asn")).unwrap(),
        PLACEHOLDER
    );
    let combined = std::fs::read_to_string(out.join("combined.asn")).unwrap();
    assert!(
        combined.contains(&format!(
            "--   {warning} (the renumber option gives it a number)"
        )),
        "{combined}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn renumber_leaves_a_placeholder_arc_of_an_rfc_with_a_warning() {
    let dir = scratch("renumber-rfc");
    let isis = "Isis { 1 3 6 1 4 1 99 4 } DEFINITIONS ::= BEGIN\nid-isis OBJECT IDENTIFIER ::= { 1 3 6 1 4 1 99 5 TBD }\nEND";
    let corpus = corpus_of(&dir, 1142, isis);
    let out = dir.join("out");
    let output = glint()
        .arg("closure")
        .arg("--corpus")
        .arg(&corpus)
        .arg("--module")
        .arg("rfc1142#Isis")
        .arg("--renumber")
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    let warning = "OID: value id-isis has no number for its last arc in Isis (TBD), as published in rfc1142 (only a \
                   correction of the document, such as an RFC erratum, can number it; --renumber numbers drafts and \
                   input files only)";
    assert!(
        stderr.contains(&format!("glint: warning: {warning}")),
        "{stderr}"
    );
    assert_eq!(
        std::fs::read_to_string(out.join("modules/Isis.asn")).unwrap(),
        format!("{isis}\n")
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn without_rename_two_modules_of_one_name_exit_one_and_say_how_to_fix_it() {
    let dir = scratch("same-name-error");
    let corpus = corpus_file(&dir);
    let base = dir.join("base.asn");
    std::fs::write(
        &base,
        "Base { 1 3 6 1 4 1 99 2 } DEFINITIONS ::= BEGIN\nOther ::= BOOLEAN\nEND\n",
    )
    .unwrap();
    let top = dir.join("top.asn");
    std::fs::write(
        &top,
        "Top { 1 3 6 1 4 1 99 3 } DEFINITIONS ::= BEGIN\nIMPORTS Name FROM Base { 1 3 6 1 4 1 99 1 }\n\
         Other FROM Base { 1 3 6 1 4 1 99 2 };\nThing ::= SEQUENCE { name Name, other Other }\nEND\n",
    )
    .unwrap();
    let out = dir.join("out");
    let output = glint()
        .arg("closure")
        .arg("--corpus")
        .arg(&corpus)
        .arg(&base)
        .arg(&top)
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&format!(
            "glint: error: the set needs 2 modules named Base ({}, rfc1000#Base), and a compiler that finds \
             modules by name takes one; --rename gives each module a name of its own",
            base.display()
        )),
        "{stderr}"
    );
    assert!(!out.exists(), "nothing is written");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn closure_starts_from_a_corpus_module() {
    let dir = scratch("corpus-ref");
    let corpus = corpus_file(&dir);
    let out = dir.join("out");
    let output = glint()
        .arg("closure")
        .arg("--corpus")
        .arg(&corpus)
        .args(["--module", "rfc1000#Base", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(output.status.success());
    let table = std::fs::read_to_string(out.join("modules.tsv")).unwrap();
    assert_eq!(table, "Base\tinput\trfc1000#Base\n");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_incomplete_set_exits_one_with_one_line_and_writes_nothing() {
    let dir = scratch("missing");
    let corpus = corpus_file(&dir);
    let top = dir.join("top.asn");
    std::fs::write(
        &top,
        "Top DEFINITIONS ::= BEGIN IMPORTS X FROM Gone { 1 9 9 }; Y ::= X END\n",
    )
    .unwrap();
    let out = dir.join("out");
    let output = glint()
        .arg("closure")
        .arg("--corpus")
        .arg(&corpus)
        .arg(&top)
        .args(["--module", "rfc2000#Nothing", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    let errors: Vec<&str> = stderr
        .lines()
        .filter(|l| l.starts_with("glint: error:"))
        .collect();
    assert_eq!(errors.len(), 1, "{stderr}");
    assert!(
        errors[0].contains("rfc2000#Nothing: not in the corpus"),
        "{stderr}"
    );
    assert!(!out.exists(), "nothing is written");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_missing_import_is_named_with_its_identifier_and_the_option_that_allows_it() {
    let dir = scratch("gone");
    let corpus = corpus_file(&dir);
    let top = dir.join("top.asn");
    std::fs::write(
        &top,
        "Top DEFINITIONS ::= BEGIN IMPORTS X FROM Gone { 1 9 9 }; Y ::= X END\n",
    )
    .unwrap();
    let output = glint()
        .arg("closure")
        .arg("--corpus")
        .arg(&corpus)
        .arg(&top)
        .arg("-o")
        .arg(dir.join("out"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("glint: error: Gone (not found; FROM { 1 9 9 }; imported by Top); --allow-missing writes the set without what is not found"),
        "{stderr}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_directory_that_is_not_empty_is_refused() {
    let dir = scratch("busy");
    let corpus = corpus_file(&dir);
    let top = dir.join("top.asn");
    std::fs::write(&top, TOP).unwrap();
    let output = glint()
        .arg("closure")
        .arg("--corpus")
        .arg(&corpus)
        .arg(&top)
        .arg("-o")
        .arg(&dir)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("is not empty"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Modules of RFC 1000: `Top`, which imports RFC 2000's `Base`, and two named `Twin`.
const TOP_1000: (u32, &str) = (1000, TOP);
const TWIN_4: (u32, &str) = (
    1000,
    "Twin { 1 3 6 1 4 1 99 4 } DEFINITIONS ::= BEGIN A ::= NULL END",
);
const TWIN_5: (u32, &str) = (
    1000,
    "Twin { 1 3 6 1 4 1 99 5 } DEFINITIONS ::= BEGIN B ::= NULL END",
);
const BASE_2000: (u32, &str) = (
    2000,
    "Base { 1 3 6 1 4 1 99 1 } DEFINITIONS ::= BEGIN Name ::= INTEGER END",
);

/// Runs `glint closure` with `args` and gives the exit code, standard error, and `modules.tsv` if it was written.
fn closure_of(corpus: &Path, out: &Path, args: &[&str]) -> (Option<i32>, String, Option<String>) {
    let output = glint()
        .arg("closure")
        .arg("--corpus")
        .arg(corpus)
        .args(args)
        .arg("-o")
        .arg(out)
        .output()
        .unwrap();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
        std::fs::read_to_string(out.join("modules.tsv")).ok(),
    )
}

#[test]
fn document_starts_from_every_module_of_the_document() {
    let dir = scratch("document");
    let corpus = corpus_with(&dir, &[TOP_1000, TWIN_4, TWIN_5, BASE_2000]);
    let out = dir.join("out");
    let (code, stderr, table) = closure_of(&corpus, &out, &["--document", "RFC1000", "--rename"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        table.unwrap(),
        "Base\tdependency\trfc2000#Base\n\
         Top\tinput\trfc1000#Top\n\
         Twin-rfc1000-1-3-6-1-4-1-99-4\tinput\trfc1000#Twin@1.3.6.1.4.1.99.4\n\
         Twin-rfc1000-1-3-6-1-4-1-99-5\tinput\trfc1000#Twin@1.3.6.1.4.1.99.5\n"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn several_documents_and_modules_are_each_written_once() {
    let dir = scratch("document-twice");
    let corpus = corpus_with(&dir, &[TOP_1000, BASE_2000]);
    let out = dir.join("out");
    let args = [
        "--module",
        "rfc1000#Top",
        "--module",
        "rfc1000#Top",
        "--document",
        "rfc1000",
        "--document",
        "rfc2000",
    ];
    let (code, stderr, table) = closure_of(&corpus, &out, &args);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        table.unwrap(),
        "Base\tinput\trfc2000#Base\nTop\tinput\trfc1000#Top\n"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_document_with_no_module_in_the_corpus_is_an_error_that_names_it() {
    let dir = scratch("document-unknown");
    let corpus = corpus_with(&dir, &[TOP_1000, TWIN_4, TWIN_5, BASE_2000]);
    let out = dir.join("out");
    let args = ["--document", "rfc2000", "--document", "rfc3000"];
    let (code, stderr, _) = closure_of(&corpus, &out, &args);
    assert_eq!(code, Some(1));
    assert_eq!(
        stderr,
        "glint: error: rfc3000: the corpus has no module of this document\n"
    );
    assert!(!out.exists(), "nothing is written");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn allow_missing_writes_the_set_with_a_warning_that_asks_for_the_module() {
    let dir = scratch("allow-missing");
    let corpus = corpus_with(&dir, &[TOP_1000]);
    let out = dir.join("out");
    let args = ["--document", "rfc1000", "--allow-missing"];
    let (code, stderr, table) = closure_of(&corpus, &out, &args);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(table.unwrap(), "Top\tinput\trfc1000#Top\n");
    assert_eq!(
        stderr,
        "glint: warning: Base (not found; FROM { 1 3 6 1 4 1 99 1 }; imported by Top) (the set is incomplete \
         without it)\n\
         glint: If a missing module is published, please report its canonical URL (where its publisher hosts it) to \
         the Glint maintainers or at https://github.com/turbolight-solutions/glint/issues/ so that it can be added.\n"
    );
    let combined = std::fs::read_to_string(out.join("combined.asn")).unwrap();
    assert!(combined.starts_with("-- INCOMPLETE: "), "{combined}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn allow_missing_does_not_hide_two_modules_of_one_name() {
    let dir = scratch("allow-missing-same-name");
    let corpus = corpus_with(&dir, &[TOP_1000, TWIN_4, TWIN_5]);
    let out = dir.join("out");
    let args = ["--document", "rfc1000", "--allow-missing"];
    let (code, stderr, table) = closure_of(&corpus, &out, &args);
    assert_eq!((code, table), (Some(1), None));
    assert!(
        stderr.contains("the set needs 2 modules named Twin"),
        "{stderr}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn several_missing_modules_each_warn_and_the_request_to_report_them_is_made_once() {
    let dir = scratch("allow-missing-several");
    let two = "Two { 1 3 6 1 4 1 99 6 } DEFINITIONS ::= BEGIN IMPORTS X FROM Gone Y FROM Lost; Z ::= X END";
    let corpus = corpus_with(&dir, &[(1000, two)]);
    let args = ["--document", "rfc1000", "--allow-missing"];
    let (code, stderr, _) = closure_of(&corpus, &dir.join("out"), &args);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(stderr.matches("glint: warning: ").count(), 2, "{stderr}");
    assert_eq!(stderr.matches("please report").count(), 1, "{stderr}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_missing_import_and_two_modules_of_one_name_name_both_options() {
    let dir = scratch("both-hints");
    let corpus = corpus_with(&dir, &[TOP_1000, TWIN_4, TWIN_5]);
    let out = dir.join("out");
    let (code, stderr, _) = closure_of(&corpus, &out, &["--document", "rfc1000"]);
    assert_eq!(code, Some(1));
    assert!(stderr.contains("--rename gives"), "{stderr}");
    assert!(stderr.contains("--allow-missing writes"), "{stderr}");
    assert!(!out.exists(), "nothing is written");
    let args = ["--document", "rfc1000", "--rename", "--allow-missing"];
    let (code, stderr, _) = closure_of(&corpus, &out, &args);
    assert_eq!(code, Some(0), "{stderr}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_module_given_as_a_document_points_to_the_module_option() {
    let dir = scratch("document-module");
    let corpus = corpus_with(&dir, &[TOP_1000]);
    let args = ["--document", "rfc1000#Top"];
    let (code, stderr, _) = closure_of(&corpus, &dir.join("out"), &args);
    assert_eq!(code, Some(1));
    assert_eq!(
        stderr,
        "glint: error: rfc1000#Top: not a document; --module takes one module of a document\n"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_empty_document_is_refused() {
    let dir = scratch("document-empty");
    let corpus = corpus_with(&dir, &[TOP_1000]);
    let (code, stderr, _) = closure_of(&corpus, &dir.join("out"), &["--document", ""]);
    assert_eq!(code, Some(2));
    assert!(stderr.contains("--document"), "{stderr}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_pin_that_matches_no_module_is_warned_about() {
    let dir = scratch("unmatched-pin");
    let corpus = corpus_file(&dir);
    let run = |pin: &str, out: &str| {
        let output = glint()
            .args(["closure", "--module", "rfc1000#Base", "--pin", pin])
            .arg("--corpus")
            .arg(&corpus)
            .arg("-o")
            .arg(dir.join(out))
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stderr).unwrap()
    };
    for (name, pin) in [("Base", "rfc9999"), ("Bose", "rfc1000")] {
        let stderr = run(&format!("{name}={pin}"), name);
        let warning = format!(
            "glint: warning: the pin of `{name}` to `{pin}` matches no module in the corpus"
        );
        assert!(stderr.contains(&warning), "{stderr}");
    }
    let stderr = run("Base=rfc1000", "matched");
    assert!(!stderr.contains("the pin of"), "{stderr}");
}
