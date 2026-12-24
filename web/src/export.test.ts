// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiError, type ClosureFile, type ClosureProblem, type ClosureRewrites, setBackend } from "./api";
import { exportFileName, openExport } from "./export";
import { stubDialogs, useBackend } from "./test-backend";

const FILE: ClosureFile = {
  result: "file",
  text: "-- Import closure of rfc1000#Top\n",
  modules: [
    { name: "Base", role: "dependency", source: "rfc2000#Base" },
    { name: "Top", role: "input", source: "rfc1000#Top" },
  ],
  module_renames: [],
  renames: [],
  arcs: [],
  builtin_definitions: [],
  builtin_imports: [],
  cycles: [],
  warnings: [],
};
const MISSING = { kind: "missing", name: "Gone", identifier: "{ 1 9 9 }", importers: ["Top", "Base"] } as const;
const REQUEST = { title: "rfc1000", target: { source: "rfc1000" }, nameParts: ["rfc1000"], syntaxErrors: () => 0 };

const dialog = () => document.querySelector("dialog.export-dialog") as HTMLDialogElement;
const download = () => dialog().querySelector(".export-download") as HTMLButtonElement;
const option = (key: keyof ClosureRewrites) => dialog().querySelector(`#export-${key}`) as HTMLInputElement;
/** Lets every answer already given reach the dialog. */
const settled = () => new Promise((resolve) => setTimeout(resolve, 0));
const ready = () => vi.waitFor(() => expect(download().disabled).toBe(false));

/** Records what is saved, by file name. */
function recordDownloads(): Map<string, Blob> {
  const saved = new Map<string, Blob>();
  let blob: Blob;
  // jsdom has neither; a subclass leaves the real URL as it is.
  vi.stubGlobal(
    "URL",
    class extends URL {
      static override createObjectURL(data: Blob): string {
        blob = data;
        return "blob:x";
      }
      static override revokeObjectURL(): void {}
    },
  );
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (this: HTMLAnchorElement) {
    saved.set(this.download, blob);
  });
  return saved;
}

beforeEach(stubDialogs);
afterEach(() => {
  document.body.replaceChildren();
  setBackend(null);
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("the export dialog", () => {
  it("asks with every rewrite on but renaming, lists the modules and saves the answer's text", async () => {
    const saved = recordDownloads();
    const call = useBackend(() => FILE);
    openExport(REQUEST);
    expect(download().disabled).toBe(true);
    await ready();
    expect(call.mock.calls[0]?.slice(0, 2)).toEqual([
      "closure",
      [{ source: "rfc1000", rename: false, renumber: true, builtin_strings: true }],
    ]);
    expect(dialog().textContent).toContain("rfc2000#Base");
    expect(dialog().querySelector(".alert")).toBeNull();
    download().click();
    expect([...saved.keys()]).toEqual(["rfc1000-closure.asn"]);
    expect(await saved.get("rfc1000-closure.asn")?.text()).toBe(FILE.text);
  });

  it("makes an incomplete export obvious", async () => {
    const saved = recordDownloads();
    useBackend(() => ({ ...FILE, warnings: [MISSING] }));
    openExport(REQUEST);
    await ready();
    const alert = dialog().querySelector('[role="alert"]') as HTMLElement;
    expect(alert.textContent).toContain("incomplete");
    expect(alert.textContent).toContain("Gone { 1 9 9 }, imported by Top and Base");
    expect(alert.textContent).toContain("canonical URL");
    expect(alert.querySelector("a")?.href).toBe("https://github.com/turbolight-solutions/glint/issues/");
    expect(download().textContent).toBe("Download incomplete file");
    expect(download().classList).toContain("btn-warning");
    download().click();
    expect([...saved.keys()]).toEqual(["rfc1000-closure-incomplete.asn"]);
  });

  it("offers no file for two modules of one name until renaming is on", async () => {
    const clash: ClosureProblem = { kind: "same_name", name: "Twin", sources: ["rfc1#Twin", "rfc2#Twin"] };
    useBackend((_method, args) =>
      (args[0] as ClosureRewrites).rename ? FILE : { result: "problems", problems: [clash] },
    );
    openExport(REQUEST);
    await vi.waitFor(() => expect(dialog().textContent).toContain("two modules named Twin"));
    expect(dialog().textContent).toContain("rfc1#Twin");
    expect(dialog().querySelector('[role="alert"]')?.textContent).toContain("Rename");
    expect(download().disabled).toBe(true);
    option("rename").click();
    await ready();
    expect(dialog().textContent).not.toContain("Twin");
  });

  it("shows the numbers that conflict, and how to export anyway", async () => {
    const numbers: [string, string[]][] = [["5", ["IMPORTS of a#A"]], ["7", ["IMPORTS of b#B", "rfc1#M"]]];
    const conflict: ClosureProblem = { kind: "arc_conflict", key: { kind: "module", name: "M" }, numbers };
    useBackend(() => ({ result: "problems", problems: [conflict] }));
    openExport(REQUEST);
    await vi.waitFor(() => expect(dialog().querySelector('[role="alert"]')).not.toBeNull());
    const text = dialog().querySelector('[role="alert"]')?.textContent;
    expect(text).toContain("the OID of module M: 5 (IMPORTS of a#A) and 7 (IMPORTS of b#B and rfc1#M)");
    expect(text).toContain("turn off “Number");
    expect(download().disabled).toBe(true);
  });

  it("shows only the answer to the last change", async () => {
    const answers: ((file: ClosureFile) => void)[] = [];
    const call = useBackend(() => new Promise((resolve) => answers.push(resolve)));
    openExport(REQUEST);
    option("renumber").click();
    option("rename").click();
    expect(call.mock.calls.map((c) => c[2]?.aborted)).toEqual([true, true, false]);
    const named = (name: string): ClosureFile => ({ ...FILE, modules: [{ name, role: "input", source: name }] });
    answers[2]?.(named("Last"));
    await ready();
    answers[0]?.(named("First"));
    answers[1]?.(named("Second"));
    await settled();
    expect(dialog().textContent).toContain("Last");
    expect(dialog().textContent).not.toContain("First");
    expect(dialog().textContent).not.toContain("Second");
  });

  it("shows no error for a call that a change cancelled", async () => {
    const cancelled = vi.fn();
    let answer = (_file: ClosureFile): void => {};
    const call = useBackend(() => new Promise((resolve) => (answer = resolve)));
    call.mockImplementationOnce(
      (_method, _args, signal) =>
        new Promise((_resolve, reject) => {
          signal?.addEventListener("abort", () => {
            cancelled();
            reject(new DOMException("aborted", "AbortError"));
          });
        }),
    );
    openExport(REQUEST);
    option("rename").click();
    // Looked at before the next answer, which would replace an error.
    await settled();
    expect(cancelled).toHaveBeenCalledOnce();
    expect(dialog().querySelector('[role="alert"]')).toBeNull();
    answer(FILE);
    await ready();
  });

  it("shows a failed call, and does not leave an older file to download", async () => {
    let fail = false;
    useBackend(() => {
      if (fail) throw new ApiError("corpus_unavailable", "The corpus data is not loaded.");
      return FILE;
    });
    openExport(REQUEST);
    await ready();
    fail = true;
    option("rename").click();
    await vi.waitFor(() => expect(dialog().textContent).toContain("The corpus data is not loaded."));
    expect(download().disabled).toBe(true);
    expect(dialog().textContent).not.toContain("rfc2000#Base");
  });

  it("exports the document's text when the corpus does not have the module", async () => {
    const text = { document: { content: "Mib DEFINITIONS ::= BEGIN END" }, module: { name: "Mib" } };
    const call = useBackend((_method, args) => {
      if ("source" in (args[0] as object)) throw new ApiError("not_found", "no module `Mib` in `rfc1000`");
      return FILE;
    });
    openExport({ ...REQUEST, target: { source: "rfc1000", module: { name: "Mib" } }, fallback: text });
    await ready();
    expect(call.mock.calls.at(-1)?.[1][0]).toMatchObject(text);
  });

  it.each([
    ["the corpus fails otherwise", "corpus_unavailable", 1],
    ["the text does not have it either", "not_found", 2],
  ])("shows the error of a module when %s", async (_when, code, calls) => {
    const call = useBackend(() => {
      throw new ApiError(code, "it is not there");
    });
    openExport({ ...REQUEST, fallback: { document: { content: "" } } });
    await vi.waitFor(() => expect(dialog().textContent).toContain("it is not there"));
    expect(call).toHaveBeenCalledTimes(calls);
    expect(download().disabled).toBe(true);
  });

  it("explains each option by a button that keyboard, mouse and touch can use", async () => {
    useBackend(() => FILE);
    openExport(REQUEST);
    await ready();
    for (const key of ["rename", "renumber", "builtin_strings"] as const) {
      const help = dialog().querySelector(`button[aria-controls="export-${key}-help"]`) as HTMLButtonElement;
      const text = document.getElementById(`export-${key}-help`) as HTMLElement;
      const checked = option(key).checked;
      expect(checked).toBe(key !== "rename");
      expect(option(key).getAttribute("aria-describedby")).toBe(text.id);
      expect(text.textContent).toContain("Example:");
      expect(help.getAttribute("aria-expanded")).toBe("false");
      help.click();
      expect(help.getAttribute("aria-expanded")).toBe("true");
      expect(text.classList).toContain("pinned");
      expect(option(key).checked).toBe(checked);
      help.click();
      expect(text.classList).not.toContain("pinned");
    }
  });

  it("lists the rewrites made, and what was left with the option that would change it", async () => {
    useBackend((_method, args) =>
      (args[0] as ClosureRewrites).rename
        ? {
            ...FILE,
            module_renames: [{ source: "rfc2#Twin", from: "Twin", to: "Twin-rfc2" }],
            renames: [{ importer: "Top", from: "Old", to: "Base" }],
            arcs: [
              { key: { kind: "module", name: "Top" }, arc: "10000", origin: { kind: "auto_assigned" }, sites: [["Top", "TBD"]] },
              { key: { kind: "value", name: "id-x" }, arc: "7", origin: { kind: "copied", from: "rfc2#Base" }, sites: [["Top", "TBD1"]] },
            ],
            builtin_definitions: [{ module: "Base", name: "UTF8String" }],
            builtin_imports: [{ importer: "Top", name: "UTF8String", from: "Base" }],
          }
        : {
            ...FILE,
            warnings: [
              { kind: "import_name", importer: "Top", from: "Old", to: "Base" },
              { kind: "placeholder", key: { kind: "module", name: "Top" }, sites: [["Top", "TBD"]] },
              { kind: "published_placeholder", key: { kind: "value", name: "id-x" }, document: "rfc4000", sites: [["Open", "TBD"]] },
              { kind: "builtin_string", module: "Base", name: "UTF8String" },
            ],
          },
    );
    openExport(REQUEST);
    await ready();
    option("rename").click();
    await vi.waitFor(() => expect(dialog().querySelector(".export-rewrites")).not.toBeNull());
    const made = dialog().querySelector(".export-rewrites")?.textContent ?? "";
    for (const text of [
      "Module Twin of rfc2#Twin renamed to Twin-rfc2",
      "Import in Top renamed from Old to Base",
      "Number 10000 given to the OID of module Top, a made-up number",
      "Number 7 given to id-x, copied from rfc2#Base",
      "Definition of UTF8String in Base commented out",
      "Import of UTF8String from Base in Top commented out",
    ]) {
      expect(made).toContain(text);
    }
    option("rename").click();
    await vi.waitFor(() => expect(dialog().querySelector(".export-warnings")).not.toBeNull());
    const left = [...dialog().querySelectorAll(".export-warnings li")].map((li) => li.textContent ?? "");
    expect(left).toHaveLength(4);
    expect(left[0]).toContain("Rename");
    expect(left[1]).toContain("Number");
    expect(left[2]).toContain("rfc4000");
    expect(left[2]).toContain("erratum");
    expect(left[3]).toContain("Comment out");
  });

  it("warns about the syntax errors of the modules in the file", async () => {
    useBackend(() => FILE);
    openExport({ ...REQUEST, syntaxErrors: (sources) => (sources.includes("rfc2000#Base") ? 2 : 0) });
    expect(dialog().textContent).not.toContain("syntax error");
    await ready();
    expect(dialog().textContent).toContain("2 syntax errors");
  });

  it("cancels the request and goes away when closed", async () => {
    const call = useBackend(() => new Promise(() => {}));
    openExport(REQUEST);
    (dialog().querySelector(".btn-close") as HTMLElement).click();
    expect(call.mock.calls[0]?.[2]?.aborted).toBe(true);
    expect(dialog()).toBeNull();
  });
});

describe("exportFileName", () => {
  it("keeps only characters that are safe in a file name", () => {
    expect(exportFileName(["rfc5280", "PKIX1Explicit88"], false)).toBe("rfc5280-PKIX1Explicit88-closure.asn");
    expect(exportFileName(["../a b/\u202Ec:é", undefined], false)).toBe("a-b-c-closure.asn");
    expect(exportFileName(["ISO 8571-4", "ISO8571-FTAM"], true)).toBe("ISO-8571-4-ISO8571-FTAM-closure-incomplete.asn");
    expect(exportFileName(["…"], false)).toBe("document-closure.asn");
    expect(exportFileName(["x".repeat(500)], false).length).toBeLessThan(130);
  });
});
