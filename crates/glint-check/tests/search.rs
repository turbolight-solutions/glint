#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use glint_check::{
    Definition, DefinitionKind, Matches, SearchError, SearchIndex, SearchResults, SearchRole,
    complete_query, search,
};
use glint_corpus::{
    Corpus, CorpusData, CorpusProvider, Exports, ModuleRecord, ModuleSource, ParseStatus,
    SourceKind, SyntaxEra,
};

fn record(source: ModuleSource, name: &str, body: &str) -> ModuleRecord {
    ModuleRecord {
        name: name.to_owned(),
        oid: None,
        source,
        rfc_status: None,
        obsoleted_by: Vec::new(),
        syntax_era: SyntaxEra::Neutral,
        text: format!("{name} DEFINITIONS ::= BEGIN\n{body}\nEND"),
        exports: Exports::All,
        parse_status: ParseStatus::Clean,
        sha256: String::new(),
    }
}

fn rfc(number: u32, name: &str, body: &str) -> ModuleRecord {
    let source = ModuleSource::rfc(number, None, SourceKind::Extracted);
    record(source, name, body)
}

fn corpus(modules: Vec<ModuleRecord>) -> Corpus {
    Corpus::from_data(CorpusData {
        modules,
        ..CorpusData::default()
    })
}

fn find(corpus: &Corpus, query: &str) -> SearchResults {
    search(&SearchIndex::build(corpus), corpus, query, None).unwrap()
}

/// `label:line` of every match.
fn places(matches: &Matches) -> Vec<String> {
    matches
        .modules
        .iter()
        .flat_map(|m| {
            m.occurrences
                .iter()
                .map(|o| format!("{}:{}", m.module.label, o.line))
        })
        .collect()
}

fn defined_in(definitions: &[Definition]) -> Vec<&str> {
    definitions
        .iter()
        .map(|d| d.module.label.as_str())
        .collect()
}

#[test]
fn a_clause_is_found_however_it_is_spaced() {
    let corpus = corpus(vec![rfc(
        1,
        "M",
        "A ::= CLASS { &a INTEGER } WITH SYNTAX { A &a }
B ::= CLASS { &b INTEGER } WITH
    SYNTAX { B &b }
C ::= CLASS { &c INTEGER } WITH -- the --SYNTAX { C &c }",
    )]);
    let results = find(&corpus, "WITH SYNTAX");
    assert_eq!(
        places(&results.matches),
        ["rfc1#M:2", "rfc1#M:3", "rfc1#M:5"]
    );
    assert_eq!(results.matches.total, 3);
    assert_eq!(results, find(&corpus, "  WITH\n--x--SYNTAX "));
    assert!(results.definitions.is_empty());
}

#[test]
fn a_match_shows_its_lines_and_what_is_around_it() {
    let corpus = corpus(vec![rfc(
        1,
        "M",
        "B ::= OCTET STRING (CONTAINING T ENCODED\n  BY id-x) -- é",
    )]);
    let results = find(&corpus, "ENCODED BY");
    let occurrence = &results.matches.modules[0].occurrences[0];
    assert_eq!(occurrence.before, "B ::= OCTET STRING (CONTAINING T ");
    assert_eq!(occurrence.matched, "ENCODED\n  BY");
    assert_eq!(occurrence.after, " id-x) -- é");
    assert_eq!((occurrence.line, occurrence.column), (2, 34));
    assert_eq!(occurrence.role, SearchRole::Use);
}

#[test]
fn comments_and_strings_do_not_match() {
    let corpus = corpus(vec![rfc(
        1,
        "M",
        "-- WITH SYNTAX\n/* WITH SYNTAX */ a UTF8String ::= \"WITH SYNTAX\" b INTEGER ::= 1",
    )]);
    assert!(find(&corpus, "WITH SYNTAX").is_empty());
}

#[test]
fn words_match_whole_and_as_they_are_capitalized() {
    let corpus = corpus(vec![rfc(
        1,
        "M",
        "Name ::= INTEGER\nGeneralName ::= Name\nName-2 ::= SEQUENCE { name Name }
C ::= CLASS { &Type, &type INTEGER } T ::= C.&Type",
    )]);
    let results = find(&corpus, "Name");
    assert_eq!(defined_in(&results.definitions), ["rfc1#M"]);
    assert_eq!(places(&results.matches), ["rfc1#M:3", "rfc1#M:4"]);
    assert_eq!(find(&corpus, "&Type").matches.total, 2);
    assert_eq!(find(&corpus, "C.&Type").query, "C . &Type");
}

#[test]
fn another_capitalization_is_suggested_when_nothing_matches() {
    let corpus = corpus(vec![rfc(
        1,
        "M",
        "Foo ::= CLASS { &a INTEGER } WITH SYNTAX { A &a } foo INTEGER ::= 1 T ::= INTEGER (0..foo)",
    )]);
    let results = find(&corpus, "with syntax");
    assert!(results.is_empty());
    assert_eq!(results.suggestions, ["WITH SYNTAX"]);
    assert_eq!(find(&corpus, "FOO").suggestions, ["foo", "Foo"]);
    assert!(find(&corpus, "Foo").suggestions.is_empty());
    assert!(find(&corpus, "Unheard-Of").suggestions.is_empty());
}

fn two_attributes() -> Corpus {
    let class = "ATTRIBUTE ::= CLASS { &id INTEGER }";
    corpus(vec![
        rfc(1, "One", class),
        rfc(2, "Two", class),
        rfc(
            3,
            "UsesOne",
            "IMPORTS ATTRIBUTE FROM One;\na ATTRIBUTE ::= { &id 1 }\nT ::= ATTRIBUTE.&id",
        ),
        rfc(
            4,
            "UsesTwo",
            "IMPORTS ATTRIBUTE FROM Two;\nb ATTRIBUTE ::= { &id 1 }",
        ),
        rfc(
            5,
            "Lost",
            "IMPORTS ATTRIBUTE FROM Nowhere;\nc ATTRIBUTE ::= { &id 1 }",
        ),
    ])
}

#[test]
fn a_name_has_its_definitions_and_every_other_occurrence() {
    let results = find(&two_attributes(), "ATTRIBUTE");
    assert_eq!(defined_in(&results.definitions), ["rfc2#Two", "rfc1#One"]);
    assert!(
        results
            .definitions
            .iter()
            .all(|d| d.kind == DefinitionKind::Class)
    );
    assert_eq!(results.matches.total, 7);
    assert_eq!(results.matches.modules.len(), 3);
    let one = &results.matches.modules[2];
    assert_eq!(one.module.label, "rfc3#UsesOne");
    let roles: Vec<SearchRole> = one.occurrences.iter().map(|o| o.role).collect();
    assert_eq!(
        roles,
        [SearchRole::Import, SearchRole::Use, SearchRole::Use]
    );
    assert_eq!(results.undetermined, Matches::default());
}

#[test]
fn narrowing_keeps_what_leads_to_the_definition_and_sets_the_unknown_apart() {
    let corpus = two_attributes();
    let index = SearchIndex::build(&corpus);
    let results = search(&index, &corpus, "ATTRIBUTE", Some(0)).unwrap();
    assert_eq!(results.narrowed_to.as_deref(), Some("rfc1#One"));
    assert_eq!(defined_in(&results.definitions), ["rfc1#One"]);
    assert_eq!(
        places(&results.matches),
        ["rfc3#UsesOne:2", "rfc3#UsesOne:3", "rfc3#UsesOne:4"]
    );
    assert_eq!(
        places(&results.undetermined),
        ["rfc5#Lost:2", "rfc5#Lost:3"]
    );
    assert_eq!(results.undetermined.total, 2);
}

#[test]
fn narrowing_leaves_out_names_that_are_not_references() {
    let corpus = corpus(vec![rfc(
        1,
        "M",
        "x INTEGER ::= 1\nS ::= SEQUENCE { x INTEGER DEFAULT x }",
    )]);
    let index = SearchIndex::build(&corpus);
    assert_eq!(search(&index, &corpus, "x", None).unwrap().matches.total, 2);
    let narrowed = search(&index, &corpus, "x", Some(0)).unwrap();
    assert_eq!(narrowed.matches.total, 1);
    assert_eq!(narrowed.matches.modules[0].occurrences[0].column, 36);
}

#[test]
fn current_documents_come_first_then_drafts_then_obsoleted_rfcs() {
    let mut old = rfc(9000, "Old", "T ::= INTEGER");
    old.obsoleted_by = vec![9001];
    let draft = ModuleSource::draft("draft-x-00", "2026-01-01", None, SourceKind::Extracted);
    let corpus = corpus(vec![
        old,
        record(draft, "New", "T ::= INTEGER"),
        rfc(5, "Current", "T ::= INTEGER"),
        rfc(6, "Newer", "T ::= INTEGER"),
    ]);
    assert_eq!(
        defined_in(&find(&corpus, "T").definitions),
        [
            "rfc6#Newer",
            "rfc5#Current",
            "draft-x-00#New",
            "rfc9000#Old"
        ]
    );
    let results = find(&corpus, "INTEGER");
    assert!(results.matches.modules[2].module.draft);
    assert_eq!(results.matches.modules[3].module.obsoleted_by, [9001]);
}

#[test]
fn a_text_without_a_module_is_searched_too() {
    let mut broken = rfc(1, "Broken", "");
    broken.text = "Broken ::= WITH SYNTAX ATTRIBUTE".to_owned();
    let mut modules = two_attributes().into_data().modules;
    modules.push(broken);
    let corpus = corpus(modules);
    assert_eq!(find(&corpus, "WITH SYNTAX").matches.total, 1);
    let index = SearchIndex::build(&corpus);
    let narrowed = search(&index, &corpus, "ATTRIBUTE", Some(0)).unwrap();
    assert!(places(&narrowed.undetermined).contains(&"rfc1#Broken:1".to_owned()));
}

#[test]
fn a_query_that_cannot_be_answered_says_why() {
    let corpus = two_attributes();
    let index = SearchIndex::build(&corpus);
    let error = |query: &str, definition| search(&index, &corpus, query, definition).unwrap_err();
    assert_eq!(error("", None), SearchError::Empty);
    assert_eq!(error("  -- only a comment", None), SearchError::Empty);
    assert_eq!(error("{ , }", None), SearchError::NoWord);
    assert_eq!(
        error("\"open", None),
        SearchError::NotNotation("\"".to_owned())
    );
    assert_eq!(
        error("a ; é", None),
        SearchError::NotNotation("é".to_owned())
    );
    assert_eq!(
        error("WITH SYNTAX", Some(0)),
        SearchError::NotAName("WITH SYNTAX".to_owned())
    );
    assert_eq!(
        error("ATTRIBUTE", Some(2)),
        SearchError::NotDefined {
            name: "ATTRIBUTE".to_owned(),
            module: "rfc3#UsesOne".to_owned()
        }
    );
    assert!(matches!(
        error("ATTRIBUTE", Some(corpus.modules().len())),
        SearchError::NotDefined { .. }
    ));
}

fn completions(corpus: &Corpus, query: &str) -> (bool, Vec<String>) {
    let answer = complete_query(&SearchIndex::build(corpus), corpus, query);
    (answer.found, answer.completions)
}

fn clauses() -> Corpus {
    corpus(vec![rfc(
        1,
        "M",
        "WIDTH ::= CLASS { &a INTEGER } WITH SYNTAX { A &a }
B ::= CLASS { &b OBJECT IDENTIFIER } WITH -- the --
    SYNTAX { B &b }
C ::= OCTET STRING (CONTAINING T ENCODED BY id-x)
D ::= A (WITH COMPONENTS { ..., a PRESENT })
withdrawn OBJECT IDENTIFIER ::= { id-x 1 }
E ::= SEQUENCE OF NULL
F ::= SEQUENCE { a INTEGER, b ANY DEFINED BY a }",
    )])
}

#[test]
fn a_completion_brings_the_keywords_that_follow() {
    let (found, offered) = completions(&clauses(), "WIT");
    assert!(!found);
    assert_eq!(
        offered,
        ["WITH", "WITH SYNTAX", "WITH COMPONENTS", "withdrawn"]
    );
    // A name does not bring what follows it, nor does a keyword bring the end of the module.
    assert_eq!(completions(&clauses(), "NUL").1, ["NULL"]);
    assert_eq!(completions(&clauses(), "id").1, ["id-x", "IDENTIFIER"]);
}

#[test]
fn a_keyword_that_never_stands_alone_is_offered_with_the_next() {
    assert_eq!(completions(&clauses(), "ENC").1, ["ENCODED BY"]);
    assert_eq!(completions(&clauses(), "AN").1, ["ANY DEFINED BY"]);
    // As typed it is a query of its own, so it stays.
    assert_eq!(
        completions(&clauses(), "ENCODED"),
        (true, vec!["ENCODED".to_owned(), "ENCODED BY".to_owned()])
    );
}

#[test]
fn the_words_before_the_last_one_count() {
    let corpus = clauses();
    let both = vec!["WITH SYNTAX".to_owned(), "WITH COMPONENTS".to_owned()];
    assert_eq!(completions(&corpus, "WITH SYN").1, ["WITH SYNTAX"]);
    assert_eq!(completions(&corpus, "WITH "), (true, both));
    // The spacing stays as typed, and the capitals become those of the corpus.
    assert_eq!(completions(&corpus, "with  syn").1, ["WITH  SYNTAX"]);
    assert_eq!(
        completions(&corpus, "octet STRING (con").1,
        ["OCTET STRING (CONTAINING"]
    );
    assert!(completions(&corpus, "SYNTAX WI").1.is_empty());
}

#[test]
fn fields_and_names_with_hyphens_are_completed() {
    assert_eq!(completions(&clauses(), "&").1, ["&a", "&b"]);
    assert_eq!(completions(&clauses(), "id-").1, ["id-x"]);
}

#[test]
fn text_that_no_word_can_follow_has_no_completions() {
    for query in [
        "",
        "  ",
        "WITH SYNTAX {",
        "(1",
        "-",
        "\"WI",
        "é",
        "éWI",
        "1WI",
    ] {
        assert!(completions(&clauses(), query).1.is_empty(), "{query}");
    }
}

#[test]
fn at_most_ten_completions_are_offered_the_frequent_first() {
    let mut body: String = (10..30).map(|n| format!("Name{n} ::= NULL\n")).collect();
    body.push_str("X ::= Name29");
    let corpus = corpus(vec![rfc(1, "M", &body)]);
    let offered = completions(&corpus, "Na").1;
    assert_eq!(offered.len(), 10);
    assert_eq!(offered[..2], ["Name29", "Name10"]);
}
