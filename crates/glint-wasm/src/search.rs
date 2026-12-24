//! Search of the corpus modules, and the way from a match to its place in the document.

use std::ops::Range;

use glint_check::{Completions, SearchError, SearchResults, complete_query, search};
use glint_corpus::{CorpusProvider, ModuleRecord};
use glint_extract::{BlockKind, module_slices};
use glint_syntax::lex;
use serde::{Deserialize, Serialize};

use crate::service::{DocumentFormat, Result, Service, ServiceError, extract_stored};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchRequest {
    query: String,
    /// The module whose definition of the name to narrow to.
    #[serde(default)]
    definition: Option<DefinitionRef>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DefinitionRef {
    source: String,
    name: String,
    #[serde(default)]
    oid: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocateRequest {
    source: String,
    module: String,
    #[serde(default)]
    oid: Option<String>,
    /// The numbers of the first and last token in the module, as search results count them.
    first: usize,
    last: usize,
    /// `xml` for the RFCXML of a document that is stored as its text.
    #[serde(default)]
    format: Option<DocumentFormat>,
}

#[derive(Debug, Serialize)]
pub struct LocateResponse {
    /// Byte offsets in the text the document opens as, with its line ends as the editor has them (LF); null when that
    /// text differs from the module's.
    span: Option<Span>,
}

#[derive(Debug, Serialize)]
struct Span {
    start: usize,
    end: usize,
}

impl From<SearchError> for ServiceError {
    fn from(error: SearchError) -> Self {
        match error {
            SearchError::NotDefined { .. } => Self::not_found(error.to_string()),
            _ => Self::bad_request(error.to_string()),
        }
    }
}

impl Service {
    pub fn search(&self, request: &SearchRequest) -> Result<SearchResults> {
        if self.corpus().modules().is_empty() {
            return Err(ServiceError::new(
                "corpus_unavailable",
                "The corpus data could not be loaded, so there is nothing to search.",
            ));
        }
        let definition = request
            .definition
            .as_ref()
            .map(|d| self.module_index(&d.source, &d.name, d.oid.as_deref()))
            .transpose()?;
        Ok(search(
            self.search_index(),
            self.corpus(),
            &request.query,
            definition,
        )?)
    }

    /// How `query`, which is still being typed, can go on. Without a corpus there is nothing to offer.
    pub fn complete_query(&self, query: &str) -> Completions {
        complete_query(self.search_index(), self.corpus(), query)
    }

    /// Finds tokens of a corpus module in the text that its document opens as. The module may have been extracted from
    /// another form of the document (RFCXML, where the text has page breaks and indentation) or be corrected by an
    /// override, so the two are compared by their tokens, up to the last one wanted. Of two modules with one name, it is
    /// in the one that agrees for longer.
    pub fn locate(&self, request: &LocateRequest) -> Result<LocateResponse> {
        let index = self.module_index(&request.source, &request.module, request.oid.as_deref())?;
        let span = self
            .corpus()
            .modules()
            .get(index)
            .and_then(|record| self.span_of(record, request))
            .map(|range| Span {
                start: range.start,
                end: range.end,
            });
        Ok(LocateResponse { span })
    }

    fn span_of(&self, record: &ModuleRecord, request: &LocateRequest) -> Option<Range<usize>> {
        let in_module = tokens(&record.text);
        let wanted = in_module.get(..=request.last)?;
        let from = wanted.get(request.first)?;
        let to = wanted.last()?;
        let id = &record.source.document;
        let stored = self
            .documents_bin()
            .and_then(|documents| Some((documents, documents.get(id)?)));
        // A module of another standards body opens as its corpus text.
        let Some((documents, (text, format))) = stored else {
            let has_text = self
                .corpus()
                .documents()
                .iter()
                .any(|d| d.id == *id && d.text_format.is_some());
            return (!has_text).then(|| with_lf(&record.text, from.start..to.end));
        };
        let xml = documents
            .xml(id)
            .filter(|_| matches!(request.format, Some(DocumentFormat::Xml)));
        let (text, format, blocks) = match xml {
            Some(xml) => (xml, "xml", None),
            None => {
                let entry = documents.entry(id);
                (text, format, entry.and_then(|e| e.blocks.as_deref()))
            }
        };
        extract_stored(text, format, blocks)
            .blocks
            .iter()
            .filter(|block| block.kind != BlockKind::Fragment)
            .flat_map(|block| {
                module_slices(block)
                    .into_iter()
                    .map(move |slice| (block, slice))
            })
            .filter(|(_, slice)| slice.name.as_deref() == Some(record.name.as_str()))
            .filter_map(|(block, slice)| {
                let body = block.text.get(slice.range.clone())?;
                let in_document = tokens(body);
                let agreeing = in_document
                    .iter()
                    .zip(&in_module)
                    .take_while(|(a, b)| body.get((*a).clone()) == record.text.get((*b).clone()))
                    .count();
                if agreeing <= request.last {
                    return None;
                }
                let start = in_document.get(request.first)?.start;
                let end = in_document.get(request.last)?.end;
                let range = block.original_range(
                    slice.range.start.checked_add(start)?..slice.range.start.checked_add(end)?,
                )?;
                Some((agreeing, range))
            })
            .reduce(|best, next| if next.0 > best.0 { next } else { best })
            .map(|(_, range)| with_lf(text, range))
    }
}

/// `range` of `text` once each CR LF in it is one LF.
fn with_lf(text: &str, range: Range<usize>) -> Range<usize> {
    let shifted = |at: usize| {
        let pairs = text.get(..at).map_or(0, |t| t.matches("\r\n").count());
        at.saturating_sub(pairs)
    };
    shifted(range.start)..shifted(range.end)
}

/// The ranges of the tokens of `text` that are not comments or white space.
fn tokens(text: &str) -> Vec<Range<usize>> {
    lex(text)
        .0
        .into_iter()
        .filter(|token| !token.kind.is_trivia())
        .map(|token| token.range.into())
        .collect()
}
