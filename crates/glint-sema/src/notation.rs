//! Which Recommendations define the notation a module is written in: X.680 for every module, and X.681, X.682 and
//! X.683 for the constructs each of them adds.

use glint_syntax::{SyntaxKind, SyntaxNode, TextRange};

use crate::finding::Loc;
use crate::graph::{ModuleGraph, ModuleId};
use crate::sem::{Kind, Sem, SymRef};
use crate::view::{child, first_name, tokens, trimmed_range};

/// The Recommendation that defines a construct.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Notation {
    /// X.680.
    Basic,
    /// X.681.
    InformationObjects,
    /// X.682.
    Constraints,
    /// X.683.
    Parameterization,
}

/// A construct of a module, and the Recommendation that defines it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotationUse {
    pub notation: Notation,
    pub loc: Loc,
    /// The construct, as the subject of a sentence: ``the information object class `ALGORITHM` ``.
    pub construct: String,
}

/// The first use in `module` of each Recommendation it needs. Constructs that only a definition from an unavailable
/// module would identify, and what the parser keeps as tokens (the settings of an object, an actual parameter), are not
/// counted.
pub fn notation_uses(graph: &ModuleGraph<'_>, module: ModuleId) -> Vec<NotationUse> {
    let Some(loaded) = graph.module(module) else {
        return Vec::new();
    };
    let mut uses = vec![(
        Notation::Basic,
        loaded.model.name_range,
        format!("the notation of module `{}`", loaded.model.name),
    )];
    let sem = Sem::new(graph);
    for (index, symbol) in loaded.model.symbols.iter().enumerate() {
        // X.681 9.1, 11.1, 12.1
        let construct = match sem.kind(SymRef { module, index }) {
            Kind::Class => Some("information object class"),
            Kind::Object => Some("information object"),
            Kind::ObjectSet => Some("information object set"),
            _ => None,
        };
        if let Some(construct) = construct {
            uses.push((
                Notation::InformationObjects,
                symbol.name_range,
                format!("the {construct} `{}`", symbol.name),
            ));
        }
    }
    for node in loaded.node.syntax().descendants() {
        if let Some((notation, construct)) = construct_of(&node) {
            uses.push((notation, trimmed_range(&node), construct));
        }
    }
    first_of_each(uses)
        .into_iter()
        .map(|(notation, range, construct)| NotationUse {
            notation,
            loc: Loc {
                source: loaded.source,
                range,
            },
            construct,
        })
        .collect()
}

fn first_of_each(
    uses: Vec<(Notation, TextRange, String)>,
) -> impl IntoIterator<Item = (Notation, TextRange, String)> {
    [
        Notation::Basic,
        Notation::InformationObjects,
        Notation::Constraints,
        Notation::Parameterization,
    ]
    .into_iter()
    .filter_map(move |notation| {
        uses.iter()
            .filter(|(used, _, _)| *used == notation)
            .min_by_key(|(_, range, _)| range.start())
            .cloned()
    })
}

fn construct_of(node: &SyntaxNode) -> Option<(Notation, String)> {
    let (notation, construct) = match node.kind() {
        // X.681 14.1
        SyntaxKind::ObjectClassFieldType => (
            Notation::InformationObjects,
            format!("the object class field type `{}`", compact(node)),
        ),
        // X.681 15.1
        SyntaxKind::TypeFromObject => (
            Notation::InformationObjects,
            format!("the type from an information object `{}`", compact(node)),
        ),
        // X.681 Annex C
        SyntaxKind::InstanceOfType => (
            Notation::InformationObjects,
            "the `INSTANCE OF` type".to_owned(),
        ),
        // X.682 10
        SyntaxKind::TableConstraint if is_table_constraint(node) => {
            (Notation::Constraints, "the table constraint".to_owned())
        }
        // X.682 11
        SyntaxKind::ContentsConstraint => {
            (Notation::Constraints, "the contents constraint".to_owned())
        }
        // X.682 9
        SyntaxKind::UserDefinedConstraint => (
            Notation::Constraints,
            "the user-defined constraint".to_owned(),
        ),
        // X.683 8.1
        SyntaxKind::ParameterList => {
            let name = node.parent().as_ref().and_then(first_name)?;
            (
                Notation::Parameterization,
                format!("the parameterized assignment of `{}`", name.text()),
            )
        }
        // X.683 9.2
        SyntaxKind::ActualParameterList => {
            let name = node.parent().as_ref().and_then(first_name)?;
            (
                Notation::Parameterization,
                format!("the parameterized reference `{}{{}}`", name.text()),
            )
        }
        _ => return None,
    };
    Some((notation, construct))
}

/// Whether `({...})` names an object set (X.682 10.3), rather than being a single-value constraint with a braced value
/// (X.681 14.3): it has a component relation, or its content starts as an `objectsetreference` does.
fn is_table_constraint(node: &SyntaxNode) -> bool {
    let relations = node
        .children()
        .filter(|c| c.kind() == SyntaxKind::BraceGroup)
        .count();
    relations > 1
        || child(node, SyntaxKind::BraceGroup)
            .and_then(|set| tokens(&set).into_iter().nth(1))
            .is_some_and(|token| token.kind() == SyntaxKind::UpperName)
}

fn compact(node: &SyntaxNode) -> String {
    node.descendants_with_tokens()
        .filter_map(|element| element.into_token())
        .filter(|token| !token.kind().is_trivia())
        .map(|token| token.text().to_owned())
        .collect()
}
