mod common;
use common::*;
use glint_sema::Options;

fn run(text: &str) -> Vec<&'static str> {
    codes(&without_notes(check(text)))
}

fn two(a: &str, b: &str) -> Vec<&'static str> {
    let corpus = corpus(&[Rec {
        name: "A",
        oid: None,
        rfc: 1,
        text: a,
    }]);
    codes(&without_notes(check_with(b, &corpus, &Options::default())))
}

// X.680 14.4
#[test]
fn undefined_type_reference() {
    assert_eq!(
        run("M DEFINITIONS ::= BEGIN T ::= SEQUENCE { a Nope } END"),
        ["E110"]
    );
}

#[test]
fn defined_type_reference_is_fine() {
    assert!(run("M DEFINITIONS ::= BEGIN T ::= SEQUENCE { a U } U ::= INTEGER END").is_empty());
}

#[test]
fn undefined_value_reference_in_a_default() {
    assert_eq!(
        run("M DEFINITIONS ::= BEGIN T ::= SEQUENCE { a INTEGER DEFAULT nope } END"),
        ["E110"]
    );
}

#[test]
fn named_number_in_a_default_is_not_a_reference() {
    let text = "M DEFINITIONS ::= BEGIN
        V ::= INTEGER { one(1), two(2) }
        T ::= SEQUENCE { a V DEFAULT one } END";
    assert!(run(text).is_empty());
}

#[test]
fn enumeration_item_in_a_default_is_not_a_reference() {
    let text = "M DEFINITIONS ::= BEGIN
        V ::= ENUMERATED { red, green }
        T ::= SEQUENCE { a V DEFAULT red } END";
    assert!(run(text).is_empty());
}

#[test]
fn dummy_references_are_in_scope_inside_parameterized_assignments() {
    let text = "M DEFINITIONS ::= BEGIN Pair{Elem} ::= SEQUENCE { a Elem, b Elem } END";
    assert!(run(text).is_empty());
}

// X.680 14.7: external references need the module in IMPORTS
#[test]
fn external_reference_to_a_module_not_in_imports() {
    assert_eq!(
        run("M DEFINITIONS ::= BEGIN T ::= SEQUENCE { a Other.Thing } END"),
        ["E110"]
    );
}

// X.680 13.16 c
#[test]
fn external_reference_to_a_symbol_not_imported_from_that_module() {
    let a = "A DEFINITIONS ::= BEGIN X ::= INTEGER Y ::= BOOLEAN END";
    let b = "M DEFINITIONS ::= BEGIN IMPORTS X FROM A; T ::= SEQUENCE { a A.Y, b X } END";
    assert_eq!(two(a, b), ["E110"]);
}

#[test]
fn external_reference_to_an_imported_symbol_is_fine() {
    let a = "A DEFINITIONS ::= BEGIN X ::= INTEGER END";
    let b = "M DEFINITIONS ::= BEGIN IMPORTS X FROM A; T ::= SEQUENCE { a A.X } END";
    assert!(two(a, b).iter().all(|c| *c != "E110"));
}

// X.680 13.21
#[test]
fn two_assignments_with_the_same_name() {
    assert_eq!(
        run("M DEFINITIONS ::= BEGIN T ::= INTEGER T ::= BOOLEAN END"),
        ["E111"]
    );
}

// X.683 8.2
#[test]
fn parameterized_and_plain_assignments_share_the_name_space() {
    assert_eq!(
        run("M DEFINITIONS ::= BEGIN T ::= INTEGER T{X} ::= SEQUENCE { a X } END"),
        ["E111"]
    );
}

#[test]
fn unused_import() {
    let a = "A DEFINITIONS ::= BEGIN X ::= INTEGER Y ::= BOOLEAN END";
    let b = "M DEFINITIONS ::= BEGIN IMPORTS X, Y FROM A; T ::= SEQUENCE { a X } END";
    assert_eq!(two(a, b), ["W112"]);
}

/// A document of three modules: `Ids` with its `definitions`, `Target` with the type `T`, and `M` with `imports`,
/// which uses `T`.
fn importing_through_ids(definitions: &str, imports: &str) -> Vec<&'static str> {
    run(&format!(
        "Ids {{1 3 9999 0}} DEFINITIONS ::= BEGIN {definitions} END
         Target {{1 3 9999 1}} DEFINITIONS ::= BEGIN T ::= INTEGER END
         M DEFINITIONS ::= BEGIN IMPORTS {imports}; U ::= T END"
    ))
}

// X.680 13.9: a value reference may stand for a module's identifier
#[test]
fn an_import_that_identifies_a_module_is_used() {
    let codes = importing_through_ids(
        "target OBJECT IDENTIFIER ::= {1 3 9999 1}",
        "target FROM Ids {1 3 9999 0} T FROM Target target",
    );
    assert!(codes.is_empty(), "{codes:?}");
}

#[test]
fn an_import_that_identifies_a_module_by_its_qualified_name_is_used() {
    let codes = importing_through_ids(
        "target OBJECT IDENTIFIER ::= {1 3 9999 1}",
        "target FROM Ids {1 3 9999 0} T FROM Target Ids.target",
    );
    assert!(codes.is_empty(), "{codes:?}");
}

// X.680 13.9, 32.3: a value reference may begin a module's identifier
#[test]
fn an_import_referred_to_in_a_module_identifier_is_used() {
    let codes = importing_through_ids(
        "root OBJECT IDENTIFIER ::= {1 3 9999}",
        "root FROM Ids {1 3 9999 0} T FROM Target {root 1}",
    );
    assert!(codes.is_empty(), "{codes:?}");
}

// X.680 32.3: the name of a `name(number)` component is a label, not a reference to the value of that name
#[test]
fn a_label_in_a_module_identifier_does_not_use_an_import_of_that_name() {
    let codes = importing_through_ids(
        "target OBJECT IDENTIFIER ::= {1 3 9999 1}",
        "target FROM Ids {1 3 9999 0} T FROM Target {1 3 9999 target(1)}",
    );
    assert_eq!(codes, ["W112"]);
}

// X.680 13.20
#[test]
fn symbol_imported_from_two_modules_must_be_qualified() {
    let a = "A DEFINITIONS ::= BEGIN X ::= INTEGER END";
    let b = "B DEFINITIONS ::= BEGIN X ::= BOOLEAN END";
    let corpus = corpus(&[
        Rec {
            name: "A",
            oid: None,
            rfc: 1,
            text: a,
        },
        Rec {
            name: "B",
            oid: None,
            rfc: 2,
            text: b,
        },
    ]);
    let unqualified =
        "M DEFINITIONS ::= BEGIN IMPORTS X FROM A X FROM B; T ::= SEQUENCE { a X } END";
    let findings = without_notes(check_with(unqualified, &corpus, &Options::default()));
    assert_eq!(codes(&findings), ["E114"]);
    let qualified =
        "M DEFINITIONS ::= BEGIN IMPORTS X FROM A X FROM B; T ::= SEQUENCE { a A.X, b B.X } END";
    let findings = without_notes(check_with(qualified, &corpus, &Options::default()));
    assert!(findings.is_empty(), "{:?}", codes(&findings));
}

// X.680 13.20, 14.6: the import of a name the module also defines can only be written `A.X`, and the module's own
// definition can only be written bare, so a bare `X` is the local one: no E114, and `TRUE` is a value of it.
#[test]
fn bare_name_defined_locally_and_imported_is_the_local_one() {
    let a = "A DEFINITIONS ::= BEGIN X ::= INTEGER END";
    let b = "M DEFINITIONS ::= BEGIN IMPORTS X FROM A; X ::= BOOLEAN T ::= SEQUENCE { a X, b A.X } v X ::= TRUE END";
    assert_eq!(two(a, b), ["W115"]);
}

// X.680 13.20: valid when every use is qualified, but deprecated.
#[test]
fn symbol_defined_locally_and_imported_is_deprecated() {
    let a = "A DEFINITIONS ::= BEGIN X ::= INTEGER END";
    let b = "M DEFINITIONS ::= BEGIN IMPORTS X FROM A; X ::= BOOLEAN T ::= SEQUENCE { a A.X } END";
    let corpus = corpus(&[Rec {
        name: "A",
        oid: None,
        rfc: 1,
        text: a,
    }]);
    let findings = without_notes(check_with(b, &corpus, &Options::default()));
    assert_eq!(codes(&findings), ["W115"]);
    let finding = findings.first().expect("one finding");
    assert!(
        finding
            .message
            .contains("`X` is imported from `A` and also defined here"),
        "{}",
        finding.message
    );
    // Reported on the local definition, not on the import.
    let at = b.find("X ::=").expect("the definition");
    assert_eq!(usize::from(finding.primary.range.start()), at);
}

#[test]
fn macro_notation_assignments_are_not_checked() {
    let text = "M DEFINITIONS ::= BEGIN IMPORTS OBJECT-TYPE FROM RFC-1212;
        x OBJECT-TYPE SYNTAX Mystery ACCESS read-only ::= { y 1 }
        END";
    let findings = without_notes(check(text));
    assert!(
        findings.iter().all(|f| f.code != "E110"),
        "{:?}",
        codes(&findings)
    );
}
