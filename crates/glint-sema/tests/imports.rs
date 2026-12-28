#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod common;
use common::*;
use glint_sema::Options;

const BASE: &str = "Base { 1 3 6 1 4 1 99 1 } DEFINITIONS ::= BEGIN
    Name ::= INTEGER
    Other ::= BOOLEAN
    id-base OBJECT IDENTIFIER ::= { 1 3 6 1 4 1 99 }
    END";

fn base_corpus() -> glint_corpus::Corpus {
    corpus(&[Rec {
        name: "Base",
        oid: Some("1.3.6.1.4.1.99.1"),
        rfc: 1000,
        text: BASE,
    }])
}

fn run(text: &str) -> Vec<&'static str> {
    without_notes_codes(check_with(text, &base_corpus(), &Options::default()))
}

fn without_notes_codes(findings: Vec<glint_sema::Finding>) -> Vec<&'static str> {
    codes(&without_notes(findings))
}

#[test]
fn an_import_from_the_corpus_resolves_without_files() {
    let text = "M DEFINITIONS ::= BEGIN IMPORTS Name FROM Base { 1 3 6 1 4 1 99 1 };
        T ::= SEQUENCE { n Name } END";
    assert!(run(text).is_empty());
}

// X.680 13.12
#[test]
fn import_without_the_definitive_identifier_is_warned_about() {
    let text = "M DEFINITIONS ::= BEGIN IMPORTS Name FROM Base;
        T ::= SEQUENCE { n Name } END";
    assert_eq!(run(text), ["W106"]);
}

// W100
#[test]
fn unknown_module_is_opaque_and_reported_once() {
    let text = "M DEFINITIONS ::= BEGIN IMPORTS A, B FROM Nowhere;
        T ::= SEQUENCE { a A, b B } END";
    assert_eq!(run(text), ["W100"]);
}

// X.680 13.16 a
#[test]
fn symbol_missing_from_the_target_module() {
    let text = "M DEFINITIONS ::= BEGIN IMPORTS Missing FROM Base { 1 3 6 1 4 1 99 1 };
        T ::= SEQUENCE { n Missing } END";
    assert_eq!(run(text), ["E101"]);
}

// X.680 13.16 b
#[test]
fn symbol_not_exported_by_the_target_module() {
    let base = "Base { 1 3 6 1 4 1 99 1 } DEFINITIONS ::= BEGIN EXPORTS Name; Name ::= INTEGER Hidden ::= BOOLEAN END";
    let corpus = corpus(&[Rec {
        name: "Base",
        oid: Some("1.3.6.1.4.1.99.1"),
        rfc: 1000,
        text: base,
    }]);
    let text = "M DEFINITIONS ::= BEGIN IMPORTS Hidden FROM Base { 1 3 6 1 4 1 99 1 };
        T ::= SEQUENCE { n Hidden } END";
    let findings = without_notes(check_with(text, &corpus, &Options::default()));
    assert_eq!(codes(&findings), ["E101"]);
}

// X.680 13.10, 13.11
#[test]
fn oid_is_definitive_over_the_module_name() {
    let text = "Renamed DEFINITIONS ::= BEGIN END";
    let _ = text;
    let text = "M DEFINITIONS ::= BEGIN IMPORTS Name FROM Different { 1 3 6 1 4 1 99 1 };
        T ::= SEQUENCE { n Name } END";
    assert!(run(text).is_empty());
}

// W102
#[test]
fn name_match_with_a_different_oid_warns() {
    let text = "M DEFINITIONS ::= BEGIN IMPORTS Name FROM Base { 1 3 6 1 4 1 99 2 };
        T ::= SEQUENCE { n Name } END";
    assert_eq!(run(text), ["W102"]);
}

// X.680 13.16 e
#[test]
fn importing_the_same_module_twice_is_an_error() {
    let text = "M DEFINITIONS ::= BEGIN
        IMPORTS Name FROM Base { 1 3 6 1 4 1 99 1 } Other FROM Base { 1 3 6 1 4 1 99 1 };
        T ::= SEQUENCE { n Name, o Other } END";
    assert_eq!(run(text), ["E104"]);
}

#[test]
fn a_module_cannot_import_itself() {
    let text = "M DEFINITIONS ::= BEGIN IMPORTS X FROM M; T ::= SEQUENCE { x X } END";
    assert!(run(text).contains(&"E104"));
}

// design spec: several candidates
#[test]
fn several_candidates_are_reported_as_a_note() {
    let corpus = corpus(&[
        Rec {
            name: "Base",
            oid: None,
            rfc: 1000,
            text: BASE,
        },
        Rec {
            name: "Base",
            oid: None,
            rfc: 2000,
            text: "Base DEFINITIONS ::= BEGIN Name ::= INTEGER END",
        },
    ]);
    let text = "M DEFINITIONS ::= BEGIN IMPORTS Name FROM Base; T ::= SEQUENCE { n Name } END";
    let findings = check_with(text, &corpus, &Options::default());
    assert!(has(&findings, "I103"));
}

#[test]
fn a_pin_overrides_the_choice() {
    let corpus = corpus(&[
        Rec {
            name: "Base",
            oid: None,
            rfc: 1000,
            text: "Base DEFINITIONS ::= BEGIN Old ::= INTEGER END",
        },
        Rec {
            name: "Base",
            oid: None,
            rfc: 2000,
            text: "Base DEFINITIONS ::= BEGIN New ::= INTEGER END",
        },
    ]);
    let text = "M DEFINITIONS ::= BEGIN IMPORTS Old FROM Base; T ::= SEQUENCE { n Old } END";
    let mut options = Options::default();
    assert!(has(&check_with(text, &corpus, &options), "E101"));
    options.pins.insert("Base".to_owned(), "rfc1000".to_owned());
    assert!(!has(&check_with(text, &corpus, &options), "E101"));
}

/// One RFC may define two modules with the same name and different OIDs (RFC 4998 does).
fn twin_corpus() -> glint_corpus::Corpus {
    corpus(&[
        Rec {
            name: "Twin",
            oid: Some("1.2.3.1"),
            rfc: 1000,
            text: "Twin { 1 2 3 1 } DEFINITIONS ::= BEGIN Old ::= INTEGER END",
        },
        Rec {
            name: "Twin",
            oid: Some("1.2.3.2"),
            rfc: 1000,
            text: "Twin { 1 2 3 2 } DEFINITIONS ::= BEGIN New ::= INTEGER END",
        },
    ])
}

#[test]
fn an_import_with_an_oid_picks_the_module_of_that_oid_among_same_named_ones() {
    let corpus = twin_corpus();
    for (symbol, oid) in [("Old", "1 2 3 1"), ("New", "1 2 3 2")] {
        let text = format!(
            "M DEFINITIONS ::= BEGIN IMPORTS {symbol} FROM Twin {{ {oid} }}; T ::= SEQUENCE {{ n {symbol} }} END"
        );
        let findings = without_notes(check_with(&text, &corpus, &Options::default()));
        assert!(findings.is_empty(), "{symbol}: {:?}", codes(&findings));
    }
}

#[test]
fn a_pin_can_name_the_oid_of_one_of_several_same_named_modules() {
    let corpus = twin_corpus();
    let text = "M DEFINITIONS ::= BEGIN IMPORTS Old FROM Twin; T ::= SEQUENCE { n Old } END";
    let mut options = Options::default();
    // Name only: the later edition (the larger OID) is preferred, which has no `Old`.
    assert!(has(&check_with(text, &corpus, &options), "E101"));
    // `rfc1000` cannot say which; the later edition is chosen again.
    options.pins.insert("Twin".to_owned(), "rfc1000".to_owned());
    assert!(has(&check_with(text, &corpus, &options), "E101"));
    options.pins.insert("Twin".to_owned(), "1.2.3.1".to_owned());
    assert!(!has(&check_with(text, &corpus, &options), "E101"));
}

fn with_pin(name: &str, pin: &str) -> Options {
    let mut options = Options::default();
    options.pins.insert(name.to_owned(), pin.to_owned());
    options
}

// W105
#[test]
fn a_pin_that_matches_no_module_is_reported_at_the_import() {
    let text = "M DEFINITIONS ::= BEGIN IMPORTS Name FROM Base { 1 3 6 1 4 1 99 1 };
        T ::= SEQUENCE { n Name } END";
    for pin in ["rfc9999", "1.2.3.4", "draft-ietf-lamps-foo-03"] {
        let findings = without_notes(check_with(text, &base_corpus(), &with_pin("Base", pin)));
        assert_eq!(codes(&findings), ["W105"], "{pin}");
        let finding = &findings[0];
        assert!(finding.message.contains(pin), "{}", finding.message);
        assert_eq!(&text[std::ops::Range::from(finding.primary.range)], "Base");
        assert!(
            finding.notes.iter().any(|n| n.contains("rfc1000#Base")),
            "{:?}",
            finding.notes
        );
    }
    assert!(
        without_notes(check_with(
            text,
            &base_corpus(),
            &with_pin("Base", "rfc1000")
        ))
        .is_empty()
    );
}

#[test]
fn an_unmatched_pin_of_an_unknown_module_is_reported_with_it() {
    let text = "M DEFINITIONS ::= BEGIN IMPORTS A FROM Nowhere; T ::= SEQUENCE { a A } END";
    let findings = check_with(text, &base_corpus(), &with_pin("Nowhere", "rfc1000"));
    assert_eq!(codes(&findings), ["W105", "W100"]);
    assert!(findings[0].notes.is_empty(), "{:?}", findings[0].notes);
}

#[test]
fn an_unmatched_pin_of_a_module_of_the_document_says_so() {
    let text = "Base DEFINITIONS ::= BEGIN Name ::= INTEGER END
        M DEFINITIONS ::= BEGIN IMPORTS Name FROM Base; T ::= SEQUENCE { n Name } END";
    let findings = check_with(text, &base_corpus(), &with_pin("Base", "rfc9999"));
    assert_eq!(codes(&findings), ["W105"]);
    assert_eq!(
        findings[0].notes,
        ["the import resolved to a module of the documents being checked instead"]
    );
}

#[test]
fn an_unmatched_pin_of_a_module_that_is_not_imported_is_not_reported() {
    let text = "M DEFINITIONS ::= BEGIN IMPORTS Name FROM Base { 1 3 6 1 4 1 99 1 };
        T ::= SEQUENCE { n Name } END";
    let findings = check_with(text, &base_corpus(), &with_pin("Other", "rfc9999"));
    assert!(without_notes(findings).is_empty());
}

// X.680 13.16 f
#[test]
fn with_successors_picks_the_greatest_incremented_oid() {
    let corpus = corpus(&[
        Rec {
            name: "V",
            oid: Some("1.2.3.1"),
            rfc: 1,
            text: "V DEFINITIONS ::= BEGIN A ::= INTEGER END",
        },
        Rec {
            name: "V",
            oid: Some("1.2.3.3"),
            rfc: 2,
            text: "V DEFINITIONS ::= BEGIN A ::= INTEGER B ::= INTEGER END",
        },
    ]);
    let text = "M DEFINITIONS ::= BEGIN IMPORTS B FROM V { 1 2 3 1 } WITH SUCCESSORS; T ::= SEQUENCE { b B } END";
    let findings = without_notes(check_with(text, &corpus, &Options::default()));
    assert!(findings.is_empty(), "{:?}", codes(&findings));
}

#[test]
fn with_descendants_picks_the_largest_oid_below() {
    let corpus = corpus(&[
        Rec {
            name: "V",
            oid: Some("1.2.3.1"),
            rfc: 1,
            text: "V DEFINITIONS ::= BEGIN A ::= INTEGER END",
        },
        Rec {
            name: "V",
            oid: Some("1.2.3.1.7"),
            rfc: 2,
            text: "V DEFINITIONS ::= BEGIN A ::= INTEGER B ::= INTEGER END",
        },
    ]);
    let text = "M DEFINITIONS ::= BEGIN IMPORTS B FROM V { 1 2 3 } WITH DESCENDANTS; T ::= SEQUENCE { b B } END";
    let findings = without_notes(check_with(text, &corpus, &Options::default()));
    assert!(findings.is_empty(), "{:?}", codes(&findings));
}

// X.680 13.9
#[test]
fn assigned_identifier_may_use_a_local_value() {
    let text = "M DEFINITIONS ::= BEGIN IMPORTS Name FROM Base base-oid;
        base-oid OBJECT IDENTIFIER ::= { 1 3 6 1 4 1 99 1 }
        T ::= SEQUENCE { n Name } END";
    assert!(run(text).is_empty());
}

#[test]
fn assigned_identifier_may_not_use_an_undefined_value() {
    let text = "M DEFINITIONS ::= BEGIN IMPORTS Name FROM Base missing-oid;
        T ::= SEQUENCE { n Name } END";
    assert!(run(text).contains(&"E107"));
}

#[test]
fn module_in_the_same_draft_is_found_by_name() {
    let text = "A DEFINITIONS ::= BEGIN EXPORTS X; X ::= INTEGER END
        B DEFINITIONS ::= BEGIN IMPORTS X FROM A; T ::= SEQUENCE { x X } END";
    assert!(run(text).is_empty());
}

#[test]
fn module_in_the_same_draft_is_found_by_oid() {
    let text = "A { 1 2 3 4 } DEFINITIONS ::= BEGIN X ::= INTEGER END
        B DEFINITIONS ::= BEGIN IMPORTS X FROM Renamed { 1 2 3 4 }; T ::= SEQUENCE { x X } END";
    assert!(run(text).is_empty());
}

// X.680 13.16 a: a symbol the target itself imports can be re-imported once
#[test]
fn a_symbol_imported_once_by_the_target_can_be_reimported() {
    let text = "A DEFINITIONS ::= BEGIN IMPORTS Name FROM Base { 1 3 6 1 4 1 99 1 }; END
        B DEFINITIONS ::= BEGIN IMPORTS Name FROM A; T ::= SEQUENCE { n Name } END";
    assert!(run(text).iter().all(|c| *c != "E101"));
}

/// Modules named `V`: one from an obsoleted RFC, one from a current RFC, one each from two drafts, with the given
/// parse status for the newer draft.
fn ranked_corpus(
    with_current_rfc: bool,
    newer_draft: glint_corpus::ParseStatus,
) -> glint_corpus::Corpus {
    use glint_corpus::{Corpus, CorpusData, ModuleSource, SourceKind};
    let module = |oid: &str, symbol: &str| {
        format!(
            "V {{ {} }} DEFINITIONS ::= BEGIN {symbol} ::= INTEGER END",
            oid.replace('.', " ")
        )
    };
    let mut modules = corpus(&[
        Rec {
            name: "V",
            oid: Some("1.2.3.1"),
            rfc: 1000,
            text: &module("1.2.3.1", "Old"),
        },
        Rec {
            name: "V",
            oid: Some("1.2.3.2"),
            rfc: 2000,
            text: &module("1.2.3.2", "Rfc"),
        },
        Rec {
            name: "V",
            oid: Some("1.2.3.3"),
            rfc: 1,
            text: &module("1.2.3.3", "Early"),
        },
        Rec {
            name: "V",
            oid: Some("1.2.3.4"),
            rfc: 1,
            text: &module("1.2.3.4", "Late"),
        },
    ])
    .into_data()
    .modules;
    modules[0].obsoleted_by = vec![2000];
    modules[2].source =
        ModuleSource::draft("draft-a-v-02", "2026-01-10", None, SourceKind::Extracted);
    modules[3].source =
        ModuleSource::draft("draft-b-v-05", "2026-10-01", None, SourceKind::Extracted);
    modules[3].parse_status = newer_draft;
    if !with_current_rfc {
        modules.remove(1);
    }
    Corpus::from_data(CorpusData {
        modules,
        ..CorpusData::default()
    })
}

// policy: import resolution order and I109
#[test]
fn a_current_rfc_comes_before_drafts_and_drafts_before_obsoleted_rfcs() {
    use glint_corpus::ParseStatus;
    let text = |symbol: &str| {
        format!(
            "M DEFINITIONS ::= BEGIN IMPORTS {symbol} FROM V; T ::= SEQUENCE {{ v {symbol} }} END"
        )
    };
    let current = ranked_corpus(true, ParseStatus::Clean);
    let findings = without_notes(check_with(&text("Rfc"), &current, &Options::default()));
    assert!(
        !has(&findings, "E101") && !has(&findings, "I109"),
        "{:?}",
        codes(&findings)
    );

    let drafts = ranked_corpus(false, ParseStatus::Clean);
    let findings = check_with(&text("Late"), &drafts, &Options::default());
    assert!(!has(&findings, "E101"), "{:?}", codes(&findings));
    let note = findings.iter().find(|f| f.code == "I109").unwrap();
    assert!(note.message.contains("draft-b-v-05"), "{}", note.message);
}

#[test]
fn a_draft_module_with_syntax_errors_is_not_chosen_by_name() {
    use glint_corpus::ParseStatus;
    let drafts = ranked_corpus(false, ParseStatus::Unparseable);
    let text = "M DEFINITIONS ::= BEGIN IMPORTS Early FROM V; T ::= SEQUENCE { v Early } END";
    let findings = check_with(text, &drafts, &Options::default());
    assert!(!has(&findings, "E101"), "{:?}", codes(&findings));
    assert!(
        findings
            .iter()
            .any(|f| f.code == "I109" && f.message.contains("draft-a-v-02"))
    );
}

/// A corpus with the module `V` of `draft-a-v-05`, which defines `New`, and `Other` of `draft-b-other-02`.
fn drafts_corpus() -> glint_corpus::Corpus {
    use glint_corpus::{Corpus, CorpusData, ModuleSource, SourceKind};
    let mut modules = corpus(&[
        Rec {
            name: "V",
            oid: None,
            rfc: 1,
            text: "V DEFINITIONS ::= BEGIN New ::= INTEGER END",
        },
        Rec {
            name: "Other",
            oid: None,
            rfc: 1,
            text: "Other DEFINITIONS ::= BEGIN Thing ::= INTEGER END",
        },
    ])
    .into_data()
    .modules;
    modules[0].source =
        ModuleSource::draft("draft-a-v-05", "2026-10-01", None, SourceKind::Extracted);
    modules[1].source = ModuleSource::draft(
        "draft-b-other-02",
        "2026-10-01",
        None,
        SourceKind::Extracted,
    );
    Corpus::from_data(CorpusData {
        modules,
        ..CorpusData::default()
    })
}

fn citing(drafts: &[(&str, Option<&str>)]) -> Options {
    Options {
        cited_drafts: Some(
            drafts
                .iter()
                .map(|(name, revision)| ((*name).to_owned(), revision.map(str::to_owned)))
                .collect(),
        ),
        ..Options::default()
    }
}

fn notes_of<'f>(findings: &'f [glint_sema::Finding], code: &str) -> &'f [String] {
    &findings.iter().find(|f| f.code == code).unwrap().notes
}

// policy: the revision of a draft that the document cites
#[test]
fn an_import_from_another_revision_than_the_cited_one_says_so() {
    let text = "M DEFINITIONS ::= BEGIN IMPORTS New, Gone FROM V;
        T ::= SEQUENCE { n New, g Gone } END";
    let findings = check_with(
        text,
        &drafts_corpus(),
        &citing(&[("draft-a-v", Some("03"))]),
    );
    let note = "the document cites `draft-a-v-03`; the corpus has `-05`";
    assert_eq!(notes_of(&findings, "I109"), [note]);
    assert_eq!(notes_of(&findings, "E101"), [note]);
}

#[test]
fn a_citation_of_the_corpus_revision_or_of_none_adds_no_note() {
    let text = "M DEFINITIONS ::= BEGIN IMPORTS New, Gone FROM V;
        T ::= SEQUENCE { n New, g Gone } END";
    let no_reference_list = Options::default();
    for options in [
        citing(&[("draft-a-v", Some("05"))]),
        citing(&[("draft-a-v", None)]),
        no_reference_list,
    ] {
        let findings = check_with(text, &drafts_corpus(), &options);
        assert!(notes_of(&findings, "I109").is_empty());
        assert!(notes_of(&findings, "E101").is_empty());
    }
}

#[test]
fn an_import_from_a_draft_that_is_not_cited_says_so() {
    let text = "M DEFINITIONS ::= BEGIN IMPORTS New, Gone FROM V;
        T ::= SEQUENCE { n New, g Gone } END";
    let mut options = citing(&[("draft-z-v", Some("03"))]);
    let findings = check_with(text, &drafts_corpus(), &options);
    let note = "`V` was resolved to `draft-a-v-05`, which the document does not cite";
    assert_eq!(notes_of(&findings, "I109"), [note]);
    assert_eq!(notes_of(&findings, "E101"), [note]);

    // a draft does not cite itself
    options.own_document = Some("draft-a-v-06".to_owned());
    let findings = check_with(text, &drafts_corpus(), &options);
    assert!(notes_of(&findings, "I109").is_empty());
}

#[test]
fn an_unknown_module_names_the_modules_of_the_drafts_cited_at_another_revision() {
    let text = "M DEFINITIONS ::= BEGIN IMPORTS Old FROM V-2023 Thing FROM Other;
        T ::= SEQUENCE { o Old, t Thing } END";
    let findings = check_with(
        text,
        &drafts_corpus(),
        &citing(&[
            ("draft-a-v", Some("03")),
            // its module is imported already
            ("draft-b-other", Some("01")),
            // not in the corpus
            ("draft-c-gone", Some("01")),
        ]),
    );
    assert_eq!(
        notes_of(&findings, "W100"),
        ["the document cites `draft-a-v-03`; the corpus has `-05`, which defines `V`"]
    );

    let current = citing(&[("draft-a-v", Some("05"))]);
    let findings = check_with(text, &drafts_corpus(), &current);
    assert!(notes_of(&findings, "W100").is_empty());
}

#[test]
fn an_unknown_module_names_only_the_module_with_another_year_when_there_is_one() {
    use glint_corpus::{Corpus, CorpusData};
    let mut modules = drafts_corpus().into_data().modules;
    modules[1].name = "Thing-2026".to_owned();
    let corpus = Corpus::from_data(CorpusData {
        modules,
        ..CorpusData::default()
    });
    let options = citing(&[("draft-a-v", Some("03")), ("draft-b-other", Some("01"))]);
    let notes = |module: &str| {
        let text = format!(
            "M DEFINITIONS ::= BEGIN IMPORTS X FROM {module}; T ::= SEQUENCE {{ x X }} END"
        );
        notes_of(&check_with(&text, &corpus, &options), "W100").to_vec()
    };
    let renamed =
        "the document cites `draft-b-other-01`; the corpus has `-02`, which defines `Thing-2026`";
    assert_eq!(notes("Thing-2023"), [renamed]);
    assert_eq!(
        notes("Unrelated-2023"),
        [
            "the document cites `draft-a-v-03`; the corpus has `-05`, which defines `V`",
            renamed,
        ]
    );
}

#[test]
fn an_unknown_module_gets_no_note_without_a_reference_list_or_for_an_unparseable_draft_module() {
    use glint_corpus::{Corpus, CorpusData, ParseStatus};
    let text = "M DEFINITIONS ::= BEGIN IMPORTS Old FROM V-2023; T ::= SEQUENCE { o Old } END";
    let no_reference_list = check_with(text, &drafts_corpus(), &Options::default());
    assert!(notes_of(&no_reference_list, "W100").is_empty());

    let mut modules = drafts_corpus().into_data().modules;
    modules[0].parse_status = ParseStatus::Unparseable;
    let corpus = Corpus::from_data(CorpusData {
        modules,
        ..CorpusData::default()
    });
    let findings = check_with(text, &corpus, &citing(&[("draft-a-v", Some("03"))]));
    assert!(notes_of(&findings, "W100").is_empty());
}

#[test]
fn an_unknown_module_names_all_the_modules_of_a_draft_or_the_one_that_dropped_the_year() {
    use glint_corpus::{Corpus, CorpusData};
    let mut modules = drafts_corpus().into_data().modules;
    modules[1].source = modules[0].source.clone();
    let corpus = Corpus::from_data(CorpusData {
        modules,
        ..CorpusData::default()
    });
    let cited = "the document cites `draft-a-v-03`; the corpus has `-05`, which defines";
    for (module, defines) in [("Unrelated", "`V` and `Other`"), ("V-2023", "`V`")] {
        let text = format!(
            "M DEFINITIONS ::= BEGIN IMPORTS X FROM {module}; T ::= SEQUENCE {{ x X }} END"
        );
        let findings = check_with(&text, &corpus, &citing(&[("draft-a-v", Some("03"))]));
        assert_eq!(notes_of(&findings, "W100"), [format!("{cited} {defines}")]);
    }
}

#[test]
fn a_symbol_that_a_draft_module_does_not_export_gets_the_note_too() {
    use glint_corpus::{Corpus, CorpusData};
    let mut modules = drafts_corpus().into_data().modules;
    modules[0].text =
        "V DEFINITIONS ::= BEGIN EXPORTS Shown; Shown ::= INTEGER New ::= INTEGER END".to_owned();
    let corpus = Corpus::from_data(CorpusData {
        modules,
        ..CorpusData::default()
    });
    let text = "M DEFINITIONS ::= BEGIN IMPORTS New FROM V; T ::= SEQUENCE { n New } END";
    let findings = check_with(text, &corpus, &citing(&[("draft-a-v", Some("03"))]));
    let finding = findings.iter().find(|f| f.code == "E101").unwrap();
    assert!(
        finding.message.contains("not exported"),
        "{}",
        finding.message
    );
    assert_eq!(
        finding.notes,
        ["the document cites `draft-a-v-03`; the corpus has `-05`"]
    );
}

// X.680 13.9
#[test]
fn assigned_identifier_may_use_an_imported_value() {
    // No module is named `NotItsName`: the clause finds `Base` only if `base-oid`, imported from `Ids`, is evaluated.
    let text = "Ids { 1 3 6 1 4 1 99 9 } DEFINITIONS ::= BEGIN
            base-oid OBJECT IDENTIFIER ::= { 1 3 6 1 4 1 99 1 } END
        M DEFINITIONS ::= BEGIN
            IMPORTS base-oid FROM Ids { 1 3 6 1 4 1 99 9 } Name FROM NotItsName base-oid;
            T ::= SEQUENCE { n Name } END";
    let found = run(text);
    assert!(found.is_empty(), "{found:?}");
}
