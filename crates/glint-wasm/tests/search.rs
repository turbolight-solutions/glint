#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use glint_corpus::{
    CorpusData, CorpusInfo, DocumentRecord, DocumentText, Documents, Exports, ModuleRecord,
    ModuleSource, ParseStatus, SourceKind, SyntaxEra,
};
use glint_wasm::Service;
use serde_json::{Value, json};

const BUILD: &str = "2026-11-05.0123abcd";

const MINE: &str = "Mine DEFINITIONS ::= BEGIN
-- a comment that the document has too
IMPORTS Name FROM Base;
T ::= SEQUENCE { n Name (SIZE (1..5)) }
U ::= Name
END";

/// `MINE` in a draft's text: indented, with a page break inside.
const DRAFT: &str = "Internet-Draft                    Mine                        October 2026

Appendix A.  ASN.1 Module

   Mine DEFINITIONS ::= BEGIN
   -- a comment that the document has too
   IMPORTS Name FROM Base;



Author                    Expires 1 April 2027                  [Page 1]
\u{c}
Internet-Draft                    Mine                        October 2026


   T ::= SEQUENCE { n Name (SIZE (1..5)) }
   U ::= Name
   END
";

const XML: &str = "<?xml version=\"1.0\"?>
<rfc><back><section><name>ASN.1 Module</name>
<sourcecode type=\"asn.1\">
Mine DEFINITIONS ::= BEGIN
-- a comment &lt;with&gt; &amp; entities
IMPORTS Name FROM Base;
T ::= SEQUENCE { n Name (SIZE (1..5)) }
U ::= Name
END
</sourcecode></section></back></rfc>
";

const BASE: &str = "Base DEFINITIONS ::= BEGIN Name ::= INTEGER END";

fn module(source: ModuleSource, name: &str, text: &str) -> ModuleRecord {
    ModuleRecord {
        name: name.to_owned(),
        oid: None,
        source,
        rfc_status: None,
        obsoleted_by: Vec::new(),
        syntax_era: SyntaxEra::Neutral,
        text: text.to_owned(),
        exports: Exports::All,
        parse_status: ParseStatus::Clean,
        sha256: String::new(),
    }
}

fn draft(text: &str) -> ModuleRecord {
    let source = ModuleSource::draft("draft-x-mine-02", "2026-10-01", None, SourceKind::Extracted);
    module(source, "Mine", text)
}

fn itu(name: &str, text: &str) -> ModuleRecord {
    let mut source = ModuleSource::rfc(0, None, SourceKind::Standalone);
    source.body = "itu-t".to_owned();
    source.document = "X.1".to_owned();
    module(source, name, text)
}

fn document(id: &str, text_format: Option<&str>) -> DocumentRecord {
    DocumentRecord {
        id: id.to_owned(),
        body: "draft".to_owned(),
        status: None,
        obsoleted_by: Vec::new(),
        date: None,
        text_format: text_format.map(str::to_owned),
        errata: Vec::new(),
        errata_failure: None,
    }
}

fn load(service: &mut Service, modules: Vec<ModuleRecord>) {
    let data = CorpusData {
        info: CorpusInfo {
            build: BUILD.to_owned(),
            notices: Vec::new(),
        },
        documents: vec![
            document("draft-x-mine-02", Some("text")),
            document("X.1", None),
        ],
        modules,
        ..CorpusData::default()
    };
    service.load_corpus(&data.to_json()).unwrap();
}

/// The draft with `in_corpus` as the corpus's module and `text` as the document.
fn service(in_corpus: &str, text: &str) -> Service {
    let mut service = Service::default();
    load(&mut service, vec![draft(in_corpus), itu("Base", BASE)]);
    let texts = [DocumentText {
        id: "draft-x-mine-02".to_owned(),
        format: "text".to_owned(),
        text: text.to_owned(),
        blocks: None,
        xml: Some(XML.to_owned()),
    }];
    service
        .load_documents(Documents::write(BUILD, &texts))
        .unwrap();
    service
}

fn search(service: &Service, request: Value) -> Result<Value, (String, String)> {
    service
        .search(&serde_json::from_value(request).unwrap())
        .map(|r| serde_json::to_value(r).unwrap())
        .map_err(|e| (e.code.to_owned(), e.message))
}

/// The bytes that a match of the draft's module is at in `text`, and what is around it.
fn located<'a>(
    service: &Service,
    text: &'a str,
    first: u64,
    last: u64,
    format: &str,
) -> Option<(&'a str, &'a str)> {
    let request = json!({
        "source": "draft-x-mine-02", "module": "Mine", "first": first, "last": last, "format": format,
    });
    let response = service
        .locate(&serde_json::from_value(request).unwrap())
        .unwrap();
    let response = serde_json::to_value(response).unwrap();
    let at = |key: &str| usize::try_from(response["span"][key].as_u64()?).ok();
    let (start, end) = (at("start")?, at("end")?);
    let line_start = text[..start].rfind('\n').map_or(0, |at| at + 1);
    Some((&text[line_start..start], &text[start..end]))
}

/// The token numbers of the matches of `query` in the draft.
fn matches(service: &Service, query: &str) -> Vec<u64> {
    let results = search(service, json!({ "query": query })).unwrap();
    results["matches"]["modules"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["module"]["document"] == "draft-x-mine-02")
        .flat_map(|m| m["occurrences"].as_array().unwrap())
        .map(|o| o["token"].as_u64().unwrap())
        .collect()
}

#[test]
fn a_search_is_narrowed_to_the_definition_of_a_module() {
    let mut service = Service::default();
    let other = "Other DEFINITIONS ::= BEGIN Name ::= BOOLEAN T ::= Name END";
    load(
        &mut service,
        vec![draft(MINE), itu("Base", BASE), itu("Other", other)],
    );
    let all = search(&service, json!({ "query": "Name" })).unwrap();
    assert_eq!(all["matches"]["total"], 4);
    assert_eq!(all["definitions"].as_array().unwrap().len(), 2);
    for (module, uses) in [("Base", 3), ("Other", 1)] {
        let request = json!({ "query": "Name", "definition": { "source": "X.1", "name": module } });
        let narrowed = search(&service, request).unwrap();
        assert_eq!(narrowed["narrowed_to"], format!("X.1#{module}"));
        assert_eq!(narrowed["matches"]["total"], uses);
    }
}

#[test]
fn a_bad_search_is_an_error_the_page_can_show() {
    let service = service(MINE, DRAFT);
    let code = |request| search(&service, request).unwrap_err().0;
    assert_eq!(code(json!({ "query": " " })), "bad_request");
    let unknown = json!({ "query": "Name", "definition": { "source": "X.1", "name": "Nope" } });
    assert_eq!(code(unknown), "not_found");
    let elsewhere =
        json!({ "query": "Name", "definition": { "source": "draft-x-mine-02", "name": "Mine" } });
    assert_eq!(code(elsewhere), "not_found");
}

#[test]
fn another_corpus_replaces_the_one_searched() {
    let mut service = service(MINE, DRAFT);
    assert_eq!(matches(&service, "Name").len(), 3);
    load(&mut service, vec![itu("Base", BASE)]);
    assert_eq!(matches(&service, "Name").len(), 0);
    let results = search(&service, json!({ "query": "Name" })).unwrap();
    assert_eq!(results["definitions"].as_array().unwrap().len(), 1);
}

#[test]
fn a_match_is_located_in_the_text_past_a_page_break() {
    let service = service(MINE, DRAFT);
    let found: Vec<_> = matches(&service, "Name")
        .into_iter()
        .map(|token| located(&service, DRAFT, token, token, "text").unwrap())
        .collect();
    assert_eq!(
        found,
        [
            ("   IMPORTS ", "Name"),
            ("   T ::= SEQUENCE { n ", "Name"),
            ("   U ::= ", "Name")
        ]
    );
    let clause = matches(&service, "SIZE (1..5)")[0];
    assert_eq!(
        located(&service, DRAFT, clause, clause + 5, "text")
            .unwrap()
            .1,
        "SIZE (1..5)"
    );
}

#[test]
fn a_match_is_located_in_the_xml_past_entities() {
    let service = service(MINE, DRAFT);
    let last = matches(&service, "Name")[2];
    assert_eq!(
        located(&service, XML, last, last, "xml"),
        Some(("U ::= ", "Name"))
    );
}

#[test]
fn a_match_is_located_in_the_lines_the_editor_makes_of_crlf() {
    let service = service(MINE, &DRAFT.replace('\n', "\r\n"));
    let last = matches(&service, "Name")[2];
    assert_eq!(
        located(&service, DRAFT, last, last, "text"),
        Some(("   U ::= ", "Name"))
    );
}

#[test]
fn a_module_that_an_override_corrects_is_located_up_to_the_correction() {
    let corrected = MINE.replace("n Name", "n [0] Name");
    let service = service(&corrected, DRAFT);
    let tokens = matches(&service, "Name");
    assert_eq!(
        located(&service, DRAFT, tokens[0], tokens[0], "text"),
        Some(("   IMPORTS ", "Name"))
    );
    assert_eq!(located(&service, DRAFT, tokens[2], tokens[2], "text"), None);
}

#[test]
fn a_module_that_opens_as_its_own_text_is_located_there() {
    let service = service(MINE, DRAFT);
    let request = json!({ "source": "X.1", "module": "Base", "first": 4, "last": 6 });
    let locate = |request: Value| {
        service
            .locate(&serde_json::from_value(request).unwrap())
            .map(|r| serde_json::to_value(r).unwrap())
    };
    let span = locate(request).unwrap()["span"].clone();
    assert_eq!(span, json!({ "start": 27, "end": 43 }));
    let outside = json!({ "source": "X.1", "module": "Base", "first": 4, "last": 6000 });
    assert_eq!(locate(outside).unwrap()["span"], Value::Null);
    let backwards = json!({ "source": "X.1", "module": "Base", "first": 6, "last": 4 });
    assert_eq!(locate(backwards).unwrap()["span"], Value::Null);
    let unknown = json!({ "source": "X.1", "module": "Nope", "first": 0, "last": 0 });
    assert_eq!(locate(unknown).unwrap_err().code, "not_found");
}

#[test]
fn nothing_is_located_before_the_document_texts_are_loaded() {
    let mut service = Service::default();
    load(&mut service, vec![draft(MINE)]);
    assert_eq!(located(&service, DRAFT, 0, 0, "text"), None);
}

#[test]
fn a_search_without_corpus_data_says_so_instead_of_finding_nothing() {
    let error = search(&Service::default(), json!({ "query": "Name" })).unwrap_err();
    assert_eq!(error.0, "corpus_unavailable");
}

#[test]
fn a_match_in_one_of_two_modules_of_a_name_is_located_in_that_one() {
    let one = "Mine { 1 2 1 } DEFINITIONS ::= BEGIN\n   A ::= INTEGER\n   END";
    let two = "Mine { 1 2 2 } DEFINITIONS ::= BEGIN\n   A ::= INTEGER\n   END";
    let twin = |oid: &str, text: &str| ModuleRecord {
        oid: Some(oid.parse().unwrap()),
        ..draft(text)
    };
    let mut service = Service::default();
    load(&mut service, vec![twin("1.2.1", one), twin("1.2.2", two)]);
    let text = format!("Appendix A.\n\n   {one}\n\nAppendix B.\n\n   {two}\n");
    let texts = [DocumentText {
        id: "draft-x-mine-02".to_owned(),
        format: "text".to_owned(),
        text: text.clone(),
        blocks: None,
        xml: None,
    }];
    service
        .load_documents(Documents::write(BUILD, &texts))
        .unwrap();
    for (oid, module) in [("1.2.1", one), ("1.2.2", two)] {
        let request = json!({
            "source": "draft-x-mine-02", "module": "Mine", "oid": oid, "first": 0, "last": 0,
        });
        let located = service
            .locate(&serde_json::from_value(request).unwrap())
            .unwrap();
        let start = serde_json::to_value(located).unwrap()["span"]["start"].clone();
        assert_eq!(start, text.find(module).unwrap(), "{oid}");
    }
}

#[test]
fn a_query_is_completed_from_the_loaded_corpus() {
    let mut service = Service::default();
    assert!(service.complete_query("Na").completions.is_empty());
    load(&mut service, vec![draft(MINE), itu("Base", BASE)]);
    let answer = serde_json::to_value(service.complete_query("Na")).unwrap();
    assert_eq!(answer, json!({ "found": false, "completions": ["Name"] }));
}
