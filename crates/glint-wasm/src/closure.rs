//! The export of a document's modules with everything they import, as one file for other ASN.1 tools: what `glint
//! closure` writes to `combined.asn`, and what the page tells about it.

use glint_check::{
    ArcFill, BuiltinDefinition, BuiltinImport, ClosureInput, ClosureOptions, ModuleRename, Problem,
    Rename, Role, Warning, closure, combined_file,
};
use glint_corpus::{CorpusProvider, Oid};
use glint_sema::{Evaluator, ModuleModel, is_ignored};
use glint_syntax::{ParseOptions, ast, parse_source_with};
use serde::{Deserialize, Serialize};

use crate::service::{Result, Service, ServiceError, parse_oid, source_matches};
use crate::workbench::UserDocument;

/// A module of the exported document.
#[derive(Debug, Clone, Deserialize)]
pub struct ClosureModuleSpec {
    pub name: String,
    /// Needed when the document has several modules of the name, except for the one that has no OID.
    #[serde(default)]
    pub oid: Option<String>,
}

/// `{ source | document, module?, rename?, renumber?, builtin_strings? }`: a corpus document by its id, or the text in
/// the checker, and optionally one of its modules. An import that nothing answers never stops an export: the answer
/// says that the file is incomplete.
#[derive(Debug, Clone, Deserialize)]
pub struct ClosureRequest {
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub document: Option<UserDocument>,
    #[serde(default)]
    pub module: Option<ClosureModuleSpec>,
    #[serde(default)]
    pub rename: bool,
    #[serde(default)]
    pub renumber: bool,
    #[serde(default)]
    pub builtin_strings: bool,
}

#[derive(Serialize)]
pub struct ExportedModule {
    name: String,
    role: Role,
    source: String,
}

#[derive(Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum ClosureResponse {
    File {
        /// The file, with the header that tells what is in it.
        text: String,
        /// Dependencies first, as in the file.
        modules: Vec<ExportedModule>,
        module_renames: Vec<ModuleRename>,
        renames: Vec<Rename>,
        arcs: Vec<ArcFill>,
        builtin_definitions: Vec<BuiltinDefinition>,
        builtin_imports: Vec<BuiltinImport>,
        cycles: Vec<Vec<String>>,
        /// What a compiler may reject. With one of kind `missing`, the file is incomplete.
        warnings: Vec<Warning>,
    },
    /// Why there is no file.
    Problems { problems: Vec<Problem> },
}

/// A module definition of a text.
struct TextModule {
    name: String,
    oid: Option<Oid>,
    text: String,
}

/// The modules of a block of a document, none when it says `-- glint: ignore`: those that `check` lists.
fn modules_of(text: &str) -> Vec<TextModule> {
    let parse = parse_source_with(text, ParseOptions::corpus());
    if is_ignored(&parse.syntax()) {
        return Vec::new();
    }
    let Some(file) = ast::SourceFile::cast(parse.syntax()) else {
        return Vec::new();
    };
    file.modules()
        .filter_map(|module| {
            let model = ModuleModel::build(&module)?;
            let range = usize::from(model.range.start())..usize::from(model.range.end());
            Some(TextModule {
                text: text.get(range)?.to_owned(),
                oid: model.oid_group.as_ref().and_then(Evaluator::literal_oid),
                name: model.name,
            })
        })
        .collect()
}

/// The index of the module of `modules` that `wanted` names.
fn module_position(modules: &[TextModule], wanted: &ClosureModuleSpec) -> Result<usize> {
    let oid = wanted.oid.as_deref().map(parse_oid).transpose()?;
    let named: Vec<(usize, &TextModule)> = modules
        .iter()
        .enumerate()
        .filter(|(_, module)| module.name == wanted.name)
        .collect();
    // Without an OID, the only module of the name is meant, whatever its OID.
    let matching: Vec<usize> = named
        .iter()
        .filter(|(_, module)| module.oid == oid || (oid.is_none() && named.len() == 1))
        .map(|(index, _)| *index)
        .collect();
    match matching.as_slice() {
        [index] => Ok(*index),
        [] if named.is_empty() || oid.is_some() => Err(ServiceError::not_found(format!(
            "the document has no such module `{}`",
            wanted.name
        ))),
        _ => Err(ServiceError::bad_request(format!(
            "the document has several modules named `{}`; their OIDs must tell them apart",
            wanted.name
        ))),
    }
}

/// `mine.asn#Name`, with the OID when the document has several modules of the name, as corpus modules are labelled.
fn label(document: &str, module: &TextModule, modules: &[TextModule]) -> String {
    let twins = modules.iter().filter(|m| m.name == module.name).count() > 1;
    match &module.oid {
        Some(oid) if twins => format!("{document}#{}@{oid}", module.name),
        _ => format!("{document}#{}", module.name),
    }
}

/// The modules of the checker's document: all of them to export, or the one `wanted` with the others as its context.
fn text_inputs(
    document: &UserDocument,
    wanted: Option<&ClosureModuleSpec>,
) -> Result<Vec<ClosureInput>> {
    let modules: Vec<TextModule> = document
        .module_texts()
        .iter()
        .flat_map(|text| modules_of(text))
        .collect();
    if modules.is_empty() {
        return Err(ServiceError::new(
            "no_modules",
            "the document has no ASN.1 module to export",
        ));
    }
    let position = wanted
        .map(|wanted| module_position(&modules, wanted))
        .transpose()?;
    let name = document.name.as_deref().unwrap_or("document");
    Ok(modules
        .iter()
        .enumerate()
        .map(|(index, module)| {
            let label = label(name, module, &modules);
            let text = module.text.clone();
            if position.is_none_or(|position| position == index) {
                ClosureInput::Text { label, text }
            } else {
                ClosureInput::Context { label, text }
            }
        })
        .collect())
}

impl Service {
    fn corpus_inputs(
        &self,
        source: &str,
        wanted: Option<&ClosureModuleSpec>,
    ) -> Result<Vec<ClosureInput>> {
        if let Some(wanted) = wanted {
            let record = self.module_index(source, &wanted.name, wanted.oid.as_deref())?;
            return Ok(vec![ClosureInput::Corpus { record }]);
        }
        let inputs: Vec<ClosureInput> = self
            .corpus()
            .modules()
            .iter()
            .enumerate()
            .filter(|(_, module)| source_matches(module, source))
            .map(|(record, _)| ClosureInput::Corpus { record })
            .collect();
        if inputs.is_empty() {
            return Err(ServiceError::not_found(format!(
                "the corpus has no module of `{source}`"
            )));
        }
        Ok(inputs)
    }

    /// The modules of a document, or one of them, and everything they import, as one file.
    pub fn closure(&self, request: &ClosureRequest) -> Result<ClosureResponse> {
        // Without the corpus every import would be reported as a module that Glint lacks.
        if self.corpus().modules().is_empty() {
            return Err(ServiceError::new(
                "corpus_unavailable",
                "the corpus data is not loaded, so imports cannot be found",
            ));
        }
        let wanted = request.module.as_ref();
        let inputs = match (&request.source, &request.document) {
            (Some(source), None) => self.corpus_inputs(source, wanted)?,
            (None, Some(document)) => text_inputs(document, wanted)?,
            _ => {
                return Err(ServiceError::bad_request(
                    "give exactly one of `source` and `document`",
                ));
            }
        };
        let options = ClosureOptions {
            rename: request.rename,
            renumber: request.renumber,
            builtin_strings: request.builtin_strings,
            allow_missing: true,
        };
        let result = match closure(&inputs, self.corpus(), &[], options) {
            Ok(result) => result,
            Err(problems) => return Ok(ClosureResponse::Problems { problems }),
        };
        Ok(ClosureResponse::File {
            text: combined_file(&result, &self.corpus().info().build),
            modules: result
                .modules
                .into_iter()
                .map(|module| ExportedModule {
                    name: module.name,
                    role: module.role,
                    source: module.source,
                })
                .collect(),
            module_renames: result.module_renames,
            renames: result.renames,
            arcs: result.arcs,
            builtin_definitions: result.builtin_definitions,
            builtin_imports: result.builtin_imports,
            cycles: result.cycles,
            warnings: result.warnings,
        })
    }
}
