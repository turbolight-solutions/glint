#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use glint_check::{ClosureInput, ClosureOptions, closure, combined_file};
use glint_corpus::{
    Corpus, CorpusData, CorpusInfo, CorpusProvider, Exports, ModuleRecord, ModuleSource,
    ParseStatus, SourceKind, SyntaxEra,
};
use glint_wasm::{ClosureRequest, Service, ServiceError};
use serde_json::{Value, json};

const BUILD: &str = "2026-12-05.0123abcd";

fn record(rfc: u32, name: &str, oid: &str, body: &str) -> ModuleRecord {
    ModuleRecord {
        name: name.to_owned(),
        oid: Some(oid.parse().unwrap()),
        source: ModuleSource::rfc(rfc, None, SourceKind::Extracted),
        rfc_status: None,
        obsoleted_by: Vec::new(),
        syntax_era: SyntaxEra::Neutral,
        text: format!(
            "{name} {{ {} }} DEFINITIONS ::= BEGIN {body} END",
            oid.replace('.', " ")
        ),
        exports: Exports::All,
        parse_status: ParseStatus::Clean,
        sha256: String::new(),
    }
}

/// RFC 1000 has `Top`, which imports its `Base`; RFC 2000 has two modules named `Twin`; RFC 3000 imports a module that
/// is nowhere.
fn data() -> CorpusData {
    CorpusData {
        info: CorpusInfo {
            build: BUILD.to_owned(),
            notices: Vec::new(),
        },
        modules: vec![
            record(1000, "Base", "1.2.1", "T ::= INTEGER"),
            record(
                1000,
                "Top",
                "1.2.2",
                "IMPORTS T FROM Base { 1 2 1 }; V ::= T",
            ),
            record(2000, "Twin", "1.2.3", "A ::= NULL"),
            record(2000, "Twin", "1.2.4", "B ::= NULL"),
            record(
                3000,
                "Lonely",
                "1.2.5",
                "IMPORTS X FROM Gone { 1 9 9 }; Y ::= X",
            ),
        ],
        ..CorpusData::default()
    }
}

fn answer(request: Value) -> Result<Value, ServiceError> {
    answer_over(&data(), request)
}

fn answer_over(corpus: &CorpusData, request: Value) -> Result<Value, ServiceError> {
    let mut service = Service::default();
    service.load_corpus(&corpus.to_json()).unwrap();
    let request: ClosureRequest = serde_json::from_value(request).unwrap();
    service
        .closure(&request)
        .map(|response| serde_json::to_value(response).unwrap())
}

/// Name, role and source of every module of the file.
fn rows(answer: &Value) -> Vec<(&str, &str, &str)> {
    answer["modules"]
        .as_array()
        .unwrap_or_else(|| panic!("no file: {answer}"))
        .iter()
        .map(|m| {
            (
                m["name"].as_str().unwrap(),
                m["role"].as_str().unwrap(),
                m["source"].as_str().unwrap(),
            )
        })
        .collect()
}

#[test]
fn a_corpus_document_gives_the_file_the_command_line_writes() {
    let answer = answer(json!({ "source": "rfc1000" })).unwrap();
    assert_eq!(answer["result"], "file");
    assert_eq!(
        rows(&answer),
        [
            ("Base", "input", "rfc1000#Base"),
            ("Top", "input", "rfc1000#Top")
        ]
    );
    let corpus = Corpus::from_data(data());
    let inputs = [0, 1].map(|record| ClosureInput::Corpus { record });
    let expected = closure(&inputs, &corpus, &[], ClosureOptions::default()).unwrap();
    assert_eq!(
        answer["text"],
        combined_file(&expected, &corpus.info().build)
    );
}

#[test]
fn one_module_of_a_corpus_document_brings_its_siblings_as_dependencies() {
    let request = json!({ "source": "rfc1000", "module": { "name": "Top", "oid": "1.2.2" } });
    let answer = answer(request).unwrap();
    assert_eq!(
        rows(&answer),
        [
            ("Base", "dependency", "rfc1000#Base"),
            ("Top", "input", "rfc1000#Top")
        ]
    );
}

const PASTED: &str = "Base { 1 2 1 } DEFINITIONS ::= BEGIN T ::= BOOLEAN END
Top DEFINITIONS ::= BEGIN IMPORTS T FROM Base { 1 2 1 }; V ::= T END
Unused DEFINITIONS ::= BEGIN W ::= NULL END";

#[test]
fn one_module_of_a_pasted_text_takes_its_siblings_from_the_paste() {
    let document = json!({ "content": PASTED, "name": "mine.asn" });
    let answer = answer(json!({ "document": document, "module": { "name": "Top" } })).unwrap();
    assert_eq!(
        rows(&answer),
        [
            ("Base", "dependency", "mine.asn#Base"),
            ("Top", "input", "mine.asn#Top")
        ]
    );
    let text = answer["text"].as_str().unwrap();
    assert!(text.contains("T ::= BOOLEAN"), "{text}");
}

#[test]
fn a_pasted_text_exports_every_module() {
    let document = json!({ "content": PASTED, "name": "mine.asn" });
    let answer = answer(json!({ "document": document })).unwrap();
    let names: Vec<&str> = rows(&answer).iter().map(|row| row.0).collect();
    assert_eq!(names, ["Base", "Top", "Unused"]);
    assert!(rows(&answer).iter().all(|row| row.1 == "input"));
}

#[test]
fn the_modules_of_an_internet_draft_are_extracted_from_its_text() {
    let draft = "Internet-Draft                                                 Dec 2026

Appendix A.  ASN.1 Module

   Mine DEFINITIONS ::= BEGIN
   IMPORTS T FROM Base { 1 2 1 };
   V ::= T
   END
";
    let document = json!({ "content": draft, "name": "draft-x-mine-00.txt" });
    let answer = answer(json!({ "document": document })).unwrap();
    assert_eq!(
        rows(&answer),
        [
            ("Base", "dependency", "rfc1000#Base"),
            ("Mine", "input", "draft-x-mine-00.txt#Mine")
        ]
    );
}

#[test]
fn two_modules_of_one_name_are_a_problem_until_rename() {
    let refused = answer(json!({ "source": "rfc2000" })).unwrap();
    assert_eq!(
        refused,
        json!({ "result": "problems", "problems": [{
            "kind": "same_name",
            "name": "Twin",
            "sources": ["rfc2000#Twin@1.2.3", "rfc2000#Twin@1.2.4"],
        }] })
    );
    let renamed = answer(json!({ "source": "rfc2000", "rename": true })).unwrap();
    assert_eq!(renamed["result"], "file");
    assert_eq!(
        renamed["module_renames"][0],
        json!({ "source": "rfc2000#Twin@1.2.3", "from": "Twin", "to": "Twin-rfc2000-1-2-3" })
    );
}

#[test]
fn an_oid_picks_one_of_several_modules_of_a_name() {
    let of_corpus = json!({ "source": "rfc2000", "module": { "name": "Twin", "oid": "1.2.4" } });
    let of_corpus = answer(of_corpus).unwrap();
    assert_eq!(rows(&of_corpus), [("Twin", "input", "rfc2000#Twin@1.2.4")]);

    let content = "Twin { 1 2 3 } DEFINITIONS ::= BEGIN A ::= NULL END
Twin { 1 2 4 } DEFINITIONS ::= BEGIN B ::= NULL END";
    let of_text = |module: Value| {
        answer(json!({ "document": { "content": content, "name": "t.asn" }, "module": module }))
    };
    let second = of_text(json!({ "name": "Twin", "oid": "1.2.4" })).unwrap();
    assert!(second["text"].as_str().unwrap().contains("B ::= NULL"));
    assert_eq!(rows(&second).len(), 1);
    let unclear = of_text(json!({ "name": "Twin" })).unwrap_err();
    assert_eq!(unclear.code, "bad_request");
}

#[test]
fn a_missing_import_gives_an_incomplete_file_that_says_so() {
    let answer = answer(json!({ "source": "rfc3000" })).unwrap();
    assert_eq!(
        answer["warnings"],
        json!([{ "kind": "missing", "name": "Gone", "identifier": "{ 1 9 9 }", "importers": ["Lonely"] }])
    );
    let text = answer["text"].as_str().unwrap();
    assert!(text.starts_with("-- INCOMPLETE: "), "{text}");
}

#[test]
fn an_arc_without_a_number_is_a_warning_until_renumber() {
    let content = "Mine { 1 2 TBD } DEFINITIONS ::= BEGIN A ::= NULL END";
    let document = json!({ "content": content, "name": "m.asn" });
    let left = answer(json!({ "document": document })).unwrap();
    assert_eq!(
        left["warnings"],
        json!([{
            "kind": "placeholder",
            "key": { "kind": "module", "name": "Mine" },
            "sites": [["Mine", "TBD"]],
        }])
    );
    let numbered = answer(json!({ "document": document, "renumber": true })).unwrap();
    assert_eq!(
        numbered["arcs"],
        json!([{
            "key": { "kind": "module", "name": "Mine" },
            "arc": "10000",
            "origin": { "kind": "auto_assigned" },
            "sites": [["Mine", "TBD"]],
        }])
    );
}

#[test]
fn what_cannot_be_exported_is_a_clear_error() {
    let code = |request: Value| answer(request).unwrap_err().code;
    assert_eq!(code(json!({ "source": "rfc9999" })), "not_found");
    let unknown = json!({ "source": "rfc1000", "module": { "name": "Nothing" } });
    assert_eq!(code(unknown), "not_found");
    let document = json!({ "content": PASTED, "name": "mine.asn" });
    let unknown = json!({ "document": document, "module": { "name": "Nothing" } });
    assert_eq!(code(unknown), "not_found");
    let no_module = json!({ "document": { "content": "Just prose.", "name": "a.txt" } });
    assert_eq!(code(no_module), "no_modules");
    assert_eq!(code(json!({})), "bad_request");
    let both = json!({ "source": "rfc1000", "document": document });
    assert_eq!(code(both), "bad_request");
}

#[test]
fn without_the_corpus_there_is_no_export() {
    let request = json!({ "document": { "content": PASTED, "name": "mine.asn" } });
    let request: ClosureRequest = serde_json::from_value(request).unwrap();
    let error = Service::default().closure(&request).err().unwrap();
    assert_eq!(error.code, "corpus_unavailable");
}

/// The answer for pasted text, exported whole or as the module `module`.
fn of_text(content: &str, module: Option<Value>) -> Result<Value, ServiceError> {
    let mut request = json!({ "document": { "content": content, "name": "t.asn" } });
    if let Some(module) = module {
        request["module"] = module;
    }
    answer(request)
}

#[test]
fn an_oid_that_the_text_does_not_have_is_not_found() {
    let one = "Solo { 1 2 4 } DEFINITIONS ::= BEGIN B ::= NULL END";
    let two = format!("{one}\nSolo {{ 1 2 5 }} DEFINITIONS ::= BEGIN C ::= NULL END");
    for content in [one, &two] {
        let wrong = json!({ "name": "Solo", "oid": "1.9.9" });
        assert_eq!(of_text(content, Some(wrong)).unwrap_err().code, "not_found");
        let malformed = json!({ "name": "Solo", "oid": "1 2 4" });
        let error = of_text(content, Some(malformed)).unwrap_err();
        assert_eq!(error.code, "bad_request");
    }
}

#[test]
fn without_an_oid_the_module_of_a_name_that_has_none_is_meant() {
    let content = "Twin { 1 2 TBD } DEFINITIONS ::= BEGIN A ::= NULL END
Twin { 1 2 4 } DEFINITIONS ::= BEGIN B ::= NULL END";
    let answer = of_text(content, Some(json!({ "name": "Twin" }))).unwrap();
    assert_eq!(rows(&answer).len(), 1);
    assert!(answer["text"].as_str().unwrap().contains("A ::= NULL"));
}

#[test]
fn modules_of_one_name_in_a_text_are_told_apart_by_their_oids() {
    let content = "Twin DEFINITIONS ::= BEGIN A ::= NULL END
Twin { 1 2 4 } DEFINITIONS ::= BEGIN B ::= NULL END
Other { 1 2 6 } DEFINITIONS ::= BEGIN C ::= NULL END";
    let answer = of_text(content, None).unwrap();
    assert_eq!(
        answer["problems"][0]["sources"],
        json!(["t.asn#Twin", "t.asn#Twin@1.2.4"])
    );
}

#[test]
fn a_module_the_checker_is_told_to_ignore_is_not_exported() {
    let content = "Kept DEFINITIONS ::= BEGIN A ::= NULL END";
    let ignored = "-- glint: ignore\nSkipped DEFINITIONS ::= BEGIN B ::= NULL END";
    let document = format!("# Title\n\n~~~ asn.1\n{content}\n~~~\n\n~~~ asn.1\n{ignored}\n~~~\n");
    let request =
        json!({ "document": { "content": document, "name": "d.md", "format": "markdown" } });
    let answer = answer(request).unwrap();
    assert_eq!(rows(&answer), [("Kept", "input", "d.md#Kept")]);
}

#[test]
fn an_import_by_another_name_is_a_warning_until_rename() {
    let content = "Mine DEFINITIONS ::= BEGIN IMPORTS T FROM Old { 1 2 1 }; V ::= T END";
    let rename = json!({ "importer": "Mine", "from": "Old", "to": "Base" });
    let left = of_text(content, None).unwrap();
    let mut warning = rename.clone();
    warning["kind"] = json!("import_name");
    assert_eq!(left["warnings"], json!([warning]));
    let document = json!({ "content": content, "name": "t.asn" });
    let renamed = answer(json!({ "document": document, "rename": true })).unwrap();
    assert_eq!(renamed["renames"], json!([rename]));
    assert_eq!(renamed["warnings"], json!([]));
}

#[test]
fn a_built_in_string_type_is_a_warning_until_it_is_commented_out() {
    let content = "Old { 1 2 7 } DEFINITIONS ::= BEGIN
UTF8String ::= [UNIVERSAL 12] IMPLICIT OCTET STRING
END
New { 1 2 8 } DEFINITIONS ::= BEGIN IMPORTS UTF8String FROM Old { 1 2 7 }; S ::= UTF8String END";
    let left = of_text(content, None).unwrap();
    assert_eq!(
        left["warnings"],
        json!([{ "kind": "builtin_string", "module": "Old", "name": "UTF8String" }])
    );
    let document = json!({ "content": content, "name": "t.asn" });
    let without = answer(json!({ "document": document, "builtin_strings": true })).unwrap();
    assert_eq!(
        without["builtin_definitions"],
        json!([{ "module": "Old", "name": "UTF8String" }])
    );
    assert_eq!(
        without["builtin_imports"],
        json!([{ "importer": "New", "name": "UTF8String", "from": "Old" }])
    );
    assert_eq!(without["warnings"], json!([]));
}

#[test]
fn an_arc_an_rfc_left_open_is_a_warning_that_names_the_rfc() {
    let mut corpus = data();
    let body = "id-x OBJECT IDENTIFIER ::= { 1 2 TBD }";
    corpus.modules.push(record(4000, "Open", "1.2.9", body));
    let request = json!({ "source": "rfc4000", "renumber": true });
    let answer = answer_over(&corpus, request).unwrap();
    assert_eq!(
        answer["warnings"],
        json!([{
            "kind": "published_placeholder",
            "key": { "kind": "value", "name": "id-x" },
            "document": "rfc4000",
            "sites": [["Open", "TBD"]],
        }])
    );
}

#[test]
fn arcs_too_large_for_a_javascript_number_are_text() {
    let content = "Mine { 1 2 TBD } DEFINITIONS ::= BEGIN A ::= NULL END
User { 1 2 8 } DEFINITIONS ::= BEGIN IMPORTS A FROM Mine { 1 2 18446744073709551617 }; B ::= A END";
    let of = |content: &str| {
        let document = json!({ "content": content, "name": "t.asn" });
        answer(json!({ "document": document, "renumber": true })).unwrap()
    };
    let copied = of(content);
    assert_eq!(copied["arcs"][0]["arc"], "18446744073709551617");
    assert_eq!(
        copied["arcs"][0]["origin"],
        json!({ "kind": "copied", "from": "IMPORTS of t.asn#User" })
    );

    let another =
        "Third { 1 2 9 } DEFINITIONS ::= BEGIN IMPORTS A FROM Mine { 1 2 77 }; C ::= A END";
    let conflict = of(&format!("{content}\n{another}"));
    assert_eq!(
        conflict,
        json!({ "result": "problems", "problems": [{
            "kind": "arc_conflict",
            "key": { "kind": "module", "name": "Mine" },
            "numbers": [["77", ["IMPORTS of t.asn#Third"]], ["18446744073709551617", ["IMPORTS of t.asn#User"]]],
        }] })
    );
}

#[test]
fn import_cycles_are_listed() {
    let content = "A DEFINITIONS ::= BEGIN IMPORTS Y FROM B; X ::= NULL Z ::= Y END
B DEFINITIONS ::= BEGIN IMPORTS X FROM A; Y ::= X END";
    let answer = of_text(content, None).unwrap();
    let cycles = answer["cycles"].as_array().unwrap();
    assert_eq!(cycles.len(), 1, "{answer}");
    let cycle = cycles[0].as_array().unwrap();
    assert!(cycle.contains(&json!("A")) && cycle.contains(&json!("B")));
}
