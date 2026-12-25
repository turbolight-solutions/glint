#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

//! W210 and W211: the ASN.1 specifications a document uses are normative references.

use glint_check::{CheckOptions, Report, check_document};
use glint_corpus::EmptyCorpus;
use glint_extract::Format;

const BASIC: &str = "M DEFINITIONS ::= BEGIN\n  T ::= SEQUENCE { a INTEGER }\nEND";

const ALL_NOTATION: &str = "M DEFINITIONS EXPLICIT TAGS ::= BEGIN
  ALG ::= CLASS { &id OBJECT IDENTIFIER UNIQUE, &Type }
  Algs ALG ::= { ... }
  Box{Content} ::= SEQUENCE { content Content }
  T ::= SEQUENCE {
    id ALG.&id({Algs}),
    value ALG.&Type({Algs}{@id}),
    box Box{INTEGER} }
END";

fn text_document(prose: &str, module: &str, normative: &str, informative: &str) -> String {
    format!(
        "1.  Introduction\n\n   {prose}\n\n2.  Module\n\n{module}\n\n3.  References\n\n\
         3.1.  Normative References\n\n   {normative}\n\n3.2.  Informative References\n\n   {informative}\n"
    )
}

fn check(text: &str, format: Format) -> Report {
    check_document(
        "d",
        text,
        format,
        &EmptyCorpus::default(),
        &CheckOptions::default(),
    )
}

/// The W210 and W211 findings, as `(code, specification)`.
fn found(report: &Report) -> Vec<(&'static str, String)> {
    let mut found: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|d| matches!(d.code, "W210" | "W211"))
        .map(|d| {
            let at = d.message.find("X.").unwrap();
            (d.code, d.message[at..at + 5].to_owned())
        })
        .collect();
    found.sort();
    found
}

fn missing(specs: &[&str]) -> Vec<(&'static str, String)> {
    specs.iter().map(|s| ("W210", (*s).to_owned())).collect()
}

fn found_in(prose: &str, module: &str, normative: &str) -> Vec<(&'static str, String)> {
    found(&check(
        &text_document(prose, module, normative, "[RFC1] One."),
        Format::Text,
    ))
}

#[test]
fn each_specification_is_reported_where_it_is_first_used() {
    let text = text_document("Text.", ALL_NOTATION, "[RFC2] Two.", "[RFC1] One.");
    let report = check(&text, Format::Text);
    assert_eq!(
        found(&report),
        missing(&["X.680", "X.681", "X.682", "X.683"])
    );
    let place = |spec: &str| {
        let found = report
            .diagnostics
            .iter()
            .find(|d| d.code == "W210" && d.message.contains(spec))
            .unwrap();
        assert_eq!(found.primary.section.as_deref(), Some("Section 2"));
        &text[found.primary.span.clone()]
    };
    assert_eq!(place("X.680"), "M");
    assert_eq!(place("X.681"), "ALG");
    assert_eq!(place("X.682"), "{Algs}");
    assert_eq!(place("X.683"), "{Content}");
}

#[test]
fn a_basic_module_needs_only_x680() {
    assert_eq!(found_in("Text.", BASIC, "[RFC2] Two."), missing(&["X.680"]));
    assert!(found_in("Text.", BASIC, "[X680] ITU-T, \"Notation\".").is_empty());
}

// X.681 14.1, 15.1, Annex C
#[test]
fn types_taken_from_classes_and_objects_are_x681() {
    for ty in ["ALG.&id", "obj.&Type", "INSTANCE OF ALG"] {
        let module = format!(
            "M DEFINITIONS ::= BEGIN\nIMPORTS ALG, obj FROM N;\n  T ::= SEQUENCE {{ a {ty} }}\nEND"
        );
        let text = text_document("Text.", &module, "[X.680] ITU-T.", "[RFC1] One.");
        let report = check(&text, Format::Text);
        assert_eq!(found(&report), missing(&["X.681"]), "{ty}");
        let finding = report.diagnostics.iter().find(|d| d.code == "W210");
        assert_eq!(&text[finding.unwrap().primary.span.clone()], ty);
    }
}

// X.681 14.3: a braced value after a type that is no field type is a single value
#[test]
fn a_single_value_constraint_in_braces_is_not_x682() {
    let module = "M DEFINITIONS ::= BEGIN\n  T ::= OBJECT IDENTIFIER ({1 2 3})\nEND";
    assert!(found_in("Text.", module, "[X.680] ITU-T.").is_empty());
}

// X.682 9, 11
#[test]
fn contents_and_user_defined_constraints_are_x682() {
    for constraint in ["CONTAINING INTEGER", "CONSTRAINED BY { }"] {
        let module = format!("M DEFINITIONS ::= BEGIN\n  T ::= OCTET STRING ({constraint})\nEND");
        assert_eq!(
            found_in("Text.", &module, "[X.680] ITU-T."),
            missing(&["X.682"]),
            "{constraint}"
        );
    }
}

#[test]
fn references_are_known_by_every_usual_number() {
    for reference in [
        "[ASN1] ITU-T Recommendations X.680, X.681, X.682, and X.683.",
        "[ASN1] ITU-T Recommendations X.680 - X.683.",
        "[ASN1] ITU-T Recommendations X.680\n   through X.683.",
        "[ASN1] ISO/IEC 8824-1:2021, ISO/IEC 8824-2:2021, ISO/IEC 8824-3:2021, ISO/IEC 8824-4:2021.",
    ] {
        assert!(
            found_in("Text.", ALL_NOTATION, reference).is_empty(),
            "{reference}"
        );
    }
    for reference in [
        "[1] CCITT Recommendation X.208.",
        "[1] CCITT Recommendations X.208 and X.209.",
        "[1] ISO/IEC 8824:1990.",
        "[1] International\n   Standard 8824, December 1987.",
    ] {
        assert!(
            found_in("Text.", BASIC, reference).is_empty(),
            "{reference}"
        );
    }
    for other in [
        "[RFC8824] CoAP, RFC 8824, DOI 10.17487/RFC8824.",
        "[X.6800] No, 188240.",
        "[X681] ITU-T, ISO/IEC 8824-2:2021.",
    ] {
        assert_eq!(
            found_in("Text.", BASIC, other),
            missing(&["X.680"]),
            "{other}"
        );
    }
}

#[test]
fn a_range_of_numbers_ends_at_its_last() {
    assert_eq!(
        found_in("Text.", ALL_NOTATION, "[1] ITU-T X.680 - X.682."),
        missing(&["X.683"])
    );
}

#[test]
fn encoding_rules_are_known_by_every_usual_number() {
    let prose = "It is DER, UPER or OER encoded.";
    let numbers = [
        ("X.690", ["X.690", "X.209", "ISO/IEC 8825-1:2021"]),
        ("X.691", ["X.691", "X691", "ISO/IEC 8825-2:2021"]),
        ("X.696", ["X.696", "X696", "ISO/IEC 8825-7:2021"]),
    ];
    for (spec, names) in numbers {
        let others: Vec<&str> = numbers
            .map(|(other, _)| other)
            .into_iter()
            .filter(|other| *other != spec)
            .collect();
        for name in names {
            assert_eq!(
                found_in(prose, BASIC, &format!("[1] X.680. [2] {name}.")),
                missing(&others),
                "{name}"
            );
        }
    }
}

#[test]
fn encoding_rules_named_in_the_text_need_their_specification() {
    let x680 = "[X.680] ITU-T.";
    for (prose, spec) in [
        ("It is DER encoded.", "X.690"),
        ("The Distinguished\n   Encoding Rules apply.", "X.690"),
        ("It is BER encoded.", "X.690"),
        ("The Basic Encoding Rules apply.", "X.690"),
        ("The Canonical Encoding Rules apply.", "X.690"),
        ("The Packed Encoding Rules apply.", "X.691"),
        ("It is UPER encoded.", "X.691"),
        ("It is OER encoded.", "X.696"),
        ("It is COER encoded.", "X.696"),
        ("The Octet Encoding Rules apply.", "X.696"),
    ] {
        assert_eq!(found_in(prose, BASIC, x680), missing(&[spec]), "{prose}");
    }
    assert!(found_in("UNDER ORDER 1.", BASIC, x680).is_empty());
    assert!(found_in("It is DER encoded.", BASIC, "[X.680] and [X.690]").is_empty());
}

#[test]
fn a_specification_used_twice_is_reported_once() {
    let modules = format!("{BASIC}\n\n{}", BASIC.replacen('M', "N", 1));
    assert_eq!(
        found_in("DER, and DER again.", &modules, "[RFC2] Two."),
        missing(&["X.680", "X.690"])
    );
}

#[test]
fn encoding_rules_named_in_a_reference_are_not_a_use() {
    let normative = "[X.680] ITU-T. [2] A Packed Encoding Rules library.";
    assert!(found_in("Text.", BASIC, normative).is_empty());
}

#[test]
fn a_list_that_does_not_say_its_kind_is_accepted() {
    for heading in ["3.  References", "References"] {
        let text = |entry: &str| format!("1.  Module\n\n{BASIC}\n\n{heading}\n\n   {entry}\n");
        assert!(found(&check(&text("[X680] ITU-T."), Format::Text)).is_empty());
        assert_eq!(
            found(&check(&text("[RFC1] One."), Format::Text)),
            missing(&["X.680"]),
            "{heading}"
        );
    }
}

#[test]
fn an_informative_reference_is_not_enough() {
    let text = text_document(
        "It is DER encoded.",
        BASIC,
        "[X690] ITU-T.",
        "[X680] ITU-T. [X690] ITU-T.",
    );
    let report = check(&text, Format::Text);
    assert_eq!(found(&report), [("W211", "X.680".to_owned())]);
    let finding = report
        .diagnostics
        .iter()
        .find(|d| d.code == "W211")
        .unwrap();
    assert_eq!(&text[finding.primary.span.clone()], "X680");
    assert_eq!(&text[finding.secondary[0].span.clone()], "M");
}

#[test]
fn an_informative_reference_is_enough_for_per_and_oer() {
    let prose = "Unlike UPER and OER, it is DER encoded.";
    let informative = "[1] X.690. [2] X.691. [3] X.696.";
    let text = text_document(prose, BASIC, "[X.680] ITU-T.", informative);
    assert_eq!(
        found(&check(&text, Format::Text)),
        [("W211", "X.690".to_owned())]
    );
}

#[test]
fn every_source_format_is_checked() {
    let xml = |list: &str, name: &str, value: &str| {
        format!(
            "<rfc><middle><section><name>Module</name><sourcecode type=\"asn.1\">\n{BASIC}\n</sourcecode>\
             </section></middle><back><references><name>{list}</name>\
             <reference anchor=\"ASN1\"><seriesInfo name=\"{name}\" value=\"{value}\"/></reference>\
             </references></back></rfc>"
        )
    };
    for (name, value) in [("ITU-T Recommendation", "X.680"), ("ISO/IEC", "8824:1990")] {
        let normative = xml("Normative References", name, value);
        assert!(found(&check(&normative, Format::Xml)).is_empty(), "{name}");
        let informative = xml("Informative References", name, value);
        assert_eq!(
            found(&check(&informative, Format::Xml)),
            [("W211", "X.680".to_owned())],
            "{name}"
        );
    }
    let markdown = |list: &str| {
        format!(
            "---\ntitle: T\n{list}:\n  X.680:\n    title: Notation\n--- middle\n\n# Module\n\n~~~ asn.1\n{BASIC}\n~~~\n"
        )
    };
    assert!(found(&check(&markdown("normative"), Format::Markdown)).is_empty());
    assert_eq!(
        found(&check(&markdown("informative"), Format::Markdown)),
        [("W211", "X.680".to_owned())]
    );
    let cited =
        |citation: &str| format!("# Module\n\nSee {citation}.\n\n~~~ asn.1\n{BASIC}\n~~~\n");
    for normative in ["{{!X680}}", "[@!X680]"] {
        assert!(found(&check(&cited(normative), Format::Markdown)).is_empty());
    }
    for informative in ["{{?X680}}", "[@?X680]", "[@X680]"] {
        assert_eq!(
            found(&check(&cited(informative), Format::Markdown)),
            [("W211", "X.680".to_owned())],
            "{informative}"
        );
    }
    let entry =
        "<reference anchor=\"ASN1\"><seriesInfo name=\"ITU-T\" value=\"X.680\"/></reference>\n";
    let normative = cited("[@!ASN1]") + entry;
    assert!(found(&check(&normative, Format::Markdown)).is_empty());
    let informative = cited("[@ASN1]") + entry;
    assert_eq!(
        found(&check(&informative, Format::Markdown)),
        [("W211", "X.680".to_owned())]
    );
}

#[test]
fn a_document_without_a_module_or_a_reference_list_is_not_checked() {
    let snippet = "   T ::= SEQUENCE { a INTEGER }";
    assert!(found_in("It is DER encoded.", snippet, "[RFC2] Two.").is_empty());
    let no_list = format!("1.  Module\n\n{BASIC}\n");
    assert!(found(&check(&no_list, Format::Text)).is_empty());
    assert!(found(&check(BASIC, Format::Bare)).is_empty());
}

#[test]
fn an_smi_module_is_not_checked() {
    let module =
        "M DEFINITIONS ::= BEGIN\nIMPORTS OBJECT-TYPE FROM SNMPv2-SMI;\n  T ::= INTEGER\nEND";
    assert!(found_in("Text.", module, "[RFC2] Two.").is_empty());
}
