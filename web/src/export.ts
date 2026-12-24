// The export dialog: the import closure of a document or module as one ASN.1 file, for tools that read a single file.
import {
  api,
  ApiError,
  type ArcSites,
  type ClosureFile,
  type ClosureProblem,
  type ClosureResponse,
  type ClosureRewrites,
  type ClosureTarget,
  type ClosureWarning,
  type MissingImport,
  type OidKey,
} from "./api";
import { h, replace, saveFile } from "./dom";

const ISSUES_URL = "https://github.com/turbolight-solutions/glint/issues/";

export interface ExportRequest {
  /** What is exported, for the dialog's title. */
  title: string;
  target: ClosureTarget;
  /** Exported when the corpus has no such module: the checker also finds modules that the corpus leaves out, as MIBs. */
  fallback?: ClosureTarget;
  /** What the file is named after, such as the document and the module. */
  nameParts: (string | undefined)[];
  /**
   * How many syntax errors the checker found in what is exported, given the sources of the modules in the file: a module
   * that the exported one imports from the same text can have errors too.
   */
  syntaxErrors: (sources: string[]) => number;
}

const OPTIONS: { key: keyof ClosureRewrites; label: string; help: string; example: string }[] = [
  {
    key: "rename",
    label: "Rename modules and imports so that names match",
    help:
      "Most compilers find an imported module by its name, and one file cannot hold two modules of the same name. This " +
      "gives modules that share a name a name of their own, and corrects an import whose OID identifies a module of " +
      "another name.",
    example: "RFC 5911's ERS module imports from PKIX-CommonTypes with the OID of PKIX-CommonTypes-2009, so the import is renamed to that.",
  },
  {
    key: "renumber",
    label: "Number OIDs that have no number yet (TBD)",
    help:
      "Drafts write TBD where an OID number is not assigned yet, and a compiler rejects that. This puts a number there: " +
      "the one the same OID has elsewhere, or else a made-up one from 10000 up, which is only good for testing. A TBD " +
      "left in an RFC stays as it is.",
    example: "id-mod-example(TBD) becomes id-mod-example(10000).",
  },
  {
    key: "builtin_strings",
    label: "Comment out old definitions of built-in string types",
    help:
      "ASN.1 of 1988 had no UTF8String, BMPString or UniversalString, so older modules define them. They are built in " +
      "today, and a compiler rejects a second definition. Encodings stay the same.",
    example: "RFC 5280 defines UTF8String ::= [UNIVERSAL 12] IMPLICIT OCTET STRING, which is put in /* */.",
  },
];

const labelOf = (key: keyof ClosureRewrites): string => `“${OPTIONS.find((o) => o.key === key)?.label ?? key}”`;

/** `rfc5280-PKIX1Explicit88-closure.asn`: the parts, reduced to characters that every system takes in a file name. */
export function exportFileName(parts: (string | undefined)[], incomplete: boolean): string {
  const stem = parts
    .filter((part) => part !== undefined)
    .join("-")
    .replace(/[^A-Za-z0-9._-]+/g, "-")
    .replace(/-{2,}/g, "-")
    .replace(/^[-.]+/, "")
    .slice(0, 100)
    .replace(/[-.]+$/, "");
  return `${stem || "document"}-closure${incomplete ? "-incomplete" : ""}.asn`;
}

const counted = (n: number, noun: string): string => `${n} ${noun}${n === 1 ? "" : "s"}`;

function listed(names: string[]): string {
  return names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
}

const describeKey = (key: OidKey): string => (key.kind === "module" ? `the OID of module ${key.name}` : key.name);
const describeSites = (sites: ArcSites): string => sites.map(([module, written]) => `${written} in ${module}`).join(", ");

const isMissing = (warning: ClosureWarning): warning is { kind: "missing" } & MissingImport => warning.kind === "missing";

function describeWarning(warning: Exclude<ClosureWarning, { kind: "missing" }>): string {
  switch (warning.kind) {
    case "import_name":
      return `${warning.importer} imports from ${warning.from}, but the module is named ${warning.to}. ${labelOf("rename")} corrects it.`;
    case "placeholder":
      return `No number for ${describeKey(warning.key)} (${describeSites(warning.sites)}). ${labelOf("renumber")} gives it one.`;
    case "published_placeholder":
      return `No number for ${describeKey(warning.key)} (${describeSites(warning.sites)}): ${warning.document} was published that way, so only a correction such as an erratum can give it one.`;
    case "builtin_string":
      return `${warning.module} defines ${warning.name}, which is built in. ${labelOf("builtin_strings")} removes the definition.`;
  }
}

function describeProblem(problem: ClosureProblem): string {
  switch (problem.kind) {
    case "no_module":
      return `No ASN.1 module was found in ${problem.input}.`;
    case "same_name":
      return `The file would hold two modules named ${problem.name} (${listed(problem.sources)}).`;
    case "arc_conflict": {
      const numbers = problem.numbers.map(([arc, sources]) => `${arc} (${listed(sources)})`);
      return `Different numbers are given for ${describeKey(problem.key)}: ${listed(numbers)}.`;
    }
  }
}

function rewritesOf(file: ClosureFile): string[] {
  return [
    ...file.module_renames.map((r) => `Module ${r.from} of ${r.source} renamed to ${r.to}`),
    ...file.renames.map((r) => `Import in ${r.importer} renamed from ${r.from} to ${r.to}`),
    ...file.arcs.map(
      (a) =>
        `Number ${a.arc} given to ${describeKey(a.key)}, ${a.origin.kind === "copied" ? `copied from ${a.origin.from}` : "a made-up number"} (${describeSites(a.sites)})`,
    ),
    ...file.builtin_definitions.map((d) => `Definition of ${d.name} in ${d.module} commented out`),
    ...file.builtin_imports.map((i) => `Import of ${i.name} from ${i.from} in ${i.importer} commented out`),
  ];
}

function section(name: string, title: string, items: string[]): HTMLElement | null {
  if (items.length === 0) return null;
  return h(
    "section",
    { class: `mb-3 ${name}` },
    h("h3", { class: "h6" }, title),
    h("ul", { class: "small mb-0 ps-3 export-list" }, ...items.map((item) => h("li", {}, item))),
  );
}

function missingAlert(missing: MissingImport[]): HTMLElement {
  return h(
    "div",
    { class: "alert alert-warning border-2", role: "alert" },
    h("div", { class: "fw-bold" }, `⚠ This export is incomplete: ${counted(missing.length, "imported module")} not found`),
    h(
      "ul",
      { class: "my-2 ps-3" },
      ...missing.map((m) =>
        h("li", {}, h("strong", {}, m.name), m.identifier ? ` ${m.identifier}` : "", `, imported by ${listed(m.importers)}`),
      ),
    ),
    h(
      "div",
      { class: "small" },
      "A compiler will probably reject the file unless you add what is missing. If a missing module is published, please report its canonical URL (where its publisher hosts it) to the Glint maintainers or on the ",
      h("a", { class: "alert-link", href: ISSUES_URL, target: "_blank", rel: "noopener" }, "issues page"),
      ", so that it can be added.",
    ),
  );
}

function fileView(file: ClosureFile): HTMLElement[] {
  const missing = file.warnings.filter(isMissing);
  const inputs = file.modules.filter((m) => m.role === "input").length;
  const imported = file.modules.length - inputs;
  const left = file.warnings.filter((w) => !isMissing(w)).map((w) => describeWarning(w));
  return [
    missing.length > 0 ? missingAlert(missing) : null,
    h(
      "section",
      { class: "mb-3 export-modules" },
      h("h3", { class: "h6" }, `The file holds ${counted(file.modules.length, "module")}${imported > 0 ? `, ${imported} of them imported` : ""}`),
      h(
        "ul",
        { class: "small mb-0 ps-3 export-list" },
        ...file.modules.map((m) =>
          h(
            "li",
            {},
            m.role === "input" ? h("strong", {}, m.name) : m.name,
            h("span", { class: "text-secondary" }, ` ${m.source}${m.role === "input" ? "" : ", imported"}`),
          ),
        ),
      ),
    ),
    section("export-warnings", "Left as written, though a compiler may reject it", left),
    section("export-rewrites", "Changes made", rewritesOf(file)),
  ].filter((view) => view !== null);
}

function problemsView(problems: ClosureProblem[]): HTMLElement {
  const has = (kind: ClosureProblem["kind"]) => problems.some((p) => p.kind === kind);
  return h(
    "div",
    { class: "alert alert-danger", role: "alert" },
    h("div", { class: "fw-bold" }, "There is no file to download with these options"),
    h("ul", { class: "mb-0 mt-2 ps-3" }, ...problems.map((p) => h("li", {}, describeProblem(p)))),
    has("same_name") ? h("div", { class: "mt-2" }, `Turn on ${labelOf("rename")} to give each module a name of its own.`) : null,
    has("arc_conflict") ? h("div", { class: "mt-2" }, `Correct the numbers in the text, or turn off ${labelOf("renumber")}.`) : null,
  );
}

function syntaxErrorNote(count: number): HTMLElement | null {
  if (count === 0) return null;
  return h(
    "div",
    { class: "alert alert-warning small", role: "note" },
    `The checker found ${counted(count, "syntax error")} in this text (see the Diagnostics tab). It is exported as it is, so a compiler will probably reject the file, and a module next to an error may be cut short or run into the next one.`,
  );
}

/** Opens the dialog, which asks for the file at once and again whenever an option changes. */
export function openExport(request: ExportRequest): void {
  const rewrites: ClosureRewrites = { rename: false, renumber: true, builtin_strings: true };
  let target = request.target;
  let controller = new AbortController();
  let file: ClosureFile | null = null;

  const status = h("div", { class: "small text-secondary mb-2", role: "status" });
  const answer = h("div");
  const downloadButton = h("button", { type: "button", onclick: download });

  /** Makes the file of an answer the one to download; without one, there is nothing to download. */
  function offer(response: ClosureResponse | null): void {
    file = response?.result === "file" ? response : null;
    const incomplete = file?.warnings.some(isMissing) ?? false;
    downloadButton.disabled = file === null;
    downloadButton.className = `btn export-download ${incomplete ? "btn-warning" : "btn-primary"}`;
    downloadButton.textContent = incomplete ? "Download incomplete file" : "Download";
  }

  function download(): void {
    if (file) saveFile(exportFileName(request.nameParts, file.warnings.some(isMissing)), file.text, "text/plain");
  }

  /** The closure; from here on of the fallback, when the corpus turns out not to have the module. */
  async function closure(signal: AbortSignal): Promise<ClosureResponse> {
    try {
      return await api.closure(target, { ...rewrites }, signal);
    } catch (error) {
      const { fallback } = request;
      if (!fallback || target === fallback || !(error instanceof ApiError && error.code === "not_found")) throw error;
      target = fallback;
      return api.closure(target, { ...rewrites }, signal);
    }
  }

  async function update(): Promise<void> {
    controller.abort();
    const mine = new AbortController();
    controller = mine;
    downloadButton.disabled = true;
    status.textContent = "Collecting the imported modules…";
    try {
      const response = await closure(mine.signal);
      if (mine.signal.aborted) return;
      offer(response);
      const sources = response.result === "file" ? response.modules.map((m) => m.source) : [];
      const note = syntaxErrorNote(request.syntaxErrors(sources));
      replace(answer, ...(note ? [note] : []), ...(response.result === "file" ? fileView(response) : [problemsView(response.problems)]));
    } catch (error) {
      if (mine.signal.aborted) return;
      offer(null);
      replace(answer, h("div", { class: "alert alert-danger", role: "alert" }, error instanceof Error ? error.message : String(error)));
    }
    status.textContent = "";
  }

  function optionRow({ key, label, help, example }: (typeof OPTIONS)[number]): HTMLElement {
    const id = `export-${key}`;
    const box = h("input", {
      class: "form-check-input",
      type: "checkbox",
      id,
      checked: rewrites[key],
      "aria-describedby": `${id}-help`,
      onchange: () => {
        rewrites[key] = box.checked;
        void update();
      },
    });
    const text = h("div", { class: "export-help-text small text-secondary", id: `${id}-help` }, help, " ", h("em", {}, `Example: ${example}`));
    const button = h(
      "button",
      {
        class: "export-help",
        type: "button",
        "aria-label": `What does ${labelOf(key)} do?`,
        "aria-expanded": "false",
        "aria-controls": `${id}-help`,
        onclick: () => button.setAttribute("aria-expanded", String(text.classList.toggle("pinned"))),
      },
      "?",
    );
    return h("div", { class: "form-check mb-1" }, box, h("label", { class: "form-check-label", for: id }, label), " ", button, text);
  }

  const dialog = h(
    "dialog",
    { class: "export-dialog", "aria-labelledby": "export-title" },
    h(
      "div",
      { class: "d-flex align-items-start gap-2 mb-2" },
      h("h2", { class: "h5 flex-grow-1 mb-0 text-break", id: "export-title" }, `Export ${request.title}`),
      h("button", { class: "btn-close", type: "button", "aria-label": "Close", onclick: () => dialog.close() }),
    ),
    h("p", { class: "small text-secondary" }, "One ASN.1 file with the modules and everything they import, for tools such as asn1playground."),
    h("div", { class: "mb-3" }, ...OPTIONS.map(optionRow)),
    status,
    answer,
    h(
      "div",
      { class: "export-actions" },
      h("button", { class: "btn btn-outline-secondary", type: "button", onclick: () => dialog.close() }, "Close"),
      downloadButton,
    ),
  );
  dialog.addEventListener("close", () => {
    controller.abort();
    dialog.remove();
  });
  document.body.appendChild(dialog);
  offer(null);
  dialog.showModal();
  void update();
}
