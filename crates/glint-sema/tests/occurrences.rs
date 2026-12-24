#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! What each name of a module is, and which definition it leads to.

mod common;

use common::{Rec, corpus};
use glint_corpus::{Corpus, CorpusProvider};
use glint_sema::{Kind, ModuleGraph, NameTarget, Options, Sem, name_occurrences};

/// `word role target` of every name in the corpus module `module`; a target is `Module.name/kind`.
fn names(corpus: &Corpus, module: &str) -> Vec<String> {
    let options = Options::default();
    let mut graph = ModuleGraph::new(corpus, &options);
    let ids = graph.load_corpus();
    let sem = Sem::new(&graph);
    let record = corpus
        .modules()
        .iter()
        .position(|m| m.name == module)
        .unwrap();
    let text = &corpus.modules()[record].text;
    name_occurrences(&sem, ids[record].unwrap())
        .into_iter()
        .map(|name| {
            let target = match name.target {
                NameTarget::None => String::new(),
                NameTarget::Builtin => " builtin".to_owned(),
                NameTarget::Undetermined => " ?".to_owned(),
                NameTarget::Symbol(sym) => format!(
                    " {}.{}/{:?}",
                    graph.module(sym.module).unwrap().model.name,
                    sem.symbol(sym).unwrap().name,
                    sem.kind(sym)
                ),
            };
            format!("{} {:?}{target}", &text[name.range], name.role)
        })
        .collect()
}

/// The names of `body`, a module `M` that imports `imports`, beside `others`.
fn body(imports: &str, text: &str, others: &[Rec<'_>]) -> Vec<String> {
    let text = format!("M DEFINITIONS ::= BEGIN {imports} {text} END");
    let mut records = vec![Rec {
        name: "M",
        oid: None,
        rfc: 9000,
        text: &text,
    }];
    records.extend(others.iter().map(|r| Rec {
        name: r.name,
        oid: r.oid,
        rfc: r.rfc,
        text: r.text,
    }));
    names(&corpus(&records), "M")
}

fn count(names: &[String], wanted: &str) -> usize {
    names.iter().filter(|n| *n == wanted).count()
}

const A: Rec<'static> = Rec {
    name: "A",
    oid: None,
    rfc: 1,
    text: "A DEFINITIONS ::= BEGIN T ::= INTEGER val INTEGER ::= 1 END",
};

#[test]
fn an_import_and_a_use_lead_to_the_definition() {
    let names = body("IMPORTS T FROM A;", "U ::= SEQUENCE { t T }", &[A]);
    assert_eq!(
        names,
        [
            "M Other",
            "T Import A.T/Type",
            "A Other",
            "U Definition M.U/Type",
            "t Other",
            "T Reference A.T/Type"
        ]
    );
}

#[test]
fn each_kind_of_definition_is_told_apart() {
    let names = body(
        "",
        "C ::= CLASS { &id INTEGER } o C ::= { &id 1 } S C ::= { o } T ::= INTEGER v T ::= 1 V T ::= { 1 | v }
         BM MACRO ::= BEGIN TYPE NOTATION ::= \"X\" VALUE NOTATION ::= value (VALUE T) END",
        &[],
    );
    for (name, kind) in [
        ("C", Kind::Class),
        ("o", Kind::Object),
        ("S", Kind::ObjectSet),
        ("T", Kind::Type),
        ("v", Kind::Value),
        ("V", Kind::ValueSet),
        ("BM", Kind::Macro),
    ] {
        assert_eq!(
            count(&names, &format!("{name} Definition M.{name}/{kind:?}")),
            1,
            "{name}: {names:?}"
        );
    }
    assert_eq!(count(&names, "o Reference M.o/Object"), 1);
    assert_eq!(count(&names, "v Reference M.v/Value"), 1);
}

#[test]
fn a_qualified_name_leads_to_the_import_and_a_bare_one_to_the_local_definition() {
    let names = body(
        "IMPORTS T, val FROM A;",
        "T ::= BOOLEAN U ::= SEQUENCE { a A.T, b T, c INTEGER DEFAULT A.val }",
        &[A],
    );
    assert_eq!(count(&names, "T Reference A.T/Type"), 1);
    assert_eq!(count(&names, "T Reference M.T/Type"), 1);
    assert_eq!(count(&names, "val Reference A.val/Value"), 1);
    assert_eq!(count(&names, "A Other"), 3, "{names:?}");
}

#[test]
fn an_import_is_followed_through_a_module_that_imports_the_name() {
    let through = Rec {
        name: "B",
        oid: None,
        rfc: 2,
        text: "B DEFINITIONS ::= BEGIN EXPORTS T; IMPORTS T FROM A; END",
    };
    let names = body("IMPORTS T FROM B;", "U ::= T", &[A, through]);
    assert_eq!(count(&names, "T Reference A.T/Type"), 1);
    assert_eq!(count(&names, "T Import A.T/Type"), 1);
}

#[test]
fn an_export_leads_to_the_definition() {
    let names = body("EXPORTS U;", "U ::= INTEGER", &[]);
    assert_eq!(count(&names, "U Export M.U/Type"), 1);
}

#[test]
fn identifiers_are_not_references_even_when_a_value_has_the_name() {
    let names = body(
        "",
        "x INTEGER ::= 1
         S ::= SEQUENCE { x INTEGER, e ENUMERATED { x, y(2) }, n INTEGER { x(1) } }
         C ::= CHOICE { x INTEGER }
         c C ::= x : 5
         L ::= S (WITH COMPONENTS { ..., x PRESENT })
         W ::= SEQUENCE { w x < C }
         o OBJECT IDENTIFIER ::= { iso(1) x(2) 3 }",
        &[],
    );
    assert_eq!(count(&names, "x Definition M.x/Value"), 1);
    assert_eq!(count(&names, "x Other"), 8, "{names:?}");
    assert_eq!(count(&names, "x Reference M.x/Value"), 0);
}

#[test]
fn a_value_reference_is_found_in_the_places_values_are_written() {
    let names = body(
        "",
        "max INTEGER ::= 5
         id-a OBJECT IDENTIFIER ::= { 1 2 3 }
         id-b OBJECT IDENTIFIER ::= { id-a 1 }
         T ::= INTEGER (0..max) (max | 1)
         E ::= ENUMERATED { one(max) }
         B ::= OCTET STRING (CONTAINING T ENCODED BY id-a) (CONSTRAINED BY { T })
         D ::= SEQUENCE { d INTEGER DEFAULT max }",
        &[],
    );
    assert_eq!(count(&names, "max Reference M.max/Value"), 4, "{names:?}");
    assert_eq!(count(&names, "id-a Reference M.id-a/Value"), 2);
    assert_eq!(count(&names, "T Reference M.T/Type"), 2);
}

#[test]
fn a_dummy_reference_hides_a_definition_of_its_name() {
    let names = body(
        "",
        "T ::= INTEGER P { T, INTEGER : v } ::= SEQUENCE { t T (0..v) } U ::= P { T, 5 }",
        &[],
    );
    assert_eq!(count(&names, "T Other"), 2, "{names:?}");
    assert_eq!(count(&names, "T Reference M.T/Type"), 1);
    assert_eq!(count(&names, "v Other"), 2);
}

#[test]
fn a_literal_of_a_class_syntax_is_not_the_class_of_that_name() {
    let names = body(
        "",
        "CAPS ::= CLASS { &id INTEGER, &Type } WITH SYNTAX { TYPE &Type IDENTIFIED BY &id }
         ALG ::= CLASS { &Caps CAPS OPTIONAL, &n INTEGER } WITH SYNTAX { [CAPS &Caps] N &n }
         c CAPS ::= { TYPE T IDENTIFIED BY 1 }
         a ALG ::= { CAPS { c } N 1 }
         As ALG ::= { a | { CAPS { c } N 2 }, ... }
         T ::= CAPS.&Type
         P { CAPS } ::= INTEGER
         Q ::= P { CAPS }
         R { CAPS : S } ::= CAPS.&id ({S})",
        &[],
    );
    assert_eq!(
        count(&names, "CAPS Other"),
        4,
        "the literal in the class and two objects, and the dummy of P: {names:?}"
    );
    assert_eq!(
        count(&names, "CAPS Reference M.CAPS/Class"),
        6,
        "a field, a governor, T, the actual parameter, and two in R: {names:?}"
    );
    assert_eq!(count(&names, "c Reference M.c/Object"), 2);
    assert_eq!(count(&names, "T Reference M.T/Type"), 1);
}

#[test]
fn a_literal_is_not_the_type_of_that_name() {
    let names = body(
        "",
        "ID ::= OBJECT IDENTIFIER
         ATTR ::= CLASS { &Type, &id ID } WITH SYNTAX { [SYNTAX &Type] ID &id }
         name ATTR ::= { SYNTAX INTEGER ID {1 2} }
         names ATTR ::= { { ID {1 3} } }
         other ATTR ::= { SYNTAX SEQUENCE OF BOOLEAN ID {1 4} }",
        &[],
    );
    assert_eq!(count(&names, "ID Other"), 4, "{names:?}");
    assert_eq!(count(&names, "ID Reference M.ID/Type"), 1, "{names:?}");
}

#[test]
fn a_class_is_an_actual_parameter_inside_an_object() {
    let names = body(
        "",
        "WRAP ::= CLASS { &id INTEGER } WITH SYNTAX { ID &id }
         ALG ::= CLASS { &Type, &id INTEGER } WITH SYNTAX { TYPE &Type ID &id }
         a ALG ::= { TYPE Identifier {WRAP, {...}} ID 1 }
         Identifier { WRAP : S, X } ::= INTEGER",
        &[],
    );
    assert_eq!(count(&names, "WRAP Reference M.WRAP/Class"), 2, "{names:?}");
    assert_eq!(count(&names, "Identifier Reference M.Identifier/Type"), 1);
}

#[test]
fn component_names_of_a_table_constraint_are_not_references() {
    let names = body(
        "",
        "id INTEGER ::= 1
         C ::= CLASS { &id INTEGER, &Type } Set C ::= { ... }
         S ::= SEQUENCE { id C.&id ({Set}), v C.&Type ({Set}{@id}), w C.&Type ({Set}{@.id}) }",
        &[],
    );
    assert_eq!(count(&names, "id Other"), 3, "{names:?}");
    assert_eq!(count(&names, "Set Reference M.Set/ObjectSet"), 3);
}

#[test]
fn a_built_in_class_needs_no_import() {
    let names = body("", "C ::= TYPE-IDENTIFIER T ::= TYPE-IDENTIFIER.&Type", &[]);
    assert_eq!(count(&names, "TYPE-IDENTIFIER Reference builtin"), 2);
    assert_eq!(count(&names, "C Definition M.C/Class"), 1);
}

#[test]
fn an_imported_1988_string_type_is_the_modules_not_the_built_in_one() {
    let old = Rec {
        name: "Old",
        oid: None,
        rfc: 3,
        text: "Old DEFINITIONS ::= BEGIN UTF8String ::= [UNIVERSAL 12] IMPLICIT OCTET STRING END",
    };
    let names = body(
        "IMPORTS UTF8String FROM Old;",
        "S ::= SEQUENCE { u UTF8String }",
        &[old],
    );
    assert_eq!(
        count(&names, "UTF8String Reference Old.UTF8String/Type"),
        1,
        "{names:?}"
    );
}

#[test]
fn a_macro_is_used_where_its_notation_is_written() {
    let macros = Rec {
        name: "Macros",
        oid: None,
        rfc: 4,
        text: "Macros DEFINITIONS ::= BEGIN OPERATION MACRO ::= BEGIN TYPE NOTATION ::= \"A\" VALUE NOTATION ::= value (VALUE INTEGER) END END",
    };
    let names = body(
        "IMPORTS OPERATION FROM Macros;",
        "T ::= INTEGER op OPERATION ARGUMENT T ::= 5",
        &[macros],
    );
    assert_eq!(
        count(&names, "OPERATION Reference Macros.OPERATION/Macro"),
        1,
        "{names:?}"
    );
    assert_eq!(count(&names, "T Reference M.T/Type"), 1);
}

#[test]
fn what_cannot_be_followed_is_undetermined() {
    let twin = Rec {
        name: "A2",
        oid: None,
        rfc: 5,
        text: "A2 DEFINITIONS ::= BEGIN T ::= BOOLEAN END",
    };
    let names = body(
        "IMPORTS X FROM Nowhere T FROM A T FROM A2 Gone FROM A;",
        "U ::= SEQUENCE { x X, t T, g Gone, n Never }",
        &[A, twin],
    );
    for name in ["X", "T", "Gone", "Never"] {
        assert_eq!(
            count(&names, &format!("{name} Reference ?")),
            1,
            "{names:?}"
        );
    }
    assert_eq!(count(&names, "X Import ?"), 1);
    assert_eq!(count(&names, "T Import A.T/Type"), 1);
    assert_eq!(count(&names, "T Import A2.T/Type"), 1);
}

#[test]
fn a_syntax_error_leaves_the_rest_of_the_module_classified() {
    let names = body(
        "",
        "T ::= INTEGER Bad ::= SEQUENCE { x T ( , y T } Good ::= T",
        &[],
    );
    assert_eq!(count(&names, "T Reference ?"), 1, "{names:?}");
    assert_eq!(count(&names, "T Reference M.T/Type"), 2, "{names:?}");
    assert_eq!(count(&names, "Good Definition M.Good/Type"), 1);
}

#[test]
fn a_reserved_word_is_not_a_name_even_where_the_parser_keeps_words_as_they_are() {
    let names = body(
        "",
        "ATTR ::= CLASS { &id INTEGER, &Type OPTIONAL } WITH SYNTAX { [WITH SYNTAX &Type] ID &id }
        a ATTR ::= { WITH SYNTAX NULL ID 1 }
        Broken ::= SIGNED SEQUENCE { b BOOLEAN }",
        &[],
    );
    for word in ["WITH", "SYNTAX", "NULL", "SEQUENCE", "BOOLEAN", "OPTIONAL"] {
        assert!(
            !names.iter().any(|n| n.split(' ').next() == Some(word)),
            "{word}: {names:#?}"
        );
    }
    assert_eq!(count(&names, "ATTR Reference M.ATTR/Class"), 1);
}
