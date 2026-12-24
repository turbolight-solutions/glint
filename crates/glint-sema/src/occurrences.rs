//! What every name of a module is, by its place in the syntax and then by lookup, and which definition it leads to.

use std::collections::{HashMap, HashSet};

use glint_syntax::{
    SyntaxKind, SyntaxNode, SyntaxToken, TextRange, is_all_upper, is_later_edition_word,
    is_reserved,
};

use crate::graph::{Found, LoadedModule, Lookup, ModuleId};
use crate::model::ExportsModel;
use crate::sem::{ClassRes, Dummy, FieldKind, Sem, SymRef, SynItem, dummies_of};
use crate::view::type_child;

/// What a name is where it is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameRole {
    /// The name an assignment defines.
    Definition,
    /// A symbol of an `IMPORTS` clause.
    Import,
    /// A symbol of the `EXPORTS` clause.
    Export,
    Reference,
    /// Not a reference to an assignment: an identifier of a component, number or arc, a module name, a dummy
    /// reference, or a literal of a class's syntax.
    Other,
}

/// The definition a name leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameTarget {
    /// The name is not a reference.
    None,
    Symbol(SymRef),
    /// `TYPE-IDENTIFIER` or `ABSTRACT-SYNTAX` (X.681 Annexes A and B).
    Builtin,
    /// A reference whose definition is not known: the import does not resolve, the name is imported twice or is not
    /// defined, or the text around it does not parse.
    Undetermined,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NameOccurrence {
    pub range: TextRange,
    pub role: NameRole,
    pub target: NameTarget,
}

/// Every name of `module`, in text order. A reserved word is not a name, except one that old modules may define
/// ([`is_later_edition_word`]), where it is a reference or defined.
pub fn name_occurrences(sem: &Sem<'_, '_>, module: ModuleId) -> Vec<NameOccurrence> {
    let Some(loaded) = sem.graph.module(module) else {
        return Vec::new();
    };
    let tokens: Vec<SyntaxToken> = loaded
        .node
        .syntax()
        .descendants_with_tokens()
        .filter_map(|element| element.into_token())
        .filter(|token| !token.kind().is_trivia())
        .collect();
    let mut classifier = Classifier {
        sem,
        loaded,
        declared: declared_names(sem, loaded),
        scope: None,
    };
    (0..tokens.len())
        .filter_map(|at| classifier.classify(&tokens, at))
        .collect()
}

/// The names that the module model places: definitions, imports and exports.
fn declared_names(
    sem: &Sem<'_, '_>,
    loaded: &LoadedModule,
) -> HashMap<TextRange, (NameRole, NameTarget)> {
    let model = &loaded.model;
    let mut declared = HashMap::new();
    for (index, symbol) in model.symbols.iter().enumerate() {
        let sym = SymRef {
            module: loaded.id,
            index,
        };
        declared.insert(
            symbol.name_range,
            (NameRole::Definition, NameTarget::Symbol(sym)),
        );
    }
    for (index, clause) in model.imports.iter().enumerate() {
        for symbol in &clause.symbols {
            let found = sem.graph.imported_from(loaded.id, index, &symbol.name);
            declared.insert(symbol.range, (NameRole::Import, target_of(sem, found)));
        }
    }
    if let ExportsModel::List(names) = &model.exports {
        for (name, range) in names {
            let lookup = sem.graph.lookup(loaded.id, name);
            let target = lookup.map_or(NameTarget::Undetermined, |l| target_of_lookup(sem, l));
            declared.insert(*range, (NameRole::Export, target));
        }
    }
    declared
}

fn target_of(sem: &Sem<'_, '_>, found: Found) -> NameTarget {
    match found {
        Found::Symbol { module, .. } if sem.graph.builtin() == Some(module) => NameTarget::Builtin,
        Found::Symbol { module, index } => NameTarget::Symbol(SymRef { module, index }),
        Found::Opaque | Found::MissingInTarget => NameTarget::Undetermined,
    }
}

fn target_of_lookup(sem: &Sem<'_, '_>, lookup: Lookup) -> NameTarget {
    if lookup.ambiguous {
        NameTarget::Undetermined
    } else {
        target_of(sem, lookup.found)
    }
}

/// How sure the syntax tree is that a name is a reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Identifier,
    Reference,
    /// Notation the parser keeps as tokens, because its grammar depends on what names denote: a reference if the name
    /// is one the module defines or imports.
    Neutral,
    /// Inside text that does not parse.
    Broken,
}

fn place_of(token: &SyntaxToken) -> Place {
    if token
        .parent_ancestors()
        .any(|n| n.kind() == SyntaxKind::ErrorNode)
    {
        return Place::Broken;
    }
    let Some(parent) = token.parent() else {
        return Place::Broken;
    };
    match parent.kind() {
        SyntaxKind::ModuleIdentifier
        | SyntaxKind::GlobalModuleReference
        | SyntaxKind::MacroDefinition
        | SyntaxKind::NamedType
        | SyntaxKind::NamedNumber
        | SyntaxKind::Enumeration
        | SyntaxKind::NamedConstraint
        | SyntaxKind::SelectionType
        | SyntaxKind::Parameter
        | SyntaxKind::EncodingReferenceDefault
        | SyntaxKind::EncodingPrefix
        | SyntaxKind::EncodingControlSection => Place::Identifier,
        SyntaxKind::BraceGroup if is_syntax_list(&parent) => Place::Identifier,
        SyntaxKind::DefinedType | SyntaxKind::ObjectClassFieldType | SyntaxKind::TypeFromObject => {
            Place::Reference
        }
        _ => Place::Neutral,
    }
}

/// Whether the braces hold the `WITH SYNTAX` list of a class.
fn is_syntax_list(group: &SyntaxNode) -> bool {
    group
        .parent()
        .is_some_and(|n| n.kind() == SyntaxKind::ObjectClassDef)
}

struct Classifier<'s, 'g, 'c> {
    sem: &'s Sem<'g, 'c>,
    loaded: &'g LoadedModule,
    declared: HashMap<TextRange, (NameRole, NameTarget)>,
    /// The scope of the assignment last looked at.
    scope: Option<Scope>,
}

/// What an assignment gives a meaning of its own.
struct Scope {
    assignment: TextRange,
    dummies: Vec<Dummy>,
    /// The words of the syntax of the class that governs the assignment, and of the classes of its fields.
    literals: HashSet<String>,
}

impl Classifier<'_, '_, '_> {
    fn classify(&mut self, tokens: &[SyntaxToken], at: usize) -> Option<NameOccurrence> {
        let token = tokens.get(at)?;
        let name = token.text();
        let model = &self.loaded.model;
        let is_name = token.kind().is_name()
            || (token.kind() == SyntaxKind::Keyword
                && !(model.local(name).is_empty() && model.imported(name).is_empty()));
        let reserved = is_reserved(name);
        if !is_name || (reserved && !is_later_edition_word(name)) {
            return None;
        }
        let range = token.text_range();
        let (role, target) = match self.declared.get(&range) {
            Some(&declared) => declared,
            None => match self.reference(tokens, at, token) {
                Some(target) => (NameRole::Reference, target),
                None if reserved => return None,
                None => (NameRole::Other, NameTarget::None),
            },
        };
        Some(NameOccurrence {
            range,
            role,
            target,
        })
    }

    /// What the name at `at` refers to; `None` when it is not a reference.
    fn reference(
        &mut self,
        tokens: &[SyntaxToken],
        at: usize,
        token: &SyntaxToken,
    ) -> Option<NameTarget> {
        let place = place_of(token);
        match place {
            Place::Broken => return Some(NameTarget::Undetermined),
            Place::Identifier => return None,
            Place::Reference | Place::Neutral => {}
        }
        let kind = |index: Option<usize>| index.and_then(|i| tokens.get(i)).map(SyntaxToken::kind);
        let previous = kind(at.checked_sub(1));
        let next = kind(at.checked_add(1));
        let after_next = kind(at.checked_add(2));
        let is_lower = token.kind() == SyntaxKind::LowerName;

        // `Module.name`, unless the name ends a component path such as `@a.b`.
        if !is_lower && next == Some(SyntaxKind::Dot) && after_next.is_some_and(SyntaxKind::is_name)
        {
            return None;
        }
        match previous {
            Some(SyntaxKind::At) => return None,
            Some(SyntaxKind::Dot) => {
                let qualifier = at
                    .checked_sub(2)
                    .and_then(|i| tokens.get(i))
                    .filter(|t| t.kind() == SyntaxKind::UpperName)?;
                let lookup =
                    self.sem
                        .graph
                        .lookup_qualified(self.loaded.id, qualifier.text(), token.text());
                return Some(
                    lookup.map_or(NameTarget::Undetermined, |l| target_of(self.sem, l.found)),
                );
            }
            _ => {}
        }
        // `iso(1)` in an object identifier, and `alternative : value`.
        if place == Place::Neutral
            && is_lower
            && matches!(next, Some(SyntaxKind::LParen | SyntaxKind::Colon))
        {
            return None;
        }
        if self
            .scope(token)
            .is_some_and(|scope| scope.dummies.iter().any(|d| d.name == token.text()))
        {
            return None;
        }
        match self.sem.graph.lookup(self.loaded.id, token.text()) {
            None if place == Place::Neutral => None,
            None => Some(NameTarget::Undetermined),
            Some(lookup) => {
                let target = target_of_lookup(self.sem, lookup);
                let literal =
                    place == Place::Neutral && self.is_literal(token, target, previous, next);
                (!literal).then_some(target)
            }
        }
    }

    /// The scope of the assignment that `token` is in.
    fn scope(&mut self, token: &SyntaxToken) -> Option<&Scope> {
        let range = token.text_range();
        let known = self
            .scope
            .as_ref()
            .is_some_and(|scope| scope.assignment.contains_range(range));
        if !known {
            self.scope = token
                .parent_ancestors()
                .find(|n| {
                    matches!(
                        n.kind(),
                        SyntaxKind::TypeAssignment
                            | SyntaxKind::ValueAssignment
                            | SyntaxKind::ValueSetAssignment
                    )
                })
                .map(|assignment| Scope {
                    assignment: assignment.text_range(),
                    dummies: dummies_of(&assignment),
                    literals: self.literals_of(&assignment),
                });
        }
        self.scope.as_ref()
    }

    /// The literals (X.681 10.6) that the objects in `assignment` can be written with.
    fn literals_of(&self, assignment: &SyntaxNode) -> HashSet<String> {
        let mut literals = HashSet::new();
        let governor = match assignment.kind() {
            SyntaxKind::ValueAssignment | SyntaxKind::ValueSetAssignment => type_child(assignment),
            _ => None,
        };
        let mut classes: Vec<SymRef> = governor
            .and_then(|node| self.sem.class_ref(self.loaded.id, &node))
            .into_iter()
            .collect();
        let mut seen = HashSet::new();
        while let Some(class) = classes.pop() {
            if !seen.insert(class) {
                continue;
            }
            let Some(info) = self.sem.class_info(class) else {
                continue;
            };
            if let Some(syntax) = &info.syntax {
                collect_literals(&syntax.items, &mut literals);
            }
            classes.extend(info.fields.iter().filter_map(|field| match field.kind {
                FieldKind::Object(ClassRes::Class(c))
                | FieldKind::ObjectSet(ClassRes::Class(c)) => Some(c),
                _ => None,
            }));
        }
        literals
    }

    /// Whether a word in token notation that also names a definition is a literal of a class's syntax: RFC 5912 has a
    /// class `SMIME-CAPS` and objects written `{ ... SMIME-CAPS {...} }`. The word is one if the governing class says
    /// so. Where the governor is not known, or does not have it, the name of a class is one too: in such notation, a
    /// class itself can only be a whole actual parameter, a governor before `:`, or come before `.&field`.
    fn is_literal(
        &mut self,
        token: &SyntaxToken,
        target: NameTarget,
        previous: Option<SyntaxKind>,
        next: Option<SyntaxKind>,
    ) -> bool {
        let whole_parameter = matches!(previous, Some(SyntaxKind::LBrace | SyntaxKind::Comma))
            && matches!(next, Some(SyntaxKind::RBrace | SyntaxKind::Comma));
        if !is_all_upper(token.text())
            || whole_parameter
            || matches!(next, Some(SyntaxKind::Dot | SyntaxKind::Colon))
        {
            return false;
        }
        let names_class = matches!(target, NameTarget::Symbol(sym)
            if matches!(self.sem.class_res_of_symbol(sym), ClassRes::Class(_)));
        names_class
            || self
                .scope(token)
                .is_some_and(|scope| scope.literals.contains(token.text()))
    }
}

fn collect_literals(items: &[SynItem], literals: &mut HashSet<String>) {
    for item in items {
        match item {
            SynItem::Literal(text, _) => {
                literals.insert(text.clone());
            }
            SynItem::Group(nested, _) => collect_literals(nested, literals),
            SynItem::Field(..) => {}
        }
    }
}
