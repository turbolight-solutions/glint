//! Semantic analysis of ASN.1 modules: symbol tables, import resolution against the corpus, and the checks that
//! need name resolution.
//!
//! The crate does no I/O. A caller hands over parsed draft modules and a [`glint_corpus::CorpusProvider`] and gets
//! back [`Finding`]s in source coordinates.

mod checks;
mod eval;
mod finding;
mod graph;
pub mod ir;
mod legacy;
mod model;
mod names;
mod notation;
mod occurrences;
mod sem;
mod snippet;
pub mod typemodel;
mod view;

use std::collections::{BTreeMap, HashMap};

pub use eval::{
    Evaluator, OidEval, OidLabel, OidProblem, OidProblemKind, PlaceholderArc, placeholder_arc,
};
pub use finding::{Finding, Loc, SourceId};
pub use graph::{
    Found, LoadedModule, Lookup, Matched, ModuleGraph, ModuleId, Origin, ParsedCorpus, Peeled,
    QualifiedError, ResolvedImport, SourceUnit,
};
pub use legacy::{
    LEGACY_STRING_MODULES, LEGACY_STRING_TYPES, is_legacy_string_module, legacy_string_definition,
    without_legacy_name_errors,
};
pub use model::{
    AssignedId, ExportsModel, ImportClause, ImportedSymbol, ModuleModel, Selection, Symbol,
    SymbolKind, syntax_era,
};
pub use names::{is_registered_anywhere, registered_arc, validate_arcs};
pub use notation::{Notation, NotationUse, notation_uses};
pub use occurrences::{NameOccurrence, NameRole, NameTarget, name_occurrences};
pub use sem::{ClassInfo, ClassRes, Field, FieldKind, Kind, Sem, SymRef};
pub use snippet::{SnippetOptions, is_ignored, reverse_check};

use glint_corpus::CorpusProvider;
use glint_syntax::Parse;

/// Settings that change how a check runs.
#[derive(Debug, Clone)]
pub struct Options {
    /// `Name -> document id` (`rfcNNNN`, `X.509`) or `Name -> dotted OID` (design spec, "Import resolution order",
    /// rule 4).
    pub pins: HashMap<String, String>,
    /// Extra spellings that count as an OID placeholder, besides `TBD`, `TBDn` and `id-TBD` (I141).
    pub placeholders: Vec<String>,
    /// Compare the draft's OIDs with the corpus (W140). Off when the checked module is itself from the corpus.
    pub oid_collisions: bool,
    /// Report `I103` and `I109` notes about how imports were resolved.
    pub resolution_notes: bool,
    /// The document the checked modules are published in, when checking a corpus module: imports prefer modules of
    /// the same document.
    pub home_document: Option<String>,
    /// The edition of [`Self::home_document`] that the checked modules are from, where the document has editions:
    /// within the document, imports prefer modules of the same edition.
    pub home_edition: Option<String>,
    /// Report Glint's own style rules for new text (`W170`, `W171`, `E172`, `W173`); off for published modules.
    pub policy_checks: bool,
    /// Compare the labels and module identifiers of the draft's OIDs with the corpus label table (W142, W143,
    /// W144).
    pub oid_labels: bool,
    /// Also report labels that differ from the corpus's name for the same arc (I145).
    pub oid_synonyms: bool,
    /// The document being checked, which is never evidence about itself in the label table.
    pub own_document: Option<String>,
    /// The Internet-Drafts in the checked document's reference lists: the name without revision
    /// (`draft-ietf-lamps-foo`), and the revision (`03`) where the reference gives one. `None` when the document has no
    /// reference list, or is not a document. An import finding says when the corpus module is from another revision, or
    /// from a draft that is not cited (I109, E101, W100).
    pub cited_drafts: Option<BTreeMap<String, Option<String>>>,
    /// The corpus modules that analyses with a clone of these options have parsed already.
    pub parsed: ParsedCorpus,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            pins: HashMap::new(),
            placeholders: Vec::new(),
            oid_collisions: true,
            resolution_notes: true,
            home_document: None,
            home_edition: None,
            policy_checks: true,
            oid_labels: true,
            oid_synonyms: false,
            own_document: None,
            cited_drafts: None,
            parsed: ParsedCorpus::default(),
        }
    }
}

/// A parsed block of the draft.
pub struct DraftSource {
    pub text: String,
    pub parse: Parse,
}

/// A fragment of the draft: assignments quoted in the text, compared with the modules by [`analyze_with_fragments`].
pub struct FragmentSource {
    pub text: String,
    pub parse: Parse,
}

/// The loaded modules and everything found in the draft's modules.
pub struct Analysis<'c> {
    pub graph: ModuleGraph<'c>,
    /// The draft's own modules.
    pub drafts: Vec<ModuleId>,
    /// The source id of each fragment, in the order given.
    pub fragments: Vec<SourceId>,
    /// The source id of each context source ([`analyze_with_context`]), in the order given.
    pub context: Vec<SourceId>,
    pub findings: Vec<Finding>,
}

/// Loads `sources`, resolves their imports against `corpus` and runs every semantic check on the draft's modules.
pub fn analyze<'c>(
    sources: Vec<DraftSource>,
    corpus: &'c dyn CorpusProvider,
    options: &'c Options,
) -> Analysis<'c> {
    analyze_with_fragments(
        sources,
        Vec::new(),
        &SnippetOptions::default(),
        corpus,
        options,
    )
}

/// Like [`analyze`], and compares the assignments of `fragments` with the module definitions of the same name.
/// Source ids of the fragments follow those of `sources`.
pub fn analyze_with_fragments<'c>(
    sources: Vec<DraftSource>,
    fragments: Vec<FragmentSource>,
    snippets: &SnippetOptions,
    corpus: &'c dyn CorpusProvider,
    options: &'c Options,
) -> Analysis<'c> {
    analyze_with_context(sources, fragments, Vec::new(), snippets, corpus, options)
}

/// Like [`analyze_with_fragments`], with `context`: the modules of other documents checked in the same run, which the
/// draft's imports resolve to as they resolve to the draft's own (by identifier, then by name, before the corpus). They
/// are not checked here; each document is checked with the others as its context. Source ids of the context follow
/// those of the fragments.
pub fn analyze_with_context<'c>(
    sources: Vec<DraftSource>,
    fragments: Vec<FragmentSource>,
    context: Vec<DraftSource>,
    snippets: &SnippetOptions,
    corpus: &'c dyn CorpusProvider,
    options: &'c Options,
) -> Analysis<'c> {
    let mut graph = ModuleGraph::new(corpus, options);
    let mut drafts = Vec::new();
    for source in sources {
        drafts.extend(graph.add_draft(source.text, &source.parse));
    }
    let first_fragment = graph.units.len();
    for fragment in fragments {
        graph.add_draft(fragment.text, &fragment.parse);
    }
    let fragment_ids: Vec<SourceId> = (first_fragment..graph.units.len())
        .filter_map(|i| u32::try_from(i).ok().map(SourceId))
        .collect();
    let first_context = graph.units.len();
    let mut context_modules = Vec::new();
    for source in context {
        context_modules.extend(graph.add_context(source.text, &source.parse));
    }
    let context_ids: Vec<SourceId> = (first_context..graph.units.len())
        .filter_map(|i| u32::try_from(i).ok().map(SourceId))
        .collect();
    graph.resolve_all();
    for name in snippet::names_needing_corpus(&graph, &fragment_ids) {
        graph.load_corpus_defining(&name);
    }
    graph.resolve_all();
    graph.load_builtin();
    let mut findings = Vec::new();
    for &module in &drafts {
        checks::check_module(&graph, module, &mut findings);
        checks::unique_identity(&graph, module, &drafts, &context_modules, &mut findings);
    }
    snippet::check(&graph, &fragment_ids, snippets, &mut findings);
    Analysis {
        graph,
        drafts,
        fragments: fragment_ids,
        context: context_ids,
        findings,
    }
}
