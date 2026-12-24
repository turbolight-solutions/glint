//! Completion of an OID that is being typed: by number (`1.3.6.1.5.5.7.`), by the names of its arcs
//! (`{ iso(1) ident`), or by the name of a whole OID (`id-ce-k`).

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap};

use glint_corpus::{Corpus, CorpusProvider, Oid};
use serde::Serialize;

use crate::service::Service;

/// The most completions an answer holds.
const COMPLETIONS_MAX: usize = 50;

#[derive(Debug, Serialize)]
pub struct OidCompletions {
    completions: Vec<OidCompletion>,
}

#[derive(Debug, Serialize)]
struct OidCompletion {
    /// The whole text once completed.
    text: String,
    /// What was found: the name of an OID, or the OID or arc as the text has it.
    label: String,
    /// The OID of a name or a named arc; the name of a number. Empty when there is none.
    detail: String,
}

/// The arc being typed.
#[derive(Debug, PartialEq, Eq)]
enum Partial<'t> {
    /// Nothing yet, after a separator.
    Empty,
    Number(&'t str),
    Name(&'t str),
    /// `pkix(` and maybe digits.
    NameAndNumber(&'t str, &'t str),
}

#[derive(Debug, PartialEq, Eq)]
struct Typed<'t> {
    /// The arcs before the one being typed.
    parent: Oid,
    partial: Partial<'t>,
    /// Where the arc being typed starts.
    at: usize,
    /// With dots between the arcs, which leaves no place for names; also a lone number, which can go on that way.
    dotted: bool,
    /// Not dotted, and in braces or with a name for some arc.
    notation: bool,
}

fn take(text: &str, mut wanted: impl FnMut(char) -> bool) -> (&str, &str) {
    let end = text.find(|c| !wanted(c)).unwrap_or(text.len());
    text.split_at_checked(end).unwrap_or((text, ""))
}

fn is_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_')
}

fn is_digit(c: char) -> bool {
    c.is_ascii_digit()
}

/// Reads the arcs of `text` up to the one that ends it; `None` when that is not how an OID starts. As in the page's
/// `parseOid`, the arcs have either dots or whitespace between them, not both.
fn read(text: &str) -> Option<Typed<'_>> {
    let start = text.trim_start();
    let (braced, mut rest) = match start.strip_prefix('{') {
        Some(rest) => (true, rest),
        None => (false, start),
    };
    let mut named = false;
    let mut dots = None;
    let mut arcs = Vec::new();
    loop {
        rest = rest.trim_start();
        let at = text.len().checked_sub(rest.len())?;
        let done = |arcs, partial, named: bool| {
            let dotted = dots.unwrap_or(!braced && !named);
            Some(Typed {
                parent: Oid::new(arcs),
                partial,
                at,
                dotted,
                notation: !dotted && (braced || named),
            })
        };
        if rest.is_empty() {
            return done(arcs, Partial::Empty, named);
        }
        let (digits, after) = take(rest, is_digit);
        if !digits.is_empty() {
            if after.is_empty() {
                return done(arcs, Partial::Number(digits), named);
            }
            arcs.push(digits.parse().ok()?);
            let next = after.trim_start();
            let dot = next.strip_prefix('.');
            let separated = dot.is_some() || next.len() < after.len();
            if !separated || dots.is_some_and(|dots| dots != dot.is_some()) {
                return None;
            }
            dots = Some(dot.is_some());
            rest = dot.unwrap_or(next);
            continue;
        }
        let (name, after) = take(rest, is_name);
        if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
            return None;
        }
        if after.is_empty() {
            return done(arcs, Partial::Name(name), named);
        }
        if dots == Some(true) {
            return None;
        }
        let (digits, after) = take(after.trim_start().strip_prefix('(')?.trim_start(), is_digit);
        if after.is_empty() {
            return done(arcs, Partial::NameAndNumber(name, digits), true);
        }
        arcs.push(digits.parse().ok()?);
        rest = after.trim_start().strip_prefix(')')?;
        named = true;
        dots = Some(false);
    }
}

fn starts_with(name: &str, start: &str) -> bool {
    name.get(..start.len())
        .is_some_and(|s| s.eq_ignore_ascii_case(start))
}

/// The labels documents write for `oid`, then the names modules assign to it, each the most frequent first.
fn names_of(corpus: &Corpus, oid: &Oid) -> (Vec<String>, Vec<String>) {
    let ranked = |mut names: Vec<(&str, usize)>| -> Vec<String> {
        names.sort_by_key(|(name, documents)| (Reverse(*documents), *name));
        names.into_iter().map(|(name, _)| name.to_owned()).collect()
    };
    let labels = corpus
        .oid_labels()
        .labels_of(oid)
        .iter()
        .map(|evidence| (evidence.label.as_str(), evidence.documents.len()))
        .collect();
    let mut assigned: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    for assignment in corpus.assignments_of(oid) {
        assigned
            .entry(&assignment.name)
            .or_default()
            .insert(&assignment.document);
    }
    let assigned = assigned
        .into_iter()
        .map(|(name, documents)| (name, documents.len()))
        .collect();
    (ranked(labels), ranked(assigned))
}

/// The arcs right below `parent` that the corpus has: with a name, with something below them, or of a module.
fn arcs_below(corpus: &Corpus, parent: &Oid) -> BTreeSet<u128> {
    let assigned = corpus.assignments_under(parent).into_iter().map(|a| &a.oid);
    let labelled = corpus.oid_labels().under(parent);
    let modules = corpus.modules().iter().filter_map(|m| m.oid.as_ref());
    assigned
        .chain(labelled)
        .chain(modules)
        .filter(|oid| parent.is_prefix_of(oid))
        .filter_map(|oid| oid.arcs().get(parent.len()).copied())
        .collect()
}

/// An OID to offer.
struct Found {
    oid: Oid,
    /// The arcs from the one being typed on, as the text would have them.
    arcs: String,
    name: Option<String>,
}

/// How many documents write a label or name for `oid`.
fn documents_of(corpus: &Corpus, oid: &Oid) -> usize {
    let labels = corpus.oid_labels().labels_of(oid).iter();
    labels
        .flat_map(|evidence| evidence.documents.iter())
        .chain(corpus.assignments_of(oid).iter().map(|a| &a.document))
        .collect::<BTreeSet<_>>()
        .len()
}

/// The arc being typed, with every number and name it can have, in the order of the numbers.
fn next_arcs(corpus: &Corpus, typed: &Typed<'_>) -> Vec<Found> {
    let matching = |number: u128| {
        let oid = typed.parent.child(number);
        let has = |digits: &str| number.to_string().starts_with(digits);
        let written = |wanted: &dyn Fn(&str) -> bool| {
            let (labels, assigned) = names_of(corpus, &oid);
            labels.into_iter().chain(assigned).find(|n| wanted(n))
        };
        let name = match typed.partial {
            Partial::Number(digits) if !has(digits) => return None,
            Partial::Empty | Partial::Number(_) => None,
            Partial::Name(start) => Some(written(&|n| starts_with(n, start))?),
            Partial::NameAndNumber(_, digits) if !has(digits) => return None,
            Partial::NameAndNumber(name, _) => Some(written(&|n| n.eq_ignore_ascii_case(name))?),
        };
        Some(found(corpus, oid, number, name, typed.notation))
    };
    arcs_below(corpus, &typed.parent)
        .into_iter()
        .filter_map(matching)
        .collect()
}

/// `oid`, whose last arc is `number`, with `name` or else the usual one. In the notation an arc is written with its
/// label, and a module's name for the OID is the next best; beside a number it is the other way round.
fn found(corpus: &Corpus, oid: Oid, number: u128, name: Option<String>, notation: bool) -> Found {
    let name = name.or_else(|| {
        let (labels, assigned) = names_of(corpus, &oid);
        let (first, second) = if notation {
            (labels, assigned)
        } else {
            (assigned, labels)
        };
        first.into_iter().chain(second).next()
    });
    let arcs = match &name {
        Some(name) if notation => format!("{name}({number})"),
        _ => number.to_string(),
    };
    Found { oid, arcs, name }
}

/// The arc being typed, then the OIDs below it, level by level while there is room. A level that does not fit keeps
/// the OIDs that the most documents name.
fn complete_arc(corpus: &Corpus, text: &str, typed: &Typed<'_>) -> Vec<OidCompletion> {
    let head = text.get(..typed.at).unwrap_or_default();
    let separator = if typed.dotted { "." } else { " " };
    let gap = if head.ends_with(')') { " " } else { "" };
    let mut completions = Vec::new();
    let mut level = next_arcs(corpus, typed);
    while !level.is_empty() {
        let room = COMPLETIONS_MAX.saturating_sub(completions.len());
        if level.len() > room {
            level.sort_by_cached_key(|f| Reverse(documents_of(corpus, &f.oid)));
            level.truncate(room);
            level.sort_by(|a, b| a.oid.cmp(&b.oid));
        }
        completions.extend(level.iter().map(|f| {
            let whole = format!("{head}{gap}{}", f.arcs);
            if typed.notation {
                OidCompletion {
                    text: whole,
                    label: f.arcs.clone(),
                    detail: f.oid.to_string(),
                }
            } else {
                OidCompletion {
                    label: whole.clone(),
                    text: whole,
                    detail: f.name.clone().unwrap_or_default(),
                }
            }
        }));
        if completions.len() >= COMPLETIONS_MAX {
            break;
        }
        level = level
            .iter()
            .flat_map(|above| {
                arcs_below(corpus, &above.oid).into_iter().map(|number| {
                    let oid = above.oid.child(number);
                    let below = found(corpus, oid, number, None, typed.notation);
                    Found {
                        arcs: format!("{}{separator}{}", above.arcs, below.arcs),
                        ..below
                    }
                })
            })
            .collect();
    }
    completions
}

/// The OIDs with a name or label that starts with `start`, ignoring case: first those named exactly that, then that in
/// other capitals, then those that start with it as it is written. Each group is by the number of documents that write
/// the name.
fn complete_name(corpus: &Corpus, start: &str) -> Vec<OidCompletion> {
    let mut found: HashMap<(&str, &Oid), BTreeSet<&str>> = HashMap::new();
    let root = Oid::new(Vec::new());
    for assignment in corpus.assignments_under(&root) {
        if starts_with(&assignment.name, start) {
            found
                .entry((&assignment.name, &assignment.oid))
                .or_default()
                .insert(&assignment.document);
        }
    }
    let labels = corpus.oid_labels();
    for oid in labels.under(&root) {
        for evidence in labels.labels_of(oid) {
            if starts_with(&evidence.label, start) {
                found
                    .entry((&evidence.label, oid))
                    .or_default()
                    .extend(evidence.documents.iter().map(String::as_str));
            }
        }
    }
    let mut found: Vec<_> = found
        .into_iter()
        .map(|((name, oid), documents)| (name, oid, documents.len()))
        .collect();
    found.sort_by_key(|(name, oid, documents)| {
        (
            *name != start,
            !name.eq_ignore_ascii_case(start),
            !name.starts_with(start),
            Reverse(*documents),
            *name,
            *oid,
        )
    });
    found
        .into_iter()
        .take(COMPLETIONS_MAX)
        .map(|(name, oid, _)| OidCompletion {
            text: oid.to_string(),
            label: name.to_owned(),
            detail: oid.to_string(),
        })
        .collect()
}

impl Service {
    /// How an OID that is being typed can go on, or the OIDs whose name starts with `text`.
    pub fn complete_oid(&self, text: &str) -> OidCompletions {
        let corpus = self.corpus();
        let completions = match read(text) {
            None => Vec::new(),
            Some(typed) => match typed.partial {
                Partial::Name(start) if !typed.notation && typed.parent.is_empty() => {
                    complete_name(corpus, start)
                }
                Partial::Empty if !typed.notation && typed.parent.is_empty() => Vec::new(),
                _ => complete_arc(corpus, text, &typed),
            },
        };
        OidCompletions { completions }
    }
}
