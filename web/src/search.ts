import {
  type DefinitionKind,
  type FoundModule,
  type ModuleMatches,
  type ModuleRef,
  type SearchDefinition,
  type SearchMatches,
  type SearchOccurrence,
  type SearchResults,
  type SearchRole,
  api,
  documentTitle,
} from "./api";
import { createCombobox } from "./combobox";
import { h, message, replace } from "./dom";
import { type SearchRoute, moduleHash, searchHash } from "./router";

const EXAMPLE = "WITH SYNTAX";
const MODULES_PER_PAGE = 50;
/** How many matches of a module are shown before the rest is asked for. */
const MATCHES_SHOWN = 10;

const KIND: Record<DefinitionKind, string> = {
  type: "type",
  class: "class",
  value: "value",
  "value-set": "value set",
  object: "object",
  "object-set": "object set",
  macro: "macro",
  unknown: "definition",
};

/** What is said of a match beside its line; nothing of a plain use. */
const ROLE: Partial<Record<SearchRole, { label: string; title: string }>> = {
  import: { label: "import", title: "In the module's IMPORTS" },
  export: { label: "export", title: "In the module's EXPORTS" },
  other: { label: "not a reference", title: "The same word as a component, an arc label, a module name or a word of a class's syntax" },
};

export interface SearchPage {
  show(route: Omit<SearchRoute, "view">): void;
}

function count(n: number, one: string, many: string): string {
  return `${n.toLocaleString("en")} ${n === 1 ? one : many}`;
}

function refOf(module: FoundModule): ModuleRef {
  return { source: module.document, name: module.name, ...(module.oid ? { oid: module.oid } : {}) };
}

function badges(module: FoundModule): (HTMLElement | null)[] {
  return [
    module.draft ? h("span", { class: "badge text-bg-info" }, "draft") : null,
    module.obsoleted_by.length > 0 ? h("span", { class: "badge text-bg-secondary" }, `obsoleted by RFC ${module.obsoleted_by.join(", ")}`) : null,
  ];
}

/** `ATTRIBUTE: 3 definitions, 829 other matches in 77 modules`. */
function totals(results: SearchResults): string {
  const { definitions, matches, undetermined } = results;
  const defined = definitions.length > 0;
  const parts = [
    defined ? count(definitions.length, "definition", "definitions") : "",
    `${defined ? count(matches.total, "other match", "other matches") : count(matches.total, "match", "matches")} in ${count(matches.modules.length, "module", "modules")}`,
    undetermined.total > 0 ? `${undetermined.total.toLocaleString("en")} undetermined in ${count(undetermined.modules.length, "module", "modules")}` : "",
  ];
  return `${results.query}: ${parts.filter(Boolean).join(", ")}`;
}

export function createSearchPage(root: HTMLElement): SearchPage {
  root.className = "view view-page";
  const box = createCombobox({
    id: "corpus-search",
    placeholder: EXAMPLE,
    label: "ASN.1 notation to search for",
    large: true,
    async suggest(typed, signal) {
      const { found, completions } = await api.completeQuery(typed, signal);
      return { values: completions, complete: found };
    },
    onChoose: submit,
  });
  const { input } = box;
  input.type = "search";
  input.autocapitalize = "off";
  input.classList.add("font-monospace");
  /** What a screen reader announces: progress, the totals or an error, but not the whole result. */
  const status = h("div", { class: "mt-3", "aria-live": "polite" });
  const output = h("div");
  /** The hash of the search on screen or under way. */
  let shown: string | null = null;
  let controller: AbortController | null = null;

  function searchLink(query: string): HTMLElement {
    return h("a", { class: "font-monospace", href: searchHash(query) }, query);
  }

  /** What the page does, shown until something is searched for. */
  function intro(): HTMLElement {
    return h(
      "div",
      { class: "small", style: "max-width: 48rem" },
      h("p", {}, "Find every use of a keyword, clause or name in the modules of the corpus, and where a type, class, value or object is defined."),
      h("h2", { class: "h6" }, "What you can search for"),
      h(
        "ul",
        {},
        h("li", {}, "A keyword or clause: ", searchLink("WITH SYNTAX"), ", ", searchLink("ENCODED BY"), "."),
        h("li", {}, "A type, class, value or object: ", searchLink("ATTRIBUTE"), ", ", searchLink("AlgorithmIdentifier"), ", ", searchLink("id-ce-keyUsage"), "."),
        h("li", {}, "Any other notation that stands in a row: ", searchLink("&Type"), ", ", searchLink("OCTET STRING (CONTAINING"), "."),
      ),
      h("h2", { class: "h6" }, "How it matches"),
      h(
        "ul",
        { class: "mb-0" },
        h("li", {}, "The box completes the word you are typing, and offers the keywords that follow it in the corpus. Use the arrow keys to pick one."),
        h("li", {}, "Words match whole and in their exact capitalization, as in ASN.1."),
        h("li", {}, "Line breaks and comments between words do not matter, and nothing inside a comment or a quoted string matches."),
        h("li", {}, "When several modules define a name, pick one definition to see only the uses that lead to it through imports."),
        h("li", {}, "Only ASN.1 modules are searched, not the prose of documents or ASN.1 quoted outside a module."),
      ),
    );
  }

  /** An empty box searches for the example shown as its placeholder. */
  function submit(): void {
    const query = input.value.trim() || EXAMPLE;
    const hash = searchHash(query);
    // Searching for what is already shown does not change the hash, so there is no event to wait for.
    if (window.location.hash === hash) void run({ q: query });
    else window.location.hash = hash;
  }

  function line(module: FoundModule, found: SearchOccurrence, tokens: number, tag: HTMLElement | null): HTMLElement {
    const place = { first: found.token, last: found.token + tokens - 1 };
    return h(
      "a",
      { class: "search-match", href: moduleHash(module.document, module.name, module.oid, place), title: `Open ${documentTitle(module.document)} here` },
      h("span", { class: "search-line" }, String(found.line)),
      h("code", { class: "search-text" }, found.before.trimStart(), h("mark", {}, found.matched), found.after),
      tag,
    );
  }

  function roleTag(role: SearchRole): HTMLElement | null {
    const tag = ROLE[role];
    return tag ? h("span", { class: "badge text-bg-light", title: tag.title }, tag.label) : null;
  }

  function heading(module: FoundModule, ...extra: (HTMLElement | null)[]): HTMLElement {
    return h(
      "div",
      { class: "d-flex flex-wrap align-items-baseline gap-2" },
      h("a", { class: "fw-semibold", href: moduleHash(module.document, module.name, module.oid) }, module.name),
      h("span", { class: "small text-secondary" }, documentTitle(module.document, module.edition)),
      ...badges(module),
      ...extra,
    );
  }

  function definitionItem(results: SearchResults, definition: SearchDefinition): HTMLElement {
    const { module, kind, occurrence } = definition;
    const narrow = results.narrowed_to
      ? null
      : h("a", { class: "small", href: searchHash(results.query, refOf(module)), "aria-label": `Only uses of the definition in ${module.label}` }, "Only its uses");
    return h("li", { class: "mb-2" }, heading(module, h("span", { class: "badge text-bg-primary" }, KIND[kind]), narrow), line(module, occurrence, results.tokens, null));
  }

  function moduleItem(found: ModuleMatches, tokens: number): HTMLElement {
    const row = (o: SearchOccurrence) => line(found.module, o, tokens, roleTag(o.role));
    const rest = found.occurrences.slice(MATCHES_SHOWN);
    const lines = h("div", {}, ...found.occurrences.slice(0, MATCHES_SHOWN).map(row));
    const more =
      rest.length > 0
        ? h(
            "button",
            {
              type: "button",
              class: "btn btn-link btn-sm p-0",
              onclick: () => {
                const rows = rest.map(row);
                lines.append(...rows);
                more?.remove();
                rows[0]?.focus();
              },
            },
            `Show ${count(rest.length, "more match", "more matches")}`,
          )
        : null;
    return h(
      "li",
      { class: "mb-3" },
      heading(found.module, h("span", { class: "small text-secondary" }, count(found.occurrences.length, "match", "matches"))),
      lines,
      more,
    );
  }

  /** The modules of `matches`, a page at a time. */
  function moduleList(matches: SearchMatches, tokens: number): HTMLElement {
    const host = h("div");
    const total = matches.modules.length;
    const render = (offset: number) => {
      const end = Math.min(offset + MODULES_PER_PAGE, total);
      const pager = () => {
        if (total <= MODULES_PER_PAGE) return null;
        const step = (label: string, to: number, enabled: boolean) => {
          const button = h(
            "button",
            {
              type: "button",
              class: "btn btn-sm btn-outline-secondary",
              onclick: () => {
                render(to);
                // The button that had the focus is gone.
                host.querySelector<HTMLElement>(".search-match")?.focus({ preventScroll: true });
                host.scrollIntoView();
              },
            },
            label,
          );
          button.disabled = !enabled;
          return button;
        };
        return h(
          "div",
          { class: "d-flex align-items-center gap-2 my-2 small" },
          step("Previous", offset - MODULES_PER_PAGE, offset > 0),
          step("Next", end, end < total),
          h("span", { class: "text-secondary" }, `Modules ${offset + 1}–${end} of ${total}`),
        );
      };
      const items = matches.modules.slice(offset, end).map((m) => moduleItem(m, tokens));
      replace(host, pager(), h("ul", { class: "list-unstyled mb-0" }, ...items), pager());
    };
    render(0);
    return host;
  }

  function nothingFound(results: SearchResults): HTMLElement {
    const spellings = results.suggestions.flatMap((s, i) => [i > 0 ? ", " : "", searchLink(s)]);
    return h(
      "div",
      { class: "py-3" },
      h("div", {}, "No module of the corpus has ", h("span", { class: "font-monospace" }, results.query), "."),
      spellings.length > 0 ? h("div", {}, "Capitalization matters in ASN.1. Did you mean ", ...spellings, "?") : null,
    );
  }

  function render(results: SearchResults): void {
    const { definitions, matches, undetermined } = results;
    if (definitions.length === 0 && matches.total === 0) {
      replace(status, nothingFound(results));
      return;
    }
    const section = (title: string, ...children: (Node | null)[]) => h("section", { class: "mb-4" }, h("h2", { class: "h6" }, title), ...children);
    replace(status, h("p", { class: "small text-secondary" }, totals(results)));
    replace(
      output,
      results.narrowed_to
        ? h(
            "div",
            { class: "alert alert-secondary small py-2" },
            "Only uses of ",
            h("span", { class: "font-monospace" }, results.query),
            ` as ${results.narrowed_to} defines it. `,
            h("a", { href: searchHash(results.query) }, "Show all uses"),
          )
        : null,
      definitions.length > 0
        ? section(definitions.length === 1 ? "Definition" : "Definitions", h("ul", { class: "list-unstyled mb-0" }, ...definitions.map((d) => definitionItem(results, d))))
        : null,
      matches.total > 0 ? section(results.narrowed_to ? "Uses" : definitions.length > 0 ? "Other matches" : "Matches", moduleList(matches, results.tokens)) : null,
      undetermined.total > 0
        ? section(
            "Undetermined",
            h("p", { class: "small text-secondary" }, "These may use this definition or another one: the import cannot be followed, or the module has a syntax error."),
            moduleList(undetermined, results.tokens),
          )
        : null,
    );
  }

  async function run(route: Omit<SearchRoute, "view">): Promise<void> {
    controller?.abort();
    const mine = new AbortController();
    controller = mine;
    shown = searchHash(route.q, route.definition);
    replace(status, message("Searching…"));
    replace(output);
    try {
      const results = await api.search(route.q, route.definition, mine.signal);
      if (!mine.signal.aborted) render(results);
    } catch (error) {
      if (mine.signal.aborted) return;
      replace(status, message(error instanceof Error ? error.message : String(error), "text-danger"));
    }
  }

  replace(
    root,
    h(
      "div",
      { class: "container-lg py-3" },
      h("h1", { class: "h4" }, "Search the corpus"),
      h(
        "form",
        {
          class: "d-flex gap-2",
          role: "search",
          onsubmit: (event) => {
            event.preventDefault();
            submit();
          },
        },
        box.element,
        h("button", { class: "btn btn-primary", type: "submit" }, "Search"),
      ),
      status,
      output,
    ),
  );
  replace(output, intro());

  return {
    show(route) {
      if (!route.q) {
        controller?.abort();
        shown = null;
        input.value = "";
        replace(status);
        replace(output, intro());
        return;
      }
      if (searchHash(route.q, route.definition) === shown) return;
      input.value = route.q;
      void run(route);
    },
  };
}
