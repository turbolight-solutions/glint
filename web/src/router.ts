import type { ModuleRef } from "./api";
import { type Sort, formatSort, parseSort } from "./modulesort";

/**
 * A checker route names one document to open. `draft` and `rfc` are documents the server fetches whole;
 * `document` is any other corpus document, whose modules are files of their own, so it comes with the
 * `module` to open. For a draft or RFC, `module` says where the cursor goes once the document is open. `xml` opens the
 * RFCXML of a draft or RFC that the corpus has as its text, an RFC's corrected by its errata (`#rfc10082.xml`,
 * `#draft-ietf-lamps-foo-03.xml`), instead of its text (`#rfc10082`, `#draft-ietf-lamps-foo-03`). `tokens` are tokens
 * of the module, as search results number them, to select instead of the module's start.
 */
export type Route =
  | { view: "checker"; draft?: string; rfc?: number; xml?: boolean; document?: string; module?: string; moduleOid?: string; tokens?: TokenRange }
  | { view: "corpus"; q: string; sort?: Sort }
  | { view: "oid"; oid?: string }
  | SearchRoute
  | WorkbenchRoute;

/** The numbers of the first and last of some tokens in a row. */
export interface TokenRange {
  first: number;
  last: number;
}

/** A search of the corpus for `q`, narrowed to one definition of the name when `definition` says whose. */
export interface SearchRoute {
  view: "search";
  q: string;
  definition?: ModuleRef;
}

export type WorkbenchTab = "decode" | "artifacts" | "codegen";

const TABS: readonly WorkbenchTab[] = ["decode", "artifacts", "codegen"];

/**
 * The workbench: the picked module and type (`source` is a corpus document, or {@link CHECKER_SOURCE} for a module of the
 * document open in the checker), the tab, an artifact the Decode tab holds, the Artifacts tab's document filter and
 * column sort (`-size`, as `formatArtifactSort` writes it), and the Codegen tab's backend.
 * Pasted or dropped input is never part of the hash.
 */
export interface WorkbenchRoute {
  view: "workbench";
  tab: WorkbenchTab;
  source?: string;
  module?: string;
  moduleOid?: string;
  type?: string;
  artifact?: string;
  document?: string;
  sort?: string;
  backend?: string;
}

/** The workbench source that stands for the modules of the document open in the checker. */
export const CHECKER_SOURCE = "checker";

const DRAFT = /^draft-[a-z0-9-]+$/;
const DRAFT_VIEW = /^(draft-[a-z0-9-]+)(\.xml)?$/;
const RFC = /^rfc(\d{1,5})(\.xml)?$/;

/** Reads the URL hash. Pasted text is never part of it. */
export function parseHash(hash: string): Route {
  const raw = hash.replace(/^#\/?/, "");
  const [path = "", query = ""] = raw.split("?", 2);
  const params = new URLSearchParams(query);
  const parts = path.split("/").map((part) => decodeURIComponent(part));
  const first = (parts[0] ?? "").toLowerCase();
  if (first === "corpus") return { view: "corpus", q: params.get("q") ?? "", sort: parseSort(params.get("sort")) ?? undefined };
  if (first === "oid") return { view: "oid", oid: parts[1] || undefined };
  if (first === "search") {
    const source = params.get("in");
    const name = params.get("module");
    const oid = params.get("oid");
    const definition = source && name ? { source, name, ...(oid ? { oid } : {}) } : null;
    return { view: "search", q: params.get("q") ?? "", ...(definition ? { definition } : {}) };
  }
  if (first === "workbench") {
    const tab = TABS.find((t) => t === params.get("tab")) ?? "decode";
    const route: WorkbenchRoute = { view: "workbench", tab };
    const [, source, moduleName, type] = parts;
    if (source && moduleName) {
      route.source = source;
      route.module = moduleName;
      if (type) route.type = type;
      const oid = params.get("oid");
      if (oid) route.moduleOid = oid;
    }
    const artifact = params.get("artifact");
    if (artifact) route.artifact = artifact;
    const document = params.get("document");
    if (document) route.document = document;
    const sort = params.get("sort");
    if (sort) route.sort = sort;
    const backend = params.get("backend");
    if (backend) route.backend = backend;
    return route;
  }
  const module = params.get("module") || undefined;
  const moduleOid = params.get("oid") || undefined;
  const tokens = module ? parseTokens(params.get("tokens")) : null;
  const place = { module, moduleOid, ...(tokens ? { tokens } : {}) };
  const draft = DRAFT_VIEW.exec(first);
  if (draft?.[1]) return { view: "checker", draft: draft[1], ...(draft[2] ? { xml: true } : {}), ...place };
  const rfc = RFC.exec(first);
  if (rfc?.[1]) return { view: "checker", rfc: Number(rfc[1]), ...(rfc[2] ? { xml: true } : {}), ...place };
  const document = parts[0];
  if (document && module) return { view: "checker", document, ...place, module };
  return { view: "checker" };
}

/** Reads `120-121`. */
function parseTokens(text: string | null): TokenRange | null {
  const match = /^(\d{1,9})-(\d{1,9})$/.exec(text ?? "");
  return match ? { first: Number(match[1]), last: Number(match[2]) } : null;
}

/**
 * Where a corpus module opens: in the checker, with the cursor at the module's start, whatever body it comes
 * from, or with `tokens` of the module selected. An RFC can define two modules with one name and different OIDs, so the
 * OID says which one.
 */
export function moduleHash(source: string, name: string, oid?: string | null, tokens?: TokenRange): string {
  const base = `#${encodeURIComponent(source)}?module=${encodeURIComponent(name)}`;
  return `${base}${oid ? `&oid=${encodeURIComponent(oid)}` : ""}${tokens ? `&tokens=${tokens.first}-${tokens.last}` : ""}`;
}

export function searchHash(q: string, definition?: ModuleRef): string {
  if (!q) return "#search";
  const oid = definition?.oid ? `&oid=${encodeURIComponent(definition.oid)}` : "";
  const narrowed = definition ? `&in=${encodeURIComponent(definition.source)}&module=${encodeURIComponent(definition.name)}${oid}` : "";
  return `#search?q=${encodeURIComponent(q)}${narrowed}`;
}

export function oidHash(oid: string): string {
  return `#oid/${encodeURIComponent(oid)}`;
}

export function corpusHash(q: string, sort?: Sort | null): string {
  const params = [q ? `q=${encodeURIComponent(q)}` : "", sort ? `sort=${encodeURIComponent(formatSort(sort))}` : ""].filter(Boolean);
  return params.length > 0 ? `#corpus?${params.join("&")}` : "#corpus";
}

/** Where an RFC opens: its text, or its corrected RFCXML. */
export function rfcHash(rfc: number, xml?: boolean): string {
  return `#rfc${rfc}${xml ? ".xml" : ""}`;
}

/** Where a draft opens: its text, or its RFCXML. */
export function draftHash(draft: string, xml?: boolean): string {
  return `#${draft}${xml ? ".xml" : ""}`;
}

/** Turns what an author types into a hash: `RFC 5280`, `5280`, `rfc10082.xml`, or a draft name (`.xml` for its RFCXML). */
export function hashForTarget(input: string): string | null {
  const text = input.trim().toLowerCase();
  const number = /^(?:rfc)?[\s-]*(\d{1,5})(\.txt|\.xml)?$/.exec(text);
  if (number?.[1]) return rfcHash(Number(number[1]), number[2] === ".xml");
  const draft = /^(.*?)(\.txt|\.xml)?$/.exec(text);
  return draft?.[1] && DRAFT.test(draft[1]) ? draftHash(draft[1], draft[2] === ".xml") : null;
}

/** What to look for among document ids when an author has typed `input`: `rfc52` for `RFC 52`, `rfc-52` or `52`. */
export function targetQuery(input: string): string {
  return input.trim().replace(/^(?:rfc[\s-]*)?(\d+)$/i, "rfc$1");
}

/** The hash of a workbench route; the Decode tab, the default, is not written. */
export function workbenchHash(route: Omit<WorkbenchRoute, "view">): string {
  let path = "#workbench";
  if (route.source && route.module) {
    path += `/${encodeURIComponent(route.source)}/${encodeURIComponent(route.module)}`;
    if (route.type) path += `/${encodeURIComponent(route.type)}`;
  }
  const params = new URLSearchParams();
  if (route.tab !== "decode") params.set("tab", route.tab);
  if (route.source && route.module && route.moduleOid) params.set("oid", route.moduleOid);
  if (route.artifact) params.set("artifact", route.artifact);
  if (route.document) params.set("document", route.document);
  if (route.sort) params.set("sort", route.sort);
  if (route.backend) params.set("backend", route.backend);
  const query = params.toString();
  return query ? `${path}?${query}` : path;
}

/** The workbench route of a root type written `doc#Module.Type`, the form decodes and artifacts name it in. */
export function rootRoute(root: string): Pick<WorkbenchRoute, "source" | "module" | "type"> | null {
  const match = /^([^#]+)#([^.]+)\.(.+)$/.exec(root);
  return match ? { source: match[1], module: match[2], type: match[3] } : null;
}
