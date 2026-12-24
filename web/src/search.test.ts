// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiError, type FoundModule, type ModuleMatches, type SearchOccurrence, type SearchResults, setBackend } from "./api";
import { parseHash } from "./router";
import { type SearchPage, createSearchPage } from "./search";
import { useBackend } from "./test-backend";

function moduleOf(document: string, name: string, extra: Partial<FoundModule> = {}): FoundModule {
  return { label: `${document}#${name}`, document, edition: null, name, oid: null, draft: false, obsoleted_by: [], ...extra };
}

function occurrence(extra: Partial<SearchOccurrence> = {}): SearchOccurrence {
  return { role: "use", token: 7, line: 3, column: 5, before: "    a ", matched: "ATTRIBUTE", after: " ::= {", ...extra };
}

function results(extra: Partial<SearchResults> = {}): SearchResults {
  return {
    query: "ATTRIBUTE",
    tokens: 1,
    narrowed_to: null,
    definitions: [],
    matches: { total: 0, modules: [] },
    undetermined: { total: 0, modules: [] },
    suggestions: [],
    ...extra,
  };
}

function matches(...modules: ModuleMatches[]) {
  return { total: modules.reduce((n, m) => n + m.occurrences.length, 0), modules };
}

const BASE = moduleOf("rfc5912", "Common");
const NAMED = results({
  definitions: [
    { module: BASE, kind: "class", occurrence: occurrence({ before: "", after: " ::= CLASS {", token: 4 }) },
    { module: moduleOf("X.501", "Info", { oid: "2.5.1" }), kind: "class", occurrence: occurrence() },
  ],
  matches: matches({
    module: moduleOf("draft-a-b-01", "User", { draft: true, obsoleted_by: [9] }),
    occurrences: [occurrence({ role: "import" }), occurrence(), occurrence({ role: "other" })],
  }),
});

let root: HTMLElement;
let page: SearchPage;

/** Shows what the URL hash asks for, as the app does. */
function route(): void {
  const current = parseHash(window.location.hash);
  if (current.view === "search") page.show(current);
}

function open(hash: string): void {
  window.location.hash = hash;
}

function link(text: string): HTMLAnchorElement {
  const found = [...root.querySelectorAll("a")].find((a) => a.textContent === text);
  if (!found) throw new Error(`no link ${text}`);
  return found;
}

function button(label: string): HTMLButtonElement {
  const found = [...root.querySelectorAll("button")].find((b) => b.textContent === label);
  if (!found) throw new Error(`no ${label} button`);
  return found;
}

const box = () => root.querySelector("input") as HTMLInputElement;
const rows = () => [...root.querySelectorAll<HTMLAnchorElement>(".search-match")];

beforeEach(() => {
  window.location.hash = "";
  document.body.innerHTML = '<section id="root"></section>';
  root = document.getElementById("root") as HTMLElement;
  page = createSearchPage(root);
  window.addEventListener("hashchange", route);
  Element.prototype.scrollIntoView = vi.fn();
});

afterEach(() => {
  window.removeEventListener("hashchange", route);
  setBackend(null);
});

describe("search page", () => {
  it("explains itself, and each example is a search", () => {
    page.show({ q: "" });
    expect(root.textContent).toContain("What you can search for");
    expect(parseHash(link("WITH SYNTAX").getAttribute("href") ?? "")).toEqual({ view: "search", q: "WITH SYNTAX" });
    expect(parseHash(link("&Type").getAttribute("href") ?? "")).toEqual({ view: "search", q: "&Type" });
  });

  it("shows the definitions and matches of the query in the URL", async () => {
    const call = useBackend(() => NAMED);
    open("#search?q=ATTRIBUTE");
    await vi.waitFor(() => expect(root.textContent).toContain("ATTRIBUTE: 2 definitions, 3 other matches in 1 module"));
    expect(call.mock.calls[0]?.slice(0, 2)).toEqual(["search", [{ query: "ATTRIBUTE" }]]);
    expect(box().value).toBe("ATTRIBUTE");
    expect(rows()[0]?.getAttribute("href")).toBe("#rfc5912?module=Common&tokens=4-4");
    expect(rows()[1]?.getAttribute("href")).toBe("#X.501?module=Info&oid=2.5.1&tokens=7-7");
    expect(rows()[2]?.textContent).toBe("3a ATTRIBUTE ::= {import");
    expect(rows()[2]?.querySelector("mark")?.textContent).toBe("ATTRIBUTE");
    expect(rows()[4]?.textContent).toContain("not a reference");
    expect(root.textContent).toContain("draft");
    expect(root.textContent).toContain("obsoleted by RFC 9");
  });

  it("links a match of several tokens to all of them", async () => {
    useBackend(() => results({ query: "WITH SYNTAX", tokens: 2, matches: matches({ module: BASE, occurrences: [occurrence()] }) }));
    open("#search?q=WITH%20SYNTAX");
    await vi.waitFor(() => expect(rows()).toHaveLength(1));
    expect(rows()[0]?.getAttribute("href")).toBe("#rfc5912?module=Common&tokens=7-8");
    expect(root.textContent).toContain("WITH SYNTAX: 1 match in 1 module");
  });

  it("narrows to a definition and back", async () => {
    const narrowed = results({
      narrowed_to: "X.501#Info",
      definitions: NAMED.definitions.slice(1),
      undetermined: matches({ module: moduleOf("rfc1", "Lost"), occurrences: [occurrence()] }),
    });
    const call = useBackend((_method, [request]) => ((request as { definition?: unknown }).definition ? narrowed : NAMED));
    open("#search?q=ATTRIBUTE");
    await vi.waitFor(() => expect(root.textContent).toContain("Only its uses"));
    (root.querySelector('a[aria-label="Only uses of the definition in X.501#Info"]') as HTMLElement).click();
    await vi.waitFor(() => expect(root.textContent).toContain("as X.501#Info defines it"));
    expect(call.mock.calls[1]?.[1]).toEqual([{ query: "ATTRIBUTE", definition: { source: "X.501", name: "Info", oid: "2.5.1" } }]);
    expect(root.textContent).toContain("1 definition, 0 other matches in 0 modules, 1 undetermined in 1 module");
    expect(root.textContent).toContain("the import cannot be followed");
    link("Show all uses").click();
    await vi.waitFor(() => expect(root.textContent).toContain("2 definitions"));
  });

  it("searches for what is typed, or for the example when nothing is", async () => {
    const call = useBackend(() => NAMED);
    const form = root.querySelector("form") as HTMLFormElement;
    box().value = "  &Type ";
    form.requestSubmit();
    await vi.waitFor(() => expect(call.mock.calls[0]?.[1]).toEqual([{ query: "&Type" }]));
    box().value = "";
    form.requestSubmit();
    await vi.waitFor(() => expect(call.mock.calls[1]?.[1]).toEqual([{ query: "WITH SYNTAX" }]));
  });

  it("completes what is typed, and searches for the choice", async () => {
    const call = useBackend((method) => (method === "completeQuery" ? { found: false, completions: ["WITH", "WITH SYNTAX"] } : results({ query: "WITH SYNTAX" })));
    page.show({ q: "" });
    box().value = "WIT";
    box().dispatchEvent(new InputEvent("input", { inputType: "insertText" }));
    await vi.waitFor(() => expect(root.querySelectorAll("[role=option]")).toHaveLength(2));
    root.querySelectorAll<HTMLElement>("[role=option]")[1]?.click();
    await vi.waitFor(() => expect(call).toHaveBeenLastCalledWith("search", [{ query: "WITH SYNTAX" }], expect.anything()));
    expect(box().value).toBe("WITH SYNTAX");
    expect(parseHash(window.location.hash)).toMatchObject({ view: "search", q: "WITH SYNTAX" });
  });

  it("offers the spelling the corpus has", async () => {
    useBackend((_method, [request]) => ((request as { query: string }).query === "ATTRIBUTE" ? NAMED : results({ query: "attribute", suggestions: ["ATTRIBUTE"] })));
    open("#search?q=attribute");
    await vi.waitFor(() => expect(root.textContent).toContain("Did you mean ATTRIBUTE?"));
    link("ATTRIBUTE").click();
    await vi.waitFor(() => expect(root.textContent).toContain("2 definitions"));
  });

  it("reaches every module and every match of a long result", async () => {
    const many = Array.from({ length: 12 }, (_, i) => occurrence({ line: i + 1 }));
    const modules = Array.from({ length: 51 }, (_, i) => ({ module: moduleOf("rfc1", `Module${i}`), occurrences: i === 50 ? many : [occurrence()] }));
    useBackend(() => results({ matches: matches(...modules) }));
    open("#search?q=ATTRIBUTE");
    await vi.waitFor(() => expect(root.textContent).toContain("62 matches in 51 modules"));
    expect(root.textContent).toContain("Modules 1–50 of 51");
    expect(root.textContent).not.toContain("Module50");
    button("Next").click();
    expect(root.textContent).toContain("Modules 51–51 of 51");
    expect(document.activeElement).toBe(rows()[0]);
    expect(rows()).toHaveLength(10);
    button("Show 2 more matches").click();
    expect(rows()).toHaveLength(12);
    expect(document.activeElement).toBe(rows()[10]);
    button("Previous").click();
    expect(root.textContent).toContain("Module0");
  });

  it("drops an answer that arrives after a newer search", async () => {
    const answers = new Map<string, (value: unknown) => void>();
    useBackend((_method, [request]) => new Promise((resolve) => answers.set((request as { query: string }).query, resolve)));
    open("#search?q=SLOW");
    await vi.waitFor(() => expect(answers.has("SLOW")).toBe(true));
    expect(root.textContent).toContain("Searching…");
    open("#search?q=ATTRIBUTE");
    await vi.waitFor(() => expect(answers.has("ATTRIBUTE")).toBe(true));
    answers.get("ATTRIBUTE")?.(NAMED);
    await vi.waitFor(() => expect(root.textContent).toContain("2 definitions"));
    answers.get("SLOW")?.(results({ query: "SLOW" }));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(root.textContent).toContain("2 definitions");
  });

  it("announces the totals, not every match", async () => {
    useBackend(() => NAMED);
    open("#search?q=ATTRIBUTE");
    await vi.waitFor(() => expect(root.querySelector("[aria-live]")?.textContent).toBe("ATTRIBUTE: 2 definitions, 3 other matches in 1 module"));
    expect(root.querySelector("[aria-live] .search-match")).toBeNull();
  });

  it("shows corpus text as text", async () => {
    const found = occurrence({ after: ' <script>alert(1)</script><img src="x">' });
    useBackend(() => results({ matches: matches({ module: BASE, occurrences: [found] }) }));
    open("#search?q=ATTRIBUTE");
    await vi.waitFor(() => expect(root.textContent).toContain("<script>alert(1)</script>"));
    expect(root.querySelector("script, img")).toBeNull();
  });

  it("says why a search failed, keeps the text, and searches again when asked again", async () => {
    const call = useBackend(() => {
      throw new ApiError("bad_request", "`;` is not ASN.1 notation");
    });
    open("#search?q=%3B");
    await vi.waitFor(() => expect(root.textContent).toContain("is not ASN.1 notation"));
    expect(box().value).toBe(";");
    (root.querySelector("form") as HTMLFormElement).requestSubmit();
    await vi.waitFor(() => expect(call).toHaveBeenCalledTimes(2));
  });
});
