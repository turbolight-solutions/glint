#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use glint_extract::ReferenceKind::{Informative, Normative, Unspecified};
use glint_extract::{DocumentText, Format, ReferenceKind, document_text};

/// The kinds of the reference text that contains `needle`, in document order.
fn kinds_of(source: &str, found: &DocumentText, needle: &str) -> Vec<ReferenceKind> {
    found
        .references
        .iter()
        .filter(|list| source[list.range.clone()].contains(needle))
        .map(|list| list.kind)
        .collect()
}

fn body_of(source: &str, found: &DocumentText) -> String {
    found.body.iter().map(|r| &source[r.clone()]).collect()
}

#[test]
fn nested_v3_lists_are_told_apart_by_their_names() {
    let source = r#"<rfc><middle><section><t>Body text</t></section></middle><back>
<references anchor="refs"><name>References</name>
<references><name>Normative References</name>
<reference anchor="A1"><front><title>First</title></front></reference>
<xi:include href="https://bib.ietf.org/public/rfc/bibxml2/reference.CCITT.X680.2002.xml"/>
</references>
<references><name>Informative References</name>
<reference anchor="B1"><front><title>Second</title></front></reference>
<!-- <reference anchor="C1"/> -->
</references>
</references>
</back></rfc>"#;
    let found = document_text(source, Format::Xml);
    assert_eq!(kinds_of(source, &found, "A1"), [Normative]);
    assert_eq!(kinds_of(source, &found, "CCITT.X680"), [Normative]);
    assert_eq!(kinds_of(source, &found, "B1"), [Informative]);
    assert!(kinds_of(source, &found, "C1").is_empty());
    let body = body_of(source, &found);
    assert!(body.contains("Body text"));
    assert!(!body.contains("First") && !body.contains("C1"), "{body}");
}

#[test]
fn v2_lists_are_told_apart_by_their_titles() {
    let source = r#"<rfc><back>
<references title="Normative References">&A1;<?rfc include="reference.A2"?></references>
<references title="Informative References">&B1;</references>
<references title="Bibliography">&C1;</references>
</back></rfc>"#;
    let found = document_text(source, Format::Xml);
    assert_eq!(kinds_of(source, &found, "&A1;"), [Normative]);
    assert_eq!(kinds_of(source, &found, "reference.A2"), [Normative]);
    assert_eq!(kinds_of(source, &found, "&B1;"), [Informative]);
    assert_eq!(kinds_of(source, &found, "&C1;"), [Unspecified]);
}

#[test]
fn a_list_inside_a_normative_one_is_normative() {
    let source = "<references><name>Normative References</name>\
        <references><name>ITU-T</name><reference anchor=\"A1\"/></references></references>";
    let found = document_text(source, Format::Xml);
    assert_eq!(kinds_of(source, &found, "A1"), [Normative]);
}

#[test]
fn the_name_of_an_xml_list_replaces_its_title_attribute() {
    let source = "<references title=\"Informative References\"><name>Informative References</name>\
        <reference anchor=\"B1\"/></references>";
    let found = document_text(source, Format::Xml);
    assert_eq!(kinds_of(source, &found, "B1"), [Informative]);
}

#[test]
fn an_xml_list_cut_short_keeps_its_entries() {
    for end in ["", "<reference anchor=\"A2", "<!-- open"] {
        let source = format!(
            "<t>Body.</t><references><name>Normative References</name><reference anchor=\"A1\"/>{end}"
        );
        let found = document_text(&source, Format::Xml);
        assert_eq!(kinds_of(&source, &found, "A1"), [Normative], "{end}");
        assert_eq!(body_of(&source, &found), "Body.", "{end}");
    }
}

#[test]
fn text_lists_run_to_the_next_heading_across_page_breaks() {
    let source = "\
Table of Contents

   9.  References  . . . . . . . . . . . . . . . . . . . . . . . . .   4

1.  Introduction

   Body text.

9.  References

9.1.  Normative References

   [A1]       First.

Author                  Expires 1 January 2027                  [Page 4]
\x0c
Internet-Draft                    Title                        July 2026

   [A2]       Second.

9.2.  Informative References

   [B1]       Third.

Author's Address

   After the lists.
";
    let found = document_text(source, Format::Text);
    assert_eq!(kinds_of(source, &found, "[A1]"), [Normative]);
    assert_eq!(kinds_of(source, &found, "[A2]"), [Normative]);
    assert_eq!(kinds_of(source, &found, "[B1]"), [Informative]);
    assert!(kinds_of(source, &found, "[Page 4]").is_empty());
    let body = body_of(source, &found);
    assert!(body.contains("Body text.") && body.contains("After the lists."));
}

#[test]
fn a_text_subsection_with_another_title_stays_in_the_list() {
    let source = "\
7. References

7.1. IETF References

   [A1] First.

8. MIB References

   [B1] Not a reference list.
";
    let found = document_text(source, Format::Text);
    assert_eq!(kinds_of(source, &found, "[A1]"), [Unspecified]);
    assert!(kinds_of(source, &found, "[B1]").is_empty());
}

#[test]
fn a_kramdown_header_and_its_citations_say_the_list() {
    let source = "\
---
title: Example
normative:
  RFC5280:
  A1:
    title: First
#  C1:
informative:
  B1:
    title: Second
author:
  - name: D1

--- abstract

Body text, see {{!A2}} and {{?B2}} and {{A1}}.
";
    let found = document_text(source, Format::Markdown);
    assert_eq!(kinds_of(source, &found, "A1"), [Normative]);
    assert_eq!(kinds_of(source, &found, "A2"), [Normative]);
    assert_eq!(kinds_of(source, &found, "B1"), [Informative]);
    assert_eq!(kinds_of(source, &found, "B2"), [Informative]);
    assert!(kinds_of(source, &found, "C1").is_empty());
    assert!(kinds_of(source, &found, "D1").is_empty());
    assert!(body_of(source, &found).contains("Body text"));
}

#[test]
fn mmark_citations_and_reference_elements_are_read() {
    let source = "\
%%%
title = \"Example\"
%%%

Body [@!A1; @?B1] and [@B2].

{backmatter}

<reference anchor='A1'>
<front><title>First</title></front>
</reference>
<reference anchor=\"B2\"><front><title>Second</title></front></reference>
<reference
  anchor='C1'>
<front><title>Third</title></front>
</reference>
";
    let found = document_text(source, Format::Markdown);
    assert_eq!(kinds_of(source, &found, "A1"), [Normative, Normative]);
    assert_eq!(kinds_of(source, &found, "B1"), [Informative]);
    assert_eq!(kinds_of(source, &found, "B2"), [Informative, Informative]);
    assert_eq!(kinds_of(source, &found, "First"), [Normative]);
    assert_eq!(kinds_of(source, &found, "Second"), [Informative]);
    assert_eq!(kinds_of(source, &found, "Third"), [Unspecified]);
}

#[test]
fn a_document_without_a_list_has_no_references() {
    for format in [Format::Xml, Format::Markdown, Format::Text, Format::Bare] {
        assert!(
            document_text("T ::= INTEGER\n", format)
                .references
                .is_empty()
        );
    }
}
