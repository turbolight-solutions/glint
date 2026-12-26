#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

//! The notes of I109, E101 and W100 about the revision of a draft that the document cites, for each document format.

use glint_check::{CheckOptions, check_document};
use glint_corpus::{
    Corpus, CorpusData, Exports, ModuleRecord, ModuleSource, ParseStatus, SourceKind, SyntaxEra,
};
use glint_extract::Format;

const MODULE: &str = "M DEFINITIONS ::= BEGIN
  IMPORTS New FROM V;
  T ::= SEQUENCE { n New }
END";

const NOT_CITED: &str =
    "`V` was resolved to `draft-ietf-lamps-long-name-05`, which the document does not cite";

fn corpus() -> Corpus {
    Corpus::from_data(CorpusData {
        modules: vec![ModuleRecord {
            name: "V".to_owned(),
            oid: None,
            source: ModuleSource::draft(
                "draft-ietf-lamps-long-name-05",
                "2026-10-01",
                None,
                SourceKind::Extracted,
            ),
            rfc_status: None,
            obsoleted_by: Vec::new(),
            syntax_era: SyntaxEra::Neutral,
            text: "V DEFINITIONS ::= BEGIN New ::= INTEGER END".to_owned(),
            exports: Exports::All,
            parse_status: ParseStatus::Clean,
            sha256: String::new(),
        }],
        ..CorpusData::default()
    })
}

/// The notes of the I109 on the import of `V`.
fn notes(text: &str, format: Format) -> Vec<String> {
    let report = check_document("d", text, format, &corpus(), &CheckOptions::default());
    let found = report.diagnostics.iter().find(|d| d.code == "I109");
    found.unwrap().notes.clone()
}

fn cites(revision: &str) -> String {
    format!("the document cites `draft-ietf-lamps-long-name-{revision}`; the corpus has `-05`")
}

fn text_document(reference: &str) -> String {
    format!(
        "1.  Module\n\n{MODULE}\n\n2.  References\n\n2.1.  Normative References\n\n{reference}\n"
    )
}

fn xml_document(reference: &str) -> String {
    format!(
        "<rfc><middle><section><name>Module</name><sourcecode type=\"asn.1\"><![CDATA[\n{MODULE}\n]]></sourcecode>\
         </section></middle><back><references><name>Normative References</name>{reference}</references></back></rfc>"
    )
}

fn markdown_document(header: &str, prose: &str) -> String {
    format!(
        "---\ntitle: T\n{header}\n--- middle\n\n# Module\n\n{prose}\n\n~~~ asn.1\n{MODULE}\n~~~\n"
    )
}

#[test]
fn a_text_reference_is_read_across_line_and_page_breaks() {
    let broken_after_draft =
        "   [LONG]     Name, A., \"Title\", Work in Progress, Internet-Draft, draft-
              ietf-lamps-long-name-03, 2 June 2026,
              <https://datatracker.ietf.org/doc/html/draft-ietf-lamps-
              long-name-03>.";
    let broken_before_revision =
        "   [LONG]     Name, A., \"Title\", Internet-Draft, draft-ietf-lamps-long-name-
              03, 2 June 2026.";
    let over_a_page = "   [LONG]     Name, A., \"Title\", Internet-Draft, draft-ietf-lamps-



Name                    Expires 1 December 2026                 [Page 7]
\u{c}
Internet-Draft                    Title                        June 2026


              long-name-03, 2 June 2026.";
    for reference in [broken_after_draft, broken_before_revision, over_a_page] {
        assert_eq!(
            notes(&text_document(reference), Format::Text),
            [cites("03")],
            "{reference}"
        );
    }
}

#[test]
fn an_xml_reference_is_read_from_its_series_or_its_include() {
    for (reference, expected) in [
        (
            r#"<reference anchor="I-D.ietf-lamps-long-name"><seriesInfo name="Internet-Draft" value="draft-ietf-lamps-long-name-03"/></reference>"#,
            vec![cites("03")],
        ),
        (
            r#"<xi:include href="https://bib.ietf.org/public/rfc/bibxml3/reference.I-D.draft-ietf-lamps-long-name-03.xml"/>"#,
            vec![cites("03")],
        ),
        (
            r#"<xi:include href="https://bib.ietf.org/public/rfc/bibxml3/reference.I-D.ietf-lamps-long-name.xml"/>"#,
            vec![],
        ),
        ("&I-D.ietf-lamps-long-name;", vec![]),
        ("&RFC5280;", vec![NOT_CITED.to_owned()]),
    ] {
        assert_eq!(
            notes(&xml_document(reference), Format::Xml),
            expected,
            "{reference}"
        );
    }
}

#[test]
fn a_markdown_reference_is_read_from_the_header_or_a_citation() {
    for (header, prose, expected) in [
        ("normative:\n  I-D.ietf-lamps-long-name:", "Text.", vec![]),
        (
            "normative:\n  LONG: I-D.draft-ietf-lamps-long-name-03",
            "Text.",
            vec![cites("03")],
        ),
        ("", "See {{!I-D.ietf-lamps-long-name}}.", vec![]),
        (
            "",
            "See [@!I-D.ietf-lamps-long-name#03].",
            vec![cites("03")],
        ),
        (
            "normative:\n  RFC5280:",
            "Text.",
            vec![NOT_CITED.to_owned()],
        ),
    ] {
        assert_eq!(
            notes(&markdown_document(header, prose), Format::Markdown),
            expected,
            "{header} {prose}"
        );
    }
}

#[test]
fn the_latest_of_several_cited_revisions_counts() {
    let entry = |revision: &str| {
        format!("   [A{revision}]  Internet-Draft, draft-ietf-lamps-long-name-{revision}.\n\n")
    };
    for (revisions, expected) in [
        (["03", "05"], vec![]),
        (["05", "03"], vec![]),
        (["04", "03"], vec![cites("04")]),
    ] {
        let references: String = revisions.into_iter().map(entry).collect();
        assert_eq!(
            notes(&text_document(&references), Format::Text),
            expected,
            "{revisions:?}"
        );
    }
}

#[test]
fn a_document_without_a_reference_list_gets_no_note() {
    assert!(notes(MODULE, Format::Bare).is_empty());
    let text = format!("1.  Module\n\n{MODULE}\n");
    assert!(notes(&text, Format::Text).is_empty());
}

#[test]
fn a_draft_named_outside_the_reference_lists_is_not_a_citation() {
    let text = format!(
        "1.  Module\n\n   Changed since draft-ietf-lamps-long-name-03.\n\n{MODULE}\n\n2.  References\n\n   [RFC5280]  PKIX.\n"
    );
    assert_eq!(notes(&text, Format::Text), [NOT_CITED]);
}
