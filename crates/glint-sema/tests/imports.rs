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

// X.680 13.9 b: the clauses of IMPORTS are in no order
#[test]
fn an_identifier_in_braces_may_use_a_value_that_a_later_clause_imports() {
    // `{ arc 1 }` is the identifier of `Base`, and no module is named `NotItsName`.
    let text = "Ids { 1 3 6 1 4 1 99 9 } DEFINITIONS ::= BEGIN
            arc OBJECT IDENTIFIER ::= { 1 3 6 1 4 1 99 } END
        M DEFINITIONS ::= BEGIN
            IMPORTS Name FROM NotItsName { arc 1 } arc FROM Ids { 1 3 6 1 4 1 99 9 };
            T ::= SEQUENCE { n Name } END";
    let found = run(text);
    assert!(found.is_empty(), "{found:?}");
}

// X.680 13.9 a
#[test]
fn an_identifier_in_braces_may_use_a_value_of_the_module_built_on_a_later_import() {
    // `{ own 1 }` is the identifier of `Base`, and no module is named `NotItsName`.
    let text = "Ids { 1 3 6 1 4 1 99 9 } DEFINITIONS ::= BEGIN
            arc OBJECT IDENTIFIER ::= { 1 3 6 1 4 1 } END
        M DEFINITIONS ::= BEGIN
            IMPORTS Name FROM NotItsName { own 1 } arc FROM Ids { 1 3 6 1 4 1 99 9 };
            own OBJECT IDENTIFIER ::= { arc 99 }
            T ::= SEQUENCE { n Name } END";
    let found = run(text);
    assert!(found.is_empty(), "{found:?}");
}

const N_1997: &str = "N { 1 2 3 3 } DEFINITIONS ::= BEGIN Old ::= INTEGER END";
const N_2012: &str = "N { 1 2 3 7 } DEFINITIONS ::= BEGIN New ::= INTEGER END";
/// Writes out the identifier of the 1997 `N`.
const A: &str =
    "A { 1 2 4 1 } DEFINITIONS ::= BEGIN IMPORTS Old FROM N { 1 2 3 3 }; TA ::= Old END";
/// Imports `N` by name alone, and from it a type that only the 1997 `N` has.
const B: &str = "B { 1 2 4 2 } DEFINITIONS ::= BEGIN IMPORTS Old FROM N; TB ::= Old END";

/// A corpus of modules of another body, each `(document, edition, name, oid, text)`.
fn editions_corpus(records: &[(&str, &str, &str, &str, &str)]) -> glint_corpus::Corpus {
    use glint_corpus::{Corpus, CorpusData, ModuleSource, SourceKind};
    let recs: Vec<Rec<'_>> = records
        .iter()
        .map(|&(_, _, name, oid, text)| Rec {
            name,
            oid: Some(oid),
            rfc: 1,
            text,
        })
        .collect();
    let mut modules = corpus(&recs).into_data().modules;
    for (module, &(document, edition, ..)) in modules.iter_mut().zip(records) {
        module.source = ModuleSource {
            body: "itu-t".to_owned(),
            document: document.to_owned(),
            edition: Some(edition.to_owned()),
            url: None,
            section: None,
            kind: SourceKind::Standalone,
            errata: Vec::new(),
        };
    }
    Corpus::from_data(CorpusData {
        modules,
        ..CorpusData::default()
    })
}

/// The two editions of `N` in X.1, and `siblings` with `B` in the 1999 edition of X.2.
fn x2_corpus(siblings: &[(&'static str, &'static str, &'static str)]) -> glint_corpus::Corpus {
    let mut records = vec![
        ("X.1", "1997", "N", "1.2.3.3", N_1997),
        ("X.1", "2012", "N", "1.2.3.7", N_2012),
        ("X.2", "1999", "B", "1.2.4.2", B),
    ];
    records.extend(
        siblings
            .iter()
            .map(|&(name, oid, text)| ("X.2", "1999", name, oid, text)),
    );
    editions_corpus(&records)
}

/// Checks `text` as a module of that edition of `document`, as the corpus build checks a corpus module.
fn check_as(
    text: &str,
    corpus: &glint_corpus::Corpus,
    document: &str,
    edition: Option<&str>,
) -> Vec<glint_sema::Finding> {
    let options = Options {
        oid_collisions: false,
        oid_labels: false,
        policy_checks: false,
        home_document: Some(document.to_owned()),
        home_edition: edition.map(str::to_owned),
        ..Options::default()
    };
    check_with(text, corpus, &options)
}

// design spec: import resolution order, rule 3
#[test]
fn a_name_only_import_takes_the_edition_that_its_document_names() {
    let corpus = x2_corpus(&[("A", "1.2.4.1", A)]);
    let findings = check_as(B, &corpus, "X.2", Some("1999"));
    assert!(!has(&findings, "E101"), "{:?}", codes(&findings));
    assert_eq!(
        notes_of(&findings, "I103"),
        ["`A` of the same document imports `N` with the identifier 1.2.3.3"]
    );
}

#[test]
fn a_draft_follows_its_own_modules_whatever_their_order() {
    let corpus = x2_corpus(&[]);
    for text in [format!("{A}\n{B}"), format!("{B}\n{A}")] {
        let findings = check_with(&text, &corpus, &Options::default());
        assert!(!has(&findings, "E101"), "{:?}", codes(&findings));
        assert_eq!(
            notes_of(&findings, "I103"),
            ["`A` of the same document imports `N` with the identifier 1.2.3.3"]
        );
    }
}

#[test]
fn a_document_that_names_two_editions_decides_nothing() {
    let c = "C { 1 2 4 3 } DEFINITIONS ::= BEGIN IMPORTS New FROM N { 1 2 3 7 }; TC ::= New END";
    let corpus = x2_corpus(&[("A", "1.2.4.1", A), ("C", "1.2.4.3", c)]);
    let findings = check_as(B, &corpus, "X.2", Some("1999"));
    assert!(has(&findings, "E101"), "{:?}", codes(&findings));
    assert!(notes_of(&findings, "I103").is_empty());
}

#[test]
fn an_edition_that_the_corpus_lacks_decides_nothing() {
    let a = "A { 1 2 4 1 } DEFINITIONS ::= BEGIN IMPORTS Old FROM N { 1 2 3 5 }; TA ::= Old END";
    let corpus = x2_corpus(&[("A", "1.2.4.1", a)]);
    let findings = check_as(B, &corpus, "X.2", Some("1999"));
    assert!(has(&findings, "E101"), "{:?}", codes(&findings));
}

// Only an identifier that is written out counts: a value's needs its module resolved, and the choice would then
// depend on the order in which modules are loaded.
#[test]
fn an_identifier_given_through_a_value_decides_nothing() {
    let whole = "A { 1 2 4 1 } DEFINITIONS ::= BEGIN IMPORTS Old FROM N n-1997;
        n-1997 OBJECT IDENTIFIER ::= { 1 2 3 3 } TA ::= Old END";
    let last_arc = "A { 1 2 4 1 } DEFINITIONS ::= BEGIN IMPORTS Old FROM N { 1 2 3 edition };
        edition INTEGER ::= 3 TA ::= Old END";
    for a in [whole, last_arc] {
        let corpus = x2_corpus(&[("A", "1.2.4.1", a)]);
        let findings = check_as(B, &corpus, "X.2", Some("1999"));
        assert!(has(&findings, "E101"), "{a}: {:?}", codes(&findings));
    }
}

// X.680 32.3: the names of the root arcs, and the `name(number)` form, are not value references
#[test]
fn an_identifier_written_with_arc_names_decides() {
    let a = "A { 1 2 4 1 } DEFINITIONS ::= BEGIN
        IMPORTS Old FROM N { iso member-body(2) 3 edition(3) }; TA ::= Old END";
    let corpus = x2_corpus(&[("A", "1.2.4.1", a)]);
    let findings = check_as(B, &corpus, "X.2", Some("1999"));
    assert!(!has(&findings, "E101"), "{:?}", codes(&findings));
}

// design spec: import resolution order, rule 3
#[test]
fn a_module_of_the_document_in_another_edition_comes_before_other_documents() {
    let n_2005 = "N { 1 2 3 5 } DEFINITIONS ::= BEGIN Mid ::= INTEGER END";
    let b = "B { 1 2 4 2 } DEFINITIONS ::= BEGIN IMPORTS Mid FROM N; TB ::= Mid END";
    let corpus = editions_corpus(&[
        ("X.1", "1997", "N", "1.2.3.3", N_1997),
        ("X.1", "2012", "N", "1.2.3.7", N_2012),
        ("X.2", "2005", "N", "1.2.3.5", n_2005),
        ("X.2", "1999", "B", "1.2.4.2", b),
    ]);
    let findings = check_as(b, &corpus, "X.2", Some("1999"));
    assert!(!has(&findings, "E101"), "{:?}", codes(&findings));
    assert!(notes_of(&findings, "I103").is_empty());
}

#[test]
fn the_modules_of_another_edition_of_the_document_do_not_decide() {
    let a_2005 =
        "A { 1 2 4 9 } DEFINITIONS ::= BEGIN IMPORTS New FROM N { 1 2 3 7 }; TA ::= New END";
    let b_2005 = "B { 1 2 4 10 } DEFINITIONS ::= BEGIN IMPORTS New FROM N; TB ::= New END";
    let corpus = editions_corpus(&[
        ("X.1", "1997", "N", "1.2.3.3", N_1997),
        ("X.1", "2012", "N", "1.2.3.7", N_2012),
        ("X.2", "1999", "A", "1.2.4.1", A),
        ("X.2", "1999", "B", "1.2.4.2", B),
        ("X.2", "2005", "A", "1.2.4.9", a_2005),
        ("X.2", "2005", "B", "1.2.4.10", b_2005),
    ]);
    for (text, edition, identifier) in [(B, "1999", "1.2.3.3"), (b_2005, "2005", "1.2.3.7")] {
        let findings = check_as(text, &corpus, "X.2", Some(edition));
        assert!(!has(&findings, "E101"), "{edition}: {:?}", codes(&findings));
        assert_eq!(
            notes_of(&findings, "I103"),
            [format!(
                "`A` of the same document imports `N` with the identifier {identifier}"
            )]
        );
    }
}

#[test]
fn within_a_document_an_import_takes_the_module_of_the_importer_s_edition() {
    let corpus = editions_corpus(&[
        (
            "X.1",
            "1997",
            "Q",
            "1.2.6.3",
            "Q { 1 2 6 3 } DEFINITIONS ::= BEGIN OldOnly ::= INTEGER END",
        ),
        (
            "X.1",
            "2012",
            "Q",
            "1.2.6.7",
            "Q { 1 2 6 7 } DEFINITIONS ::= BEGIN NewOnly ::= INTEGER END",
        ),
    ]);
    let p = |oid: &str, symbol: &str| {
        format!("P {{ {oid} }} DEFINITIONS ::= BEGIN IMPORTS {symbol} FROM Q; T ::= {symbol} END")
    };
    for (text, edition) in [
        (p("1 2 5 3", "OldOnly"), "1997"),
        (p("1 2 5 7", "NewOnly"), "2012"),
    ] {
        let findings = check_as(&text, &corpus, "X.1", Some(edition));
        assert!(!has(&findings, "E101"), "{edition}: {:?}", codes(&findings));
        assert!(notes_of(&findings, "I103").is_empty(), "{edition}");
    }
}

// X.680 13.11: an identifier that no module has is not a name alone
#[test]
fn an_import_with_an_identifier_that_the_corpus_lacks_does_not_follow_the_document() {
    let b = "B { 1 2 4 2 } DEFINITIONS ::= BEGIN IMPORTS New FROM N { 1 2 3 5 }; TB ::= New END";
    let corpus = x2_corpus(&[("A", "1.2.4.1", A)]);
    let findings = check_as(b, &corpus, "X.2", Some("1999"));
    let mismatch = findings.iter().find(|f| f.code == "W102").unwrap();
    assert!(
        mismatch.message.contains("its identifier is 1.2.3.7"),
        "{}",
        mismatch.message
    );
}

#[test]
fn a_pin_overrides_what_the_document_names() {
    let b = "B { 1 2 4 2 } DEFINITIONS ::= BEGIN IMPORTS New FROM N; TB ::= New END";
    let corpus = x2_corpus(&[("A", "1.2.4.1", A)]);
    let options = Options {
        home_document: Some("X.2".to_owned()),
        home_edition: Some("1999".to_owned()),
        ..with_pin("N", "1.2.3.7")
    };
    let findings = check_with(b, &corpus, &options);
    assert!(!has(&findings, "E101"), "{:?}", codes(&findings));
}

// design spec: import resolution order, rule 3
#[test]
fn what_the_document_names_comes_before_another_edition_of_the_document() {
    let n_2005 = "N { 1 2 3 5 } DEFINITIONS ::= BEGIN Mid ::= INTEGER END";
    let corpus = editions_corpus(&[
        ("X.1", "1997", "N", "1.2.3.3", N_1997),
        ("X.1", "2012", "N", "1.2.3.7", N_2012),
        ("X.2", "2005", "N", "1.2.3.5", n_2005),
        ("X.2", "1999", "A", "1.2.4.1", A),
        ("X.2", "1999", "B", "1.2.4.2", B),
    ]);
    let findings = check_as(B, &corpus, "X.2", Some("1999"));
    assert!(!has(&findings, "E101"), "{:?}", codes(&findings));
    assert_eq!(
        notes_of(&findings, "I103"),
        ["`A` of the same document imports `N` with the identifier 1.2.3.3"]
    );
}

// Two RFCs may publish one module under one identifier (RFC 3852 and RFC 5652 both have
// `CryptographicMessageSyntax2004`): the import takes the one that an import with the identifier takes.
#[test]
fn an_identifier_that_two_records_share_names_the_one_an_import_by_identifier_finds() {
    let v = |oid: &str, symbol: &str| {
        format!("V {{ {oid} }} DEFINITIONS ::= BEGIN {symbol} ::= INTEGER END")
    };
    let (obsoleted, current, other) = (
        v("1 2 3 1", "Gone"),
        v("1 2 3 1", "Kept"),
        v("1 2 3 9", "Other"),
    );
    let corpus = corpus(&[
        Rec {
            name: "V",
            oid: Some("1.2.3.1"),
            rfc: 1000,
            text: &obsoleted,
        },
        Rec {
            name: "V",
            oid: Some("1.2.3.1"),
            rfc: 2000,
            text: &current,
        },
        Rec {
            name: "V",
            oid: Some("1.2.3.9"),
            rfc: 3000,
            text: &other,
        },
    ]);
    let text = "A DEFINITIONS ::= BEGIN IMPORTS Kept FROM V { 1 2 3 1 }; TA ::= Kept END
        B DEFINITIONS ::= BEGIN IMPORTS Kept FROM V; TB ::= Kept END";
    let findings = check_with(text, &corpus, &Options::default());
    assert!(!has(&findings, "E101"), "{:?}", codes(&findings));
}

// Modules of other documents checked in the same run are not of the importer's document.
#[test]
fn a_module_of_another_document_in_the_run_does_not_decide() {
    use glint_sema::{DraftSource, SnippetOptions, analyze_with_context};
    use glint_syntax::{ParseOptions, parse_source_with};
    let source = |text: &str| DraftSource {
        text: text.to_owned(),
        parse: parse_source_with(text, ParseOptions::default()),
    };
    let corpus = x2_corpus(&[]);
    let options = Options::default();
    let findings = analyze_with_context(
        vec![source(B)],
        Vec::new(),
        vec![source(A)],
        &SnippetOptions::default(),
        &corpus,
        &options,
    )
    .findings;
    assert!(has(&findings, "E101"), "{:?}", codes(&findings));
    assert!(notes_of(&findings, "I103").is_empty());
}
