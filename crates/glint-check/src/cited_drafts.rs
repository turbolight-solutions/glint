//! The Internet-Drafts in a document's reference lists, and the revisions it cites.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use glint_corpus::split_draft;
use glint_extract::ReferenceText;
use regex::Regex;

struct Patterns {
    /// A line of a text document broken after a hyphen, as in `draft-ietf-lamps-` / `foo-03`.
    broken_line: Regex,
    /// `draft-ietf-lamps-foo-03`; `I-D.ietf-lamps-foo` or `I-D.draft-ietf-lamps-foo-03`, in an anchor or in the name of
    /// an included file; mmark's `I-D.ietf-lamps-foo#03`.
    draft: Regex,
}

static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    Some(Patterns {
        broken_line: Regex::new(r"-[ \t]*\r?\n\s*").ok()?,
        draft: Regex::new(
            r"(?i)\b(?:I-D\.(?:draft-)?|draft-)(?<name>[a-z0-9]+(?:-[a-z0-9]+)*)(?:#(?<revision>\d{2})\b)?",
        )
        .ok()?,
    })
});

/// The drafts that `references` name: the name without revision, and the latest revision given for it, if any. `None`
/// when there is no reference list, which is not the same as a list without drafts.
pub(crate) fn cited_drafts(
    text: &str,
    references: &[ReferenceText],
) -> Option<BTreeMap<String, Option<String>>> {
    if references.is_empty() {
        return None;
    }
    let patterns = PATTERNS.as_ref()?;
    // A page break splits an entry into two ranges, maybe inside a name, so the ranges are read as one text.
    let listed: String = references
        .iter()
        .filter_map(|list| text.get(list.range.clone()))
        .collect();
    let listed = patterns.broken_line.replace_all(&listed, "-");
    let mut cited: BTreeMap<String, Option<String>> = BTreeMap::new();
    for found in patterns.draft.captures_iter(&listed) {
        let Some(name) = found.name("name") else {
            continue;
        };
        let document = format!("draft-{}", name.as_str().to_ascii_lowercase());
        let (name, revision) = match split_draft(&document) {
            Some((name, revision)) => (name, Some(revision)),
            None => (
                document.as_str(),
                found.name("revision").map(|revision| revision.as_str()),
            ),
        };
        let latest = cited.entry(name.to_owned()).or_default();
        if revision > latest.as_deref() {
            *latest = revision.map(str::to_owned);
        }
    }
    Some(cited)
}
