use std::io::Write;

use ariadne::{Color, Config, IndexType, Label as AriadneLabel, Report, ReportKind};
use serde::Serialize;

use crate::{Diagnostic, FileId, ImportedErrata, LineIndex, Severity};

const JSON_SCHEMA_VERSION: u32 = 2;

/// The files that diagnostics refer to, by [`FileId`].
#[derive(Debug, Default)]
pub struct Files {
    entries: Vec<(String, String, LineIndex)>,
}

impl Files {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an ASN.1 file and returns its id together with a line index for building labels.
    pub fn add(&mut self, name: impl Into<String>, text: impl Into<String>) -> (FileId, LineIndex) {
        self.add_with(name.into(), text.into(), LineIndex::new)
    }

    /// Adds a draft or RFC, whose lines are counted as editors count them (form feeds do not end a line).
    pub fn add_document(
        &mut self,
        name: impl Into<String>,
        text: impl Into<String>,
    ) -> (FileId, LineIndex) {
        self.add_with(name.into(), text.into(), LineIndex::for_document)
    }

    fn add_with(
        &mut self,
        name: String,
        text: String,
        index: fn(&str) -> LineIndex,
    ) -> (FileId, LineIndex) {
        let index = index(&text);
        let id = FileId(u32::try_from(self.entries.len()).unwrap_or(u32::MAX));
        self.entries.push((name, text, index.clone()));
        (id, index)
    }

    /// Every file with its id, in the order added.
    pub fn iter(&self) -> impl Iterator<Item = (FileId, &str)> {
        self.entries
            .iter()
            .enumerate()
            .map(|(i, (name, _, _))| (FileId(u32::try_from(i).unwrap_or(u32::MAX)), name.as_str()))
    }

    pub fn name(&self, id: FileId) -> &str {
        self.entry(id)
            .map_or("<unknown>", |(name, _, _)| name.as_str())
    }

    /// The line index of a file, with the line rules it was added under.
    pub fn line_index(&self, id: FileId) -> Option<&LineIndex> {
        self.entry(id).map(|(_, _, index)| index)
    }

    fn entry(&self, id: FileId) -> Option<&(String, String, LineIndex)> {
        self.entries.get(usize::try_from(id.0).ok()?)
    }
}

fn report_kind(severity: Severity) -> ReportKind<'static> {
    match severity {
        Severity::Error => ReportKind::Error,
        Severity::Warning => ReportKind::Warning,
        Severity::Info => ReportKind::Advice,
    }
}

fn severity_color(severity: Severity) -> Color {
    match severity {
        Severity::Error => Color::Red,
        Severity::Warning => Color::Yellow,
        Severity::Info => Color::Cyan,
    }
}

/// Renders diagnostics with source excerpts, in the human format.
pub fn render_human(diagnostics: &[Diagnostic], files: &Files, color: bool) -> String {
    let mut out = Vec::new();
    for diagnostic in diagnostics {
        let _ = write_human(&mut out, diagnostic, files, color);
    }
    String::from_utf8_lossy(&out).into_owned()
}

type Span = (String, std::ops::Range<usize>);

fn write_human(
    out: &mut Vec<u8>,
    diagnostic: &Diagnostic,
    files: &Files,
    color: bool,
) -> std::io::Result<()> {
    let primary_name = files.name(diagnostic.primary.file).to_owned();
    let span: Span = (primary_name, diagnostic.primary.span.clone());
    let mut builder = Report::<Span>::build(report_kind(diagnostic.severity), span.clone())
        .with_code(diagnostic.code)
        .with_message(&diagnostic.message)
        .with_config(
            Config::default()
                .with_color(color)
                .with_index_type(IndexType::Byte),
        );

    let mut primary_label = AriadneLabel::new(span).with_color(severity_color(diagnostic.severity));
    primary_label =
        primary_label.with_message(diagnostic.primary.text.as_deref().unwrap_or("here"));
    builder = builder.with_label(primary_label);

    for secondary in &diagnostic.secondary {
        let span: Span = (
            files.name(secondary.file).to_owned(),
            secondary.span.clone(),
        );
        let mut label = AriadneLabel::new(span).with_color(Color::Blue);
        if let Some(text) = &secondary.text {
            label = label.with_message(text);
        }
        builder = builder.with_label(label);
    }
    for note in &diagnostic.notes {
        builder = builder.with_note(note);
    }
    if let Some(help) = &diagnostic.help {
        builder = builder.with_help(help);
    }

    let mut cache = ariadne::sources(
        files
            .entries
            .iter()
            .map(|(name, text, _)| (name.clone(), text.clone())),
    );
    let report = builder.finish();
    if report.write(&mut cache, &mut *out).is_err() {
        let _ = writeln!(out, "{}: {}", diagnostic.code, diagnostic.message);
    }
    Ok(())
}

#[derive(Serialize)]
struct JsonReport<'a> {
    schema_version: u32,
    glint_version: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    data_build: Option<&'a str>,
    /// The name of each file, indexed by the `file` of a label: the document, then the corpus modules and other
    /// documents that labels point into (`rfc5280#PKIX1Explicit88`).
    files: Vec<&'a str>,
    diagnostics: &'a [Diagnostic],
    /// The corpus modules the document imports whose text errata or a `correction` override changed. Not findings.
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    imported_errata: &'a [ImportedErrata],
}

/// The code and data that produced a result; every rendering names both.
#[derive(Debug, Clone, Copy)]
pub struct Versions<'a> {
    /// The version of Glint.
    pub glint: &'a str,
    /// The build id of the corpus data, when the result used it.
    pub data: Option<&'a str>,
}

impl Versions<'_> {
    /// `glint 0.1.0, data 2026-11-05.0123abcd`.
    pub fn line(&self) -> String {
        match self.data {
            Some(data) => format!("glint {}, data {data}", self.glint),
            None => format!("glint {}", self.glint),
        }
    }
}

/// Renders diagnostics as JSON with `schema_version`, `glint_version` and `data_build` fields, and the errata of the
/// imported modules, when there are any, as `imported_errata`.
pub fn render_json(
    diagnostics: &[Diagnostic],
    files: &Files,
    imported_errata: &[ImportedErrata],
    versions: Versions<'_>,
) -> String {
    let report = JsonReport {
        schema_version: JSON_SCHEMA_VERSION,
        glint_version: versions.glint,
        data_build: versions.data,
        files: files.iter().map(|(_, name)| name).collect(),
        diagnostics,
        imported_errata,
    };
    serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_owned())
}

/// The errata of the modules a document imports, for a terminal: a heading and one line per module, or nothing.
///
/// ```text
/// imported modules corrected by errata:
///   rfc5912#PKIX1Explicit-2009: erratum 4244 (https://www.rfc-editor.org/errata/rfc5912)
/// ```
pub fn render_imported_errata(imported_errata: &[ImportedErrata]) -> String {
    if imported_errata.is_empty() {
        return String::new();
    }
    let mut out = String::from("imported modules corrected by errata:\n");
    for imported in imported_errata {
        let mut parts = Vec::new();
        if !imported.errata.is_empty() {
            let ids: Vec<String> = imported.errata.iter().map(u32::to_string).collect();
            let noun = if ids.len() == 1 { "erratum" } else { "errata" };
            parts.push(format!("{noun} {}", ids.join(", ")));
        }
        if let Some(cited) = &imported.correction {
            parts.push(if cited.is_empty() {
                "correction override".to_owned()
            } else {
                format!("correction override (errata {})", cited.join(", "))
            });
        }
        let link = imported
            .document
            .strip_prefix("rfc")
            .filter(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
            .map(|number| format!(" (https://www.rfc-editor.org/errata/rfc{number})"))
            .unwrap_or_default();
        out.push_str(&format!(
            "  {}: {}{link}\n",
            imported.module,
            parts.join("; ")
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Diagnostic, Label};

    fn sample() -> (Files, Vec<Diagnostic>) {
        let mut files = Files::new();
        let (id, index) = files.add("draft.asn", "A ::= SEQUENCE { a INTEGER b BOOLEAN }\n");
        let label = Label::new(id, 28..29, &index).with_text("expected `,`");
        let diagnostic =
            Diagnostic::new("E001", "expected `}`, found `b`", label).with_help("add a comma");
        (files, vec![diagnostic])
    }

    #[test]
    fn human_output_shows_code_message_location_and_help() {
        let (files, diagnostics) = sample();
        let out = render_human(&diagnostics, &files, false);
        assert!(out.contains("E001"), "{out}");
        assert!(out.contains("expected `}`, found `b`"), "{out}");
        assert!(out.contains("draft.asn:1:29"), "{out}");
        assert!(out.contains("add a comma"), "{out}");
    }

    #[test]
    fn json_output_carries_a_schema_version_and_the_file_names() {
        let (files, diagnostics) = sample();
        let value: serde_json::Value = serde_json::from_str(&render_json(
            &diagnostics,
            &files,
            &[],
            Versions {
                glint: "1.2.3",
                data: Some("2026-11-05.0123abcd"),
            },
        ))
        .unwrap();
        assert_eq!(value["glint_version"], "1.2.3");
        assert_eq!(value["data_build"], "2026-11-05.0123abcd");
        assert_eq!(value["schema_version"], 2);
        assert_eq!(value["files"][0], "draft.asn");
        assert_eq!(value["diagnostics"][0]["primary"]["file"], 0);
        assert_eq!(value["diagnostics"][0]["code"], "E001");
        assert_eq!(value["diagnostics"][0]["severity"], "error");
        assert_eq!(
            value["diagnostics"][0]["primary"]["line_col"],
            serde_json::json!([1, 29])
        );
    }

    fn imported() -> Vec<ImportedErrata> {
        vec![
            ImportedErrata {
                module: "rfc5912#PKIX1Explicit-2009".to_owned(),
                document: "rfc5912".to_owned(),
                errata: vec![4244],
                correction: None,
            },
            ImportedErrata {
                module: "X.509#AuthenticationFramework".to_owned(),
                document: "X.509".to_owned(),
                errata: Vec::new(),
                correction: Some(vec!["1234".to_owned()]),
            },
        ]
    }

    #[test]
    fn json_output_lists_the_errata_of_imported_modules_apart_from_the_diagnostics() {
        let (files, diagnostics) = sample();
        let versions = Versions {
            glint: "1.2.3",
            data: None,
        };
        let value: serde_json::Value =
            serde_json::from_str(&render_json(&diagnostics, &files, &imported(), versions))
                .unwrap();
        assert_eq!(
            value["imported_errata"],
            serde_json::json!([
                {"module": "rfc5912#PKIX1Explicit-2009", "document": "rfc5912", "errata": [4244]},
                {"module": "X.509#AuthenticationFramework", "document": "X.509", "correction": ["1234"]},
            ])
        );
        assert_eq!(value["diagnostics"].as_array().unwrap().len(), 1);
        let none: serde_json::Value =
            serde_json::from_str(&render_json(&diagnostics, &files, &[], versions)).unwrap();
        assert!(none.get("imported_errata").is_none(), "{none}");
    }

    #[test]
    fn imported_errata_render_one_line_per_module() {
        assert_eq!(render_imported_errata(&[]), "");
        assert_eq!(
            render_imported_errata(&imported()),
            "imported modules corrected by errata:\n  rfc5912#PKIX1Explicit-2009: erratum 4244 \
             (https://www.rfc-editor.org/errata/rfc5912)\n  X.509#AuthenticationFramework: correction override \
             (errata 1234)\n"
        );
    }

    #[test]
    fn registered_codes_supply_their_default_severity() {
        let mut files = Files::new();
        let (id, index) = files.add("x", "");
        let warning = Diagnostic::new("W136", "m", Label::new(id, 0..0, &index));
        assert_eq!(warning.severity, crate::Severity::Warning);
    }
}
