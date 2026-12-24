#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use glint_corpus::{CorpusData, OidAssignment, OidLabels};
use glint_wasm::Service;

fn service() -> Service {
    let labels = OidLabels::collect(
        [
            ("1", "iso", "rfc1"),
            ("1.3", "org", "rfc1"),
            ("1.3", "identified-organization", "rfc1"),
            ("1.3", "identified-organization", "rfc2"),
            ("1.3.6", "dod", "rfc1"),
            ("1.3.60", "other", "rfc1"),
            ("2", "joint-iso-itu-t", "rfc1"),
            ("2.5.29", "id-ce", "rfc1"),
        ]
        .map(|(oid, label, document)| {
            (oid.parse().unwrap(), label.to_owned(), document.to_owned())
        }),
        Vec::new(),
    );
    let assigned = |oid: &str, name: &str, document: &str| OidAssignment {
        oid: oid.parse().unwrap(),
        name: name.to_owned(),
        module: "M".to_owned(),
        document: document.to_owned(),
    };
    service_with(&CorpusData {
        oid_nodes: labels.nodes(),
        oid_assignments: vec![
            assigned("2.5.29", "id-ce", "rfc2"),
            assigned("2.5.29.14", "id-ce-subjectKeyIdentifier", "rfc1"),
            assigned("2.5.29.15", "id-ce-keyUsage", "rfc1"),
            assigned("2.5.29.15", "id-ce-keyUsage", "rfc2"),
            assigned("2.5.29.15", "keyUsage", "rfc3"),
            assigned("2.5.29.37.0", "Any", "rfc1"),
        ],
        ..CorpusData::default()
    })
}

fn service_with(data: &CorpusData) -> Service {
    let mut service = Service::default();
    service.load_corpus(&data.to_json()).unwrap();
    service
}

/// `text | label | detail` of every completion.
fn complete(text: &str) -> Vec<String> {
    complete_in(&service(), text)
}

fn complete_in(service: &Service, text: &str) -> Vec<String> {
    let answer = serde_json::to_value(service.complete_oid(text)).unwrap();
    let field = |c: &serde_json::Value, name: &str| c[name].as_str().unwrap().to_owned();
    answer["completions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            format!(
                "{} | {} | {}",
                field(c, "text"),
                field(c, "label"),
                field(c, "detail")
            )
        })
        .collect()
}

#[test]
fn a_number_is_completed_with_the_arcs_below_the_ones_before_it() {
    assert_eq!(
        complete("2.5.29."),
        [
            "2.5.29.14 | 2.5.29.14 | id-ce-subjectKeyIdentifier",
            "2.5.29.15 | 2.5.29.15 | id-ce-keyUsage",
            // Nothing names this arc, but there is something below it.
            "2.5.29.37 | 2.5.29.37 | ",
            "2.5.29.37.0 | 2.5.29.37.0 | Any",
        ]
    );
    assert_eq!(
        complete("2.5.29.3"),
        [
            "2.5.29.37 | 2.5.29.37 | ",
            "2.5.29.37.0 | 2.5.29.37.0 | Any"
        ]
    );
    assert_eq!(
        complete("1 3 6"),
        ["1 3 6 | 1 3 6 | dod", "1 3 60 | 1 3 60 | other"]
    );
    assert!(complete("2.5.29.15.").is_empty());
}

#[test]
fn a_named_arc_is_completed_with_its_number() {
    let first = |text: &str| complete(text).into_iter().next();
    let organization =
        "{ iso(1) identified-organization(3) | identified-organization(3) | 1.3".to_owned();
    // The label most documents write, unless another one was started.
    for text in ["{ iso(1) IDENT", "{ iso(1) ", "{ iso(1) 3"] {
        assert_eq!(first(text).as_ref(), Some(&organization), "{text}");
    }
    for text in ["iso(1) or", "iso(1) org(", "iso(1) org(3"] {
        assert_eq!(
            first(text).as_deref(),
            Some("iso(1) org(3) | org(3) | 1.3"),
            "{text}"
        );
    }
    assert_eq!(first("iso(1").as_deref(), Some("iso(1) | iso(1) | 1"));
    // A space keeps the arcs apart when none is typed yet.
    assert_eq!(
        first("iso(1)").as_deref(),
        Some("iso(1) identified-organization(3) | identified-organization(3) | 1.3")
    );
    assert!(complete("iso(1) org(4").is_empty());
}

#[test]
fn the_levels_below_follow_the_nearest_first() {
    assert_eq!(
        complete("{"),
        [
            "{iso(1) | iso(1) | 1",
            "{joint-iso-itu-t(2) | joint-iso-itu-t(2) | 2",
            "{iso(1) identified-organization(3) | iso(1) identified-organization(3) | 1.3",
            "{joint-iso-itu-t(2) 5 | joint-iso-itu-t(2) 5 | 2.5",
            "{iso(1) identified-organization(3) dod(6) | iso(1) identified-organization(3) dod(6) | 1.3.6",
            "{iso(1) identified-organization(3) other(60) | iso(1) identified-organization(3) other(60) | 1.3.60",
            "{joint-iso-itu-t(2) 5 id-ce(29) | joint-iso-itu-t(2) 5 id-ce(29) | 2.5.29",
            "{joint-iso-itu-t(2) 5 id-ce(29) id-ce-subjectKeyIdentifier(14) | joint-iso-itu-t(2) 5 id-ce(29) id-ce-subjectKeyIdentifier(14) | 2.5.29.14",
            "{joint-iso-itu-t(2) 5 id-ce(29) id-ce-keyUsage(15) | joint-iso-itu-t(2) 5 id-ce(29) id-ce-keyUsage(15) | 2.5.29.15",
            "{joint-iso-itu-t(2) 5 id-ce(29) 37 | joint-iso-itu-t(2) 5 id-ce(29) 37 | 2.5.29.37",
            "{joint-iso-itu-t(2) 5 id-ce(29) 37 Any(0) | joint-iso-itu-t(2) 5 id-ce(29) 37 Any(0) | 2.5.29.37.0",
        ]
    );
    // The arcs are separated as in the text.
    assert_eq!(
        complete("1 3"),
        [
            "1 3 | 1 3 | identified-organization",
            "1 3 6 | 1 3 6 | dod",
            "1 3 60 | 1 3 60 | other",
        ]
    );
    assert_eq!(
        complete("1"),
        [
            "1 | 1 | iso",
            "1.3 | 1.3 | identified-organization",
            "1.3.6 | 1.3.6 | dod",
            "1.3.60 | 1.3.60 | other",
        ]
    );
}

#[test]
fn a_level_that_does_not_fit_keeps_what_most_documents_name() {
    let assigned = |arc: u32, document: &str| OidAssignment {
        oid: format!("1.2.{arc}").parse().unwrap(),
        name: format!("id-{arc}"),
        module: "M".to_owned(),
        document: document.to_owned(),
    };
    let mut oid_assignments: Vec<_> = (0..100).map(|arc| assigned(arc, "rfc1")).collect();
    oid_assignments.push(assigned(99, "rfc2"));
    let found = complete_in(
        &service_with(&CorpusData {
            oid_assignments,
            ..CorpusData::default()
        }),
        "1.2",
    );
    assert_eq!(found.len(), 50);
    assert_eq!(found[0], "1.2 | 1.2 | ");
    assert_eq!(found[1], "1.2.0 | 1.2.0 | id-0");
    assert_eq!(found[48], "1.2.47 | 1.2.47 | id-47");
    assert_eq!(found[49], "1.2.99 | 1.2.99 | id-99");
}

#[test]
fn dotted_arcs_are_completed_with_numbers_only() {
    assert_eq!(
        complete("{ 1.3."),
        ["{ 1.3.6 | { 1.3.6 | dod", "{ 1.3.60 | { 1.3.60 | other"]
    );
    assert_eq!(complete("1.3.do"), ["1.3.6 | 1.3.6 | dod"]);
}

#[test]
fn a_name_in_other_capitals_comes_before_longer_names() {
    assert_eq!(
        complete("ID-CE").first().map(String::as_str),
        Some("2.5.29 | id-ce | 2.5.29")
    );
}

#[test]
fn a_name_gives_its_oids() {
    // What was typed comes first, then the name that more documents have.
    assert_eq!(
        complete("id-ce"),
        [
            "2.5.29 | id-ce | 2.5.29",
            "2.5.29.15 | id-ce-keyUsage | 2.5.29.15",
            "2.5.29.14 | id-ce-subjectKeyIdentifier | 2.5.29.14",
        ]
    );
    assert_eq!(complete("KEYU"), ["2.5.29.15 | keyUsage | 2.5.29.15"]);
    assert_eq!(complete("dod"), ["1.3.6 | dod | 1.3.6"]);
    assert!(complete("Usage").is_empty());
}

#[test]
fn text_that_is_not_the_start_of_an_oid_has_no_completions() {
    for text in [
        "",
        "  ",
        "1..3",
        "1.x",
        "1a",
        "iso 3",
        "iso(x",
        "{ iso(1) }",
        // Arcs have dots or whitespace between them, not both, and no names with dots.
        "2.5 ",
        "2.5 id",
        "2 5.",
        "iso(1) 3.",
        "1.3.dod(",
        "é",
        "id-é",
        "-1",
        "99999999999999999999999999999999999999999.1",
    ] {
        let found = complete(text);
        assert!(found.is_empty(), "{text}: {found:?}");
    }
}

#[test]
fn nothing_is_offered_without_a_corpus() {
    let answer = serde_json::to_value(Service::default().complete_oid("1.")).unwrap();
    assert!(answer["completions"].as_array().unwrap().is_empty());
}
