//! The check pipeline: extract blocks from a document, parse them, run the semantic checks and map every finding
//! back to document coordinates.

pub mod artifacts;
mod cited_drafts;
mod closure;
mod closure_text;
mod config;
mod decode;
mod pipeline;
mod search;
mod source;
mod specifications;

pub use closure::{
    ArcFill, ArcOrigin, BuiltinDefinition, BuiltinImport, Closure, ClosureInput, ClosureModule,
    ClosureOptions, FIRST_AUTO_ARC, MissingImport, ModuleRename, OidKey, Problem, Rename, Role,
    Warning, closure, written_sites,
};
pub use closure_text::{REPORT_MISSING, combined_file};
pub use config::{Config, ConfigError, ExamplesConfig, SeveritySetting};
pub use decode::{
    CorpusOracle, find_corpus_module, lower_corpus_root, lower_corpus_type, lower_user_type,
};
pub use pipeline::{
    BlockSummary, CheckOptions, ImportSummary, ModuleSummary, OtherDocument, Report,
    check_document, check_extraction, document_id,
};
pub use search::{
    Completions, Definition, DefinitionKind, FoundModule, Matches, ModuleMatches, Occurrence,
    Role as SearchRole, SearchError, SearchIndex, SearchResults, complete_query, search,
};
pub use source::{
    DocumentRef, RefError, draft_urls, latest_revision_url, revision_from_datatracker, rfc_urls,
    split_revision, valid_draft_name, valid_rev,
};
