//! Glint for the browser. The page loads the code (this module) and the data (`corpus.json`, `documents.bin`)
//! separately, and every answer is JSON in the shapes of the page's `api.ts`. Nothing here does I/O.

mod closure;
mod complete;
mod oid_complete;
mod search;
mod service;
mod workbench;

pub use closure::{ClosureModuleSpec, ClosureRequest, ClosureResponse};
pub use complete::{Completion, Item, byte_to_utf16, complete, utf16_to_byte};
pub use search::{LocateRequest, LocateResponse, SearchRequest};
pub use service::{
    CheckRequest, DocumentFormat, DocumentRequest, FormatName, GLINT_VERSION, Service, ServiceError,
};
pub use workbench::{
    ArtifactQuery, CodegenRequest, DecodeRequest, InputFormat, ModuleSpec, SchemaSpec, UserDocument,
};

use serde::Serialize;
use wasm_bindgen::prelude::*;

/// Errors cross to JavaScript as JSON `{ "code", "message" }` in the message of an `Error`.
fn js_error(error: &ServiceError) -> JsError {
    JsError::new(&serde_json::to_string(error).unwrap_or_else(|_| error.message.clone()))
}

fn json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned())
}

fn parse<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, JsError> {
    serde_json::from_str(text).map_err(|e| {
        js_error(&ServiceError {
            code: "bad_request",
            message: e.to_string(),
        })
    })
}

#[wasm_bindgen]
pub struct Glint {
    service: Service,
}

#[wasm_bindgen]
impl Glint {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self {
            service: Service::default(),
        }
    }

    /// The version of the code.
    pub fn version() -> String {
        GLINT_VERSION.to_owned()
    }

    /// The data schema the code reads.
    pub fn schema() -> u32 {
        glint_corpus::SCHEMA
    }

    /// Loads `corpus.json`; answers with the corpus summary.
    #[wasm_bindgen(js_name = loadCorpus)]
    pub fn load_corpus(&mut self, bytes: &[u8]) -> Result<String, JsError> {
        self.service
            .load_corpus(bytes)
            .map(|info| json(&info))
            .map_err(|e| js_error(&e))
    }

    /// Loads `documents.bin`, which must be of the corpus's build.
    #[wasm_bindgen(js_name = loadDocuments)]
    pub fn load_documents(&mut self, bytes: Vec<u8>) -> Result<(), JsError> {
        self.service.load_documents(bytes).map_err(|e| js_error(&e))
    }

    #[wasm_bindgen(js_name = hasDocuments)]
    pub fn has_documents(&self) -> bool {
        self.service.has_documents()
    }

    pub fn corpus(&self) -> String {
        json(&self.service.corpus_info())
    }

    /// `request` is `{ content, name?, format?, options? }`.
    pub fn check(&self, request: &str) -> Result<String, JsError> {
        let request: CheckRequest = parse(request)?;
        self.service
            .check(request)
            .map(|r| json(&r))
            .map_err(|e| js_error(&e))
    }

    /// `request` is `{ draft, rev? }` or `{ rfc }`, with `options?`.
    #[wasm_bindgen(js_name = checkDocument)]
    pub fn check_document(&self, request: &str) -> Result<String, JsError> {
        let request: DocumentRequest = parse(request)?;
        self.service
            .check_document(request)
            .map(|r| json(&r))
            .map_err(|e| js_error(&e))
    }

    /// The documents `checkDocument` opens by name: `{ documents: [id] }`.
    pub fn documents(&self) -> String {
        json(&self.service.documents())
    }

    pub fn modules(&self, query: &str, offset: usize, limit: usize) -> String {
        json(&self.service.modules(query, offset, Some(limit)))
    }

    pub fn module(&self, source: &str, name: &str, oid: Option<String>) -> Result<String, JsError> {
        self.service
            .module(source, name, oid.as_deref())
            .map(|r| json(&r))
            .map_err(|e| js_error(&e))
    }

    /// Looks up `dotted`; `names` are the names written for its arcs, with an empty string for a bare number.
    pub fn oid(&self, dotted: &str, names: Vec<String>) -> Result<String, JsError> {
        self.service
            .oid(dotted, &names)
            .map(|r| json(&r))
            .map_err(|e| js_error(&e))
    }

    /// How an OID that is being typed can go on, or the OIDs whose name starts with `text`:
    /// `{ completions: [{ text, label, detail }] }`.
    #[wasm_bindgen(js_name = completeOid)]
    pub fn complete_oid(&self, text: &str) -> String {
        json(&self.service.complete_oid(text))
    }

    /// Finds ASN.1 notation in the corpus modules, and the definitions and uses of a name; `request` is
    /// `{ query, definition?: { source, name, oid? } }`.
    pub fn search(&self, request: &str) -> Result<String, JsError> {
        let request: SearchRequest = parse(request)?;
        self.service
            .search(&request)
            .map(|r| json(&r))
            .map_err(|e| js_error(&e))
    }

    /// How a search that is still being typed can go on: `{ found, completions: [query] }`.
    #[wasm_bindgen(js_name = completeQuery)]
    pub fn complete_query(&self, query: &str) -> String {
        json(&self.service.complete_query(query))
    }

    /// Where tokens of a corpus module are in its document's text; `request` is
    /// `{ source, module, oid?, first, last, format? }`.
    pub fn locate(&self, request: &str) -> Result<String, JsError> {
        let request: LocateRequest = parse(request)?;
        self.service
            .locate(&request)
            .map(|r| json(&r))
            .map_err(|e| js_error(&e))
    }

    /// Loads `artifacts.json`, which must be of the corpus's build; answers with its counts.
    #[wasm_bindgen(js_name = loadArtifacts)]
    pub fn load_artifacts(&mut self, bytes: &[u8]) -> Result<String, JsError> {
        self.service
            .load_artifacts(bytes)
            .map(|info| json(&info))
            .map_err(|e| js_error(&e))
    }

    #[wasm_bindgen(js_name = hasArtifacts)]
    pub fn has_artifacts(&self) -> bool {
        self.service.has_artifacts()
    }

    /// `query` is `{ document?, label?, type?, confidence?, errors? }`.
    pub fn artifacts(&self, query: &str) -> Result<String, JsError> {
        let query: ArtifactQuery = parse(query)?;
        self.service
            .artifacts(&query)
            .map(|r| json(&r))
            .map_err(|e| js_error(&e))
    }

    /// One artifact with its octets and its download text.
    pub fn artifact(&self, id: &str) -> Result<String, JsError> {
        self.service
            .artifact(id)
            .map(|r| json(&r))
            .map_err(|e| js_error(&e))
    }

    /// `request` is `{ module?, document? }`: the types of a corpus module, or of the modules of a document.
    pub fn types(&self, request: &str) -> Result<String, JsError> {
        let request: SchemaSpec = parse(request)?;
        self.service
            .types(&request)
            .map(|r| json(&r))
            .map_err(|e| js_error(&e))
    }

    /// Decodes `bytes` (PEM or base64 text, or DER); `request` is `{ input?, module?, document?, type?, no_schema? }`.
    pub fn decode(&self, request: &str, bytes: &[u8]) -> Result<String, JsError> {
        let request: DecodeRequest = parse(request)?;
        self.service
            .decode(&request, bytes)
            .map(|r| json(&r))
            .map_err(|e| js_error(&e))
    }

    /// The code generators: `{ backends: [{ id, display_name, language, library, library_version }] }`.
    pub fn backends() -> String {
        json(&Service::backends())
    }

    /// The code of a root type; `request` is `{ module?, document?, type, backend }`.
    pub fn codegen(&self, request: &str) -> Result<String, JsError> {
        let request: CodegenRequest = parse(request)?;
        self.service
            .codegen(&request)
            .map(|r| json(&r))
            .map_err(|e| js_error(&e))
    }

    /// The modules of a document and everything they import, as one file for other tools; `request` is
    /// `{ source | document, module?, rename?, renumber?, builtin_strings? }`.
    pub fn closure(&self, request: &str) -> Result<String, JsError> {
        let request: ClosureRequest = parse(request)?;
        self.service
            .closure(&request)
            .map(|r| json(&r))
            .map_err(|e| js_error(&e))
    }

    /// Completions at the UTF-16 `position` of a document; `format` is as in `check`, or detected.
    pub fn complete(
        &self,
        text: &str,
        name: Option<String>,
        format: Option<String>,
        position: usize,
    ) -> String {
        let format = format.and_then(|f| serde_json::from_value(serde_json::Value::String(f)).ok());
        json(&complete(
            &self.service,
            text,
            name.as_deref(),
            format,
            position,
        ))
    }
}

impl Default for Glint {
    fn default() -> Self {
        Self::new()
    }
}
