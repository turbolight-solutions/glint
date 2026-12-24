//! Search of the corpus modules for a run of ASN.1 tokens, and for the definitions and uses of a name.
//!
//! [`SearchIndex`] holds the tokens of every module, with the definition each name leads to; it is built once per
//! corpus and does not borrow it. [`search`] answers a query from the index and the module texts.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};

use glint_corpus::{CorpusProvider, ModuleRecord, unique_label};
use glint_diag::LineIndex;
use glint_sema::{
    Kind, ModuleGraph, NameRole, NameTarget, Options, Origin, Sem, SymRef, name_occurrences,
};
use glint_syntax::{SyntaxKind, is_reserved, lex};
use serde::Serialize;
use thiserror::Error;

/// The most spellings a search without a match suggests.
const SUGGESTIONS_MAX: usize = 5;
/// The most ways [`complete_query`] offers to go on with a query.
const COMPLETIONS_MAX: usize = 10;
/// The most keywords a completion has after the word it completes: `SEQUENCE OF OBJECT IDENTIFIER` has three.
const KEYWORDS_AFTER_MAX: usize = 3;

/// The definition a name leads to, by the module that has it: the name itself is the token's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    /// Not a reference, or one to a built-in class.
    None,
    Undetermined,
    Module(u32),
}

#[derive(Debug, Clone, Copy)]
struct IndexedToken {
    start: u32,
    end: u32,
    role: Role,
    target: Target,
}

#[derive(Debug, Default)]
struct IndexedModule {
    tokens: Vec<IndexedToken>,
    /// The kind of each definition, by the number of the token that names it.
    definitions: HashMap<usize, DefinitionKind>,
}

/// The tokens of every module of a corpus. Good for the corpus it was built from only.
#[derive(Debug, Default)]
pub struct SearchIndex {
    modules: Vec<IndexedModule>,
}

/// What a match is where it is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Definition,
    Import,
    Export,
    /// A reference to a definition, or a match that is not a single name.
    Use,
    /// A name that is not a reference: a component, an arc label, a module name, a word of a class's syntax.
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum DefinitionKind {
    Type,
    Class,
    Value,
    ValueSet,
    Object,
    ObjectSet,
    Macro,
    /// What it defines depends on a module that is not available.
    Unknown,
}

impl DefinitionKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Type => "type",
            Self::Class => "class",
            Self::Value => "value",
            Self::ValueSet => "value set",
            Self::Object => "object",
            Self::ObjectSet => "object set",
            Self::Macro => "macro",
            Self::Unknown => "definition",
        }
    }

    fn of(kind: Kind) -> Self {
        match kind {
            Kind::Type => Self::Type,
            Kind::Class => Self::Class,
            Kind::Value => Self::Value,
            Kind::ValueSet => Self::ValueSet,
            Kind::Object => Self::Object,
            Kind::ObjectSet => Self::ObjectSet,
            Kind::Macro => Self::Macro,
            Kind::Unknown => Self::Unknown,
        }
    }
}

/// The module a match is in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FoundModule {
    /// `rfc5912#PKIX-CommonTypes-2009`, with `@<oid>` when the document has another module of the name.
    pub label: String,
    pub document: String,
    pub edition: Option<String>,
    pub name: String,
    pub oid: Option<String>,
    pub draft: bool,
    pub obsoleted_by: Vec<u32>,
}

/// One match, with the lines it is on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Occurrence {
    pub role: Role,
    /// The number of the first matching token in the module, from 0; comments do not count.
    pub token: usize,
    /// 1-based, in the module's text.
    pub line: u32,
    pub column: u32,
    /// The text of the match's lines, before, in and after the match.
    pub before: String,
    pub matched: String,
    pub after: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Definition {
    pub module: FoundModule,
    pub kind: DefinitionKind,
    pub occurrence: Occurrence,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModuleMatches {
    pub module: FoundModule,
    pub occurrences: Vec<Occurrence>,
}

/// Matches by module, with their number.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Matches {
    pub total: usize,
    pub modules: Vec<ModuleMatches>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchResults {
    /// The query's tokens, separated by single spaces.
    pub query: String,
    /// The number of tokens in the query, and so in each match.
    pub tokens: usize,
    /// The label of the module whose definition the results are narrowed to.
    pub narrowed_to: Option<String>,
    /// The definitions of the name that the query is; when narrowed, only the chosen one.
    pub definitions: Vec<Definition>,
    /// The matches that are not definitions; when narrowed, those that lead to the chosen one.
    pub matches: Matches,
    /// When narrowed: the references to the name whose definition is not known.
    pub undetermined: Matches,
    /// When nothing matches: what the corpus has that differs in capitalization only, the most frequent first.
    pub suggestions: Vec<String>,
}

impl SearchResults {
    pub fn is_empty(&self) -> bool {
        self.definitions.is_empty() && self.matches.total == 0 && self.undetermined.total == 0
    }
}

/// How a query that is still being typed can go on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Completions {
    /// Whether the corpus has the query as it is.
    pub found: bool,
    /// Whole queries, the best first: the query itself, then those that start with it, then those that do when
    /// capitalization is ignored, each group by how often the corpus has them.
    pub completions: Vec<String>,
}

/// Why a query cannot be answered.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SearchError {
    #[error("type something to search for, such as WITH SYNTAX or a type name")]
    Empty,
    #[error("the query needs a word: a keyword, a name or a field such as &Type")]
    NoWord,
    #[error("`{0}` is not ASN.1 notation")]
    NotNotation(String),
    #[error("`{0}` is not a single name, so it has no definitions to narrow to")]
    NotAName(String),
    #[error("{module} does not define `{name}`")]
    NotDefined { name: String, module: String },
}

fn role_of(role: NameRole) -> Role {
    match role {
        NameRole::Definition => Role::Definition,
        NameRole::Import => Role::Import,
        NameRole::Export => Role::Export,
        NameRole::Reference => Role::Use,
        NameRole::Other => Role::Other,
    }
}

fn is_word(kind: SyntaxKind) -> bool {
    kind.is_name() || matches!(kind, SyntaxKind::FieldUpper | SyntaxKind::FieldLower)
}

impl SearchIndex {
    /// Reads every module of `corpus` and follows its names to their definitions, as `glint check` does.
    pub fn build(corpus: &dyn CorpusProvider) -> Self {
        let options = Options::default();
        let mut graph = ModuleGraph::new(corpus, &options);
        let ids = graph.load_corpus();
        let sem = Sem::new(&graph);
        let target = |target: NameTarget| match target {
            NameTarget::None | NameTarget::Builtin => Target::None,
            NameTarget::Undetermined => Target::Undetermined,
            NameTarget::Symbol(sym) => record_of(&graph, sym).map_or(Target::None, Target::Module),
        };
        let modules = corpus
            .modules()
            .iter()
            .zip(ids)
            .map(|(record, id)| {
                let names: HashMap<_, _> = id
                    .into_iter()
                    .flat_map(|id| name_occurrences(&sem, id))
                    .map(|name| (name.range, name))
                    .collect();
                let mut module = IndexedModule::default();
                for token in lex(&record.text).0 {
                    if token.kind.is_trivia() {
                        continue;
                    }
                    let (role, target) = match names.get(&token.range) {
                        Some(name) => {
                            if let (NameRole::Definition, NameTarget::Symbol(sym)) =
                                (name.role, name.target)
                            {
                                module
                                    .definitions
                                    .insert(module.tokens.len(), DefinitionKind::of(sem.kind(sym)));
                            }
                            (role_of(name.role), target(name.target))
                        }
                        // A name in text that is not part of a module the parser found.
                        None if id.is_none() && is_word(token.kind) => {
                            (Role::Use, Target::Undetermined)
                        }
                        None => (Role::Use, Target::None),
                    };
                    module.tokens.push(IndexedToken {
                        start: token.range.start().into(),
                        end: token.range.end().into(),
                        role,
                        target,
                    });
                }
                module
            })
            .collect();
        Self { modules }
    }
}

/// The corpus module that has `sym`.
fn record_of(graph: &ModuleGraph<'_>, sym: SymRef) -> Option<u32> {
    match graph.module(sym.module)?.origin {
        Origin::Corpus { record } => u32::try_from(record).ok(),
        Origin::Draft | Origin::Builtin => None,
    }
}

/// The tokens of a query, and whether it is a single name.
fn read_query(query: &str) -> Result<(Vec<&str>, bool), SearchError> {
    let (tokens, _) = lex(query);
    let text = |token: &glint_syntax::Token| query.get(std::ops::Range::from(token.range));
    if let Some(bad) = tokens.iter().find(|t| t.kind == SyntaxKind::Error) {
        return Err(SearchError::NotNotation(
            text(bad).unwrap_or_default().to_owned(),
        ));
    }
    let tokens: Vec<_> = tokens.iter().filter(|t| !t.kind.is_trivia()).collect();
    if tokens.is_empty() {
        return Err(SearchError::Empty);
    }
    if !tokens.iter().any(|t| is_word(t.kind)) {
        return Err(SearchError::NoWord);
    }
    let is_name = matches!(tokens.as_slice(), [token] if token.kind.is_name());
    Ok((tokens.into_iter().filter_map(text).collect(), is_name))
}

/// The number of the first token of every place in `module` where its tokens are `wanted`.
fn runs<'a>(
    module: &'a IndexedModule,
    text: &'a str,
    wanted: &'a [&str],
    same: fn(&str, &str) -> bool,
) -> impl Iterator<Item = usize> + 'a {
    module
        .tokens
        .windows(wanted.len())
        .enumerate()
        .filter(move |(_, window)| {
            window
                .iter()
                .zip(wanted)
                .all(|(token, wanted)| same(token_text(text, token), wanted))
        })
        .map(|(at, _)| at)
}

fn token_text<'a>(text: &'a str, token: &IndexedToken) -> &'a str {
    text.get(token.start as usize..token.end as usize)
        .unwrap_or_default()
}

fn spelled_as(a: &str, b: &str) -> bool {
    a == b
}

fn spelled_like(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// Finds `query` in the modules of `corpus`, which `index` was built from. `definition` is the index in the corpus of
/// the module whose definition of the name to narrow to.
pub fn search(
    index: &SearchIndex,
    corpus: &dyn CorpusProvider,
    query: &str,
    definition: Option<usize>,
) -> Result<SearchResults, SearchError> {
    let (wanted, is_name) = read_query(query)?;
    let normalized = wanted.join(" ");
    if definition.is_some() && !is_name {
        return Err(SearchError::NotAName(normalized));
    }
    let mut modules: Vec<(usize, &ModuleRecord, &IndexedModule)> = corpus
        .modules()
        .iter()
        .zip(&index.modules)
        .enumerate()
        .map(|(number, (record, indexed))| (number, record, indexed))
        .collect();
    // The order of the corpus browser: current documents, then drafts, then obsoleted RFCs.
    modules.sort_by_cached_key(|(_, record, _)| {
        (
            Reverse(record.rank()),
            record.source.document.clone(),
            record.name.clone(),
        )
    });

    let mut results = SearchResults {
        query: normalized,
        tokens: wanted.len(),
        narrowed_to: None,
        definitions: Vec::new(),
        matches: Matches::default(),
        undetermined: Matches::default(),
        suggestions: Vec::new(),
    };
    for (number, record, indexed) in &modules {
        let mut found = Vec::new();
        let mut undetermined = Vec::new();
        let mut at_tokens = runs(indexed, &record.text, &wanted, spelled_as).peekable();
        if at_tokens.peek().is_none() {
            continue;
        }
        let lines = LineIndex::for_document(&record.text);
        for at in at_tokens {
            let Some(token) = indexed.tokens.get(at) else {
                continue;
            };
            let role = if is_name { token.role } else { Role::Use };
            let Some(occurrence) =
                occurrence(indexed, &record.text, &lines, at, wanted.len(), role)
            else {
                continue;
            };
            if role == Role::Definition {
                if definition.is_none_or(|chosen| chosen == *number) {
                    results.definitions.push(Definition {
                        module: found_module(corpus, record),
                        kind: indexed
                            .definitions
                            .get(&at)
                            .copied()
                            .unwrap_or(DefinitionKind::Unknown),
                        occurrence,
                    });
                }
                continue;
            }
            match (definition, token.target) {
                (None, _) => found.push(occurrence),
                (Some(chosen), Target::Module(target)) if target as usize == chosen => {
                    found.push(occurrence);
                }
                (Some(_), Target::Undetermined) => undetermined.push(occurrence),
                (Some(_), Target::Module(_) | Target::None) => {}
            }
        }
        add(&mut results.matches, corpus, record, found);
        add(&mut results.undetermined, corpus, record, undetermined);
    }
    if let Some(chosen) = definition {
        let record = corpus.modules().get(chosen);
        let module = record.map_or_else(String::new, |record| unique_label(corpus, record));
        if results.definitions.is_empty() {
            return Err(SearchError::NotDefined {
                name: results.query,
                module,
            });
        }
        results.narrowed_to = Some(module);
    }
    if results.is_empty() {
        results.suggestions = suggestions(&modules, &wanted);
    }
    Ok(results)
}

/// Completes the last word of `query`, or adds one after a space, with what follows the words before it in the modules
/// of `corpus`, which `index` was built from. A keyword also brings the keywords after it: `WIT` gives `WITH SYNTAX`.
pub fn complete_query(
    index: &SearchIndex,
    corpus: &dyn CorpusProvider,
    query: &str,
) -> Completions {
    let word_start = query
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '&')))
        .map_or(0, |at| {
            at.saturating_add(
                query
                    .get(at..)
                    .and_then(|s| s.chars().next())
                    .map_or(1, char::len_utf8),
            )
        });
    let (head, word) = query.split_at_checked(word_start).unwrap_or((query, ""));
    let (head_tokens, _) = lex(head);
    let can_go_on = if word.is_empty() {
        head.ends_with(char::is_whitespace) && !head.trim().is_empty()
    } else {
        starts_word(word)
    };
    if !can_go_on || head_tokens.iter().any(|t| t.kind == SyntaxKind::Error) {
        return Completions::default();
    }
    let head_ranges: Vec<std::ops::Range<usize>> = head_tokens
        .iter()
        .filter(|t| !t.kind.is_trivia())
        .map(|t| t.range.into())
        .collect();
    let head_words: Vec<&str> = head_ranges
        .iter()
        .filter_map(|range| head.get(range.clone()))
        .collect();

    // How often the corpus has each completion, and how many words that adds to the head.
    let mut counts: HashMap<String, (usize, usize)> = HashMap::new();
    for (record, indexed) in corpus.modules().iter().zip(&index.modules) {
        let text_at = |at: usize| {
            indexed
                .tokens
                .get(at)
                .map(|token| token_text(&record.text, token))
        };
        for (at, token) in indexed.tokens.iter().enumerate().skip(head_words.len()) {
            let first = token_text(&record.text, token);
            if !starts_word(first) || !starts_like(first, word) {
                continue;
            }
            let head_at = at.saturating_sub(head_words.len());
            if !head_words.iter().enumerate().all(|(i, wanted)| {
                text_at(head_at.saturating_add(i)).is_some_and(|text| spelled_like(text, wanted))
            }) {
                continue;
            }
            // The head as it was typed, but with the capitals of the corpus, which leave its length as it is.
            let mut completion = head.to_owned();
            for (i, range) in head_ranges.iter().enumerate() {
                if let Some(text) = text_at(head_at.saturating_add(i)) {
                    completion.replace_range(range.clone(), text);
                }
            }
            completion.push_str(first);
            count(&mut counts, &completion, 1);
            if !is_keyword(first) {
                continue;
            }
            for added in 1..=KEYWORDS_AFTER_MAX {
                let Some(next) = text_at(at.saturating_add(added))
                    .filter(|next| is_keyword(next) && !matches!(*next, "BEGIN" | "END"))
                else {
                    break;
                };
                completion.push(' ');
                completion.push_str(next);
                count(&mut counts, &completion, added.saturating_add(1));
            }
        }
    }

    // `ENCODED` says nothing that `ENCODED BY` does not, when nothing else ever follows it.
    let implied: HashSet<&str> = counts
        .iter()
        .filter(|(_, (_, words))| *words > 1)
        .filter_map(|(longer, (n, _))| {
            let (shorter, _) = longer.rsplit_once(' ')?;
            (counts.get(shorter)?.0 == *n && shorter != query).then_some(shorter)
        })
        .collect();
    let mut completions: Vec<(&String, usize)> = counts
        .iter()
        .filter(|(text, _)| !implied.contains(text.as_str()))
        .map(|(text, (n, _))| (text, *n))
        .collect();
    completions
        .sort_by_key(|(text, n)| (*text != query, !text.starts_with(query), Reverse(*n), *text));
    Completions {
        found: read_query(query).is_ok_and(|(wanted, _)| {
            corpus
                .modules()
                .iter()
                .zip(&index.modules)
                .any(|(record, indexed)| {
                    runs(indexed, &record.text, &wanted, spelled_as)
                        .next()
                        .is_some()
                })
        }),
        completions: completions
            .into_iter()
            .take(COMPLETIONS_MAX)
            .map(|(text, _)| text.clone())
            .collect(),
    }
}

fn count(counts: &mut HashMap<String, (usize, usize)>, completion: &str, words: usize) {
    if let Some((n, _)) = counts.get_mut(completion) {
        *n = n.saturating_add(1);
    } else {
        counts.insert(completion.to_owned(), (1, words));
    }
}

/// Whether `word` is reserved now, or was in X.208 (1988): `ANY DEFINED BY`.
fn is_keyword(word: &str) -> bool {
    is_reserved(word) || matches!(word, "ANY" | "DEFINED")
}

/// Whether `text`, a token or the start of one, is a name, a keyword or a field.
fn starts_word(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphabetic() || c == '&')
}

fn starts_like(text: &str, start: &str) -> bool {
    text.get(..start.len())
        .is_some_and(|s| spelled_like(s, start))
}

fn add(
    matches: &mut Matches,
    corpus: &dyn CorpusProvider,
    record: &ModuleRecord,
    occurrences: Vec<Occurrence>,
) {
    if occurrences.is_empty() {
        return;
    }
    matches.total = matches.total.saturating_add(occurrences.len());
    matches.modules.push(ModuleMatches {
        module: found_module(corpus, record),
        occurrences,
    });
}

fn found_module(corpus: &dyn CorpusProvider, record: &ModuleRecord) -> FoundModule {
    FoundModule {
        label: unique_label(corpus, record),
        document: record.source.document.clone(),
        edition: record.source.edition.clone(),
        name: record.name.clone(),
        oid: record.oid.as_ref().map(ToString::to_string),
        draft: record.source.is_draft(),
        obsoleted_by: record.obsoleted_by.clone(),
    }
}

fn suggestions(modules: &[(usize, &ModuleRecord, &IndexedModule)], wanted: &[&str]) -> Vec<String> {
    let mut spellings: BTreeMap<String, usize> = BTreeMap::new();
    for (_, record, indexed) in modules {
        for at in runs(indexed, &record.text, wanted, spelled_like) {
            let words: Vec<&str> = indexed
                .tokens
                .iter()
                .skip(at)
                .take(wanted.len())
                .map(|token| token_text(&record.text, token))
                .collect();
            let count = spellings.entry(words.join(" ")).or_default();
            *count = count.saturating_add(1);
        }
    }
    let mut spellings: Vec<(String, usize)> = spellings.into_iter().collect();
    spellings.sort_by_key(|(_, count)| Reverse(*count));
    spellings
        .into_iter()
        .take(SUGGESTIONS_MAX)
        .map(|(spelling, _)| spelling)
        .collect()
}

/// The match of `length` tokens at token `at` of `module`, whose text is `text`.
fn occurrence(
    module: &IndexedModule,
    text: &str,
    lines: &LineIndex,
    at: usize,
    length: usize,
    role: Role,
) -> Option<Occurrence> {
    let tokens = module.tokens.get(at..at.checked_add(length)?)?;
    let start = tokens.first()?.start as usize;
    let end = tokens.last()?.end as usize;
    let (line, column) = lines.line_col(start);
    let line_break = ['\n', '\r'];
    let before = text.get(..start)?.rsplit(line_break).next()?;
    let after = text.get(end..)?.split(line_break).next()?;
    Some(Occurrence {
        role,
        token: at,
        line,
        column,
        before: before.to_owned(),
        matched: text.get(start..end)?.to_owned(),
        after: after.to_owned(),
    })
}
