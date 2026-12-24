// The Glint worker: loads the wasm code and the data, then answers the page's calls. Checks run here so the page
// stays responsive while a large document is checked.
import init, { Glint } from "./wasm/glint_wasm.js";
import { SCHEMA } from "./wasm/schema";

interface Scope {
  postMessage(message: unknown): void;
  addEventListener(type: "message", listener: (event: MessageEvent) => void): void;
}
const scope = self as unknown as Scope;

type Message = { type: "start"; base: string } | { type: "call"; id: number; method: string; args: unknown[] };

let glint: Glint | null = null;
let ready: Promise<void> | null = null;
let documents: Promise<void> = Promise.resolve();
let documentsFailed = false;
/** The build directory of the loaded corpus, for the files fetched on demand. */
let buildDir: URL | null = null;
let artifacts: Promise<void> | null = null;

async function fetchBytes(url: URL): Promise<Uint8Array<ArrayBuffer>> {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url.pathname}: ${response.status} ${response.statusText}`);
  return new Uint8Array(await response.arrayBuffer());
}

/** Unpacks a gzipped file. A server that sent it with `Content-Encoding: gzip` has had the browser unpack it already,
 *  so bytes without the gzip magic number are taken as they are. */
async function gunzip(bytes: Uint8Array<ArrayBuffer>): Promise<Uint8Array<ArrayBuffer>> {
  if (bytes[0] !== 0x1f || bytes[1] !== 0x8b) return bytes;
  const stream = new Blob([bytes]).stream().pipeThrough(new DecompressionStream("gzip"));
  return new Uint8Array(await new Response(stream).arrayBuffer());
}

/** Fetches the corpus while the wasm compiles, and the document texts after both. Data of another schema or build
 *  than the code and the pointer expect is refused, loudly; pasted text can still be checked. */
function start(base: string): Promise<void> {
  const dataDir = new URL(`data/v${SCHEMA}/`, base);
  const corpus = (async () => {
    const response = await fetch(new URL("latest.json", dataDir), { cache: "no-cache" });
    if (!response.ok) throw new Error(`latest.json: ${response.status} ${response.statusText}`);
    const pointer = (await response.json()) as { schema?: unknown; build?: unknown };
    if (pointer.schema !== SCHEMA || typeof pointer.build !== "string") {
      throw new Error(`latest.json names schema ${String(pointer.schema)}, but this page reads schema ${SCHEMA}`);
    }
    return { build: pointer.build, bytes: await fetchBytes(new URL(`${pointer.build}/corpus.json`, dataDir)) };
  })();
  const code = init().then(() => {
    glint = new Glint();
    if (Glint.schema() !== SCHEMA) console.error(`glint: the wasm reads schema ${Glint.schema()}, the page ${SCHEMA}`);
  });
  return code.then(async () => {
    try {
      const { build, bytes } = await corpus;
      const info = JSON.parse((glint as Glint).loadCorpus(bytes)) as { build: string };
      if (info.build !== build) {
        glint = new Glint();
        throw new Error(`corpus.json is build ${info.build}, but latest.json names ${build}`);
      }
      buildDir = new URL(`${build}/`, dataDir);
      scope.postMessage({ event: "corpus", ok: true, info });
      documents = fetchBytes(new URL(`${build}/documents.bin.gz`, dataDir))
        .then(gunzip)
        .then((texts) => {
          (glint as Glint).loadDocuments(texts);
          scope.postMessage({ event: "documents", ok: true });
        })
        .catch((error: unknown) => {
          documentsFailed = true;
          console.error("glint: refused the document texts:", error);
          scope.postMessage({ event: "documents", ok: false, error: String(error) });
        });
    } catch (error) {
      console.error("glint: refused the corpus data:", error);
      scope.postMessage({ event: "corpus", ok: false, error: error instanceof Error ? error.message : String(error) });
    }
  });
}

/** Fetches `artifacts.json` the first time an example artifact is asked for; a failed fetch is tried again on the
 *  next call. */
function loadArtifacts(g: Glint): Promise<void> {
  artifacts ??= (async () => {
    if (!buildDir) throw new Error(JSON.stringify({ code: "artifacts_unavailable", message: "The corpus data is not loaded, so the example artifacts are not either." }));
    try {
      g.loadArtifacts(await fetchBytes(new URL("artifacts.json", buildDir)));
    } catch (error) {
      console.error("glint: refused the example artifacts:", error);
      throw new Error(JSON.stringify({ code: "artifacts_unavailable", message: `The example artifacts could not be loaded: ${errorOf(error).message}` }));
    }
  })().catch((error: unknown) => {
    artifacts = null;
    throw error;
  });
  return artifacts;
}

/** The `{ code, message }` that glint-wasm puts in the message of its errors. */
function errorOf(error: unknown): { code: string; message: string } {
  const text = error instanceof Error ? error.message : String(error);
  try {
    const parsed = JSON.parse(text) as { code?: unknown; message?: unknown };
    if (typeof parsed.code === "string" && typeof parsed.message === "string") return { code: parsed.code, message: parsed.message };
  } catch {
    // not one of ours
  }
  return { code: "error", message: text };
}

async function answer(method: string, args: unknown[]): Promise<string> {
  await ready;
  const g = glint;
  if (!g) throw new Error(JSON.stringify({ code: "worker", message: "Glint did not start" }));
  switch (method) {
    case "check":
      return g.check(JSON.stringify(args[0]));
    case "checkDocument":
      await documents;
      if (documentsFailed) {
        throw new Error(JSON.stringify({ code: "documents_unavailable", message: "The document texts could not be loaded; paste or open the document instead." }));
      }
      return g.checkDocument(JSON.stringify(args[0]));
    case "corpus":
      return g.corpus();
    case "documents":
      return g.documents();
    case "modules":
      return g.modules(String(args[0]), Number(args[1]), Number(args[2]));
    case "module":
      return g.module(String(args[0]), String(args[1]), args[2] == null ? undefined : String(args[2]));
    case "oid":
      return g.oid(String(args[0]), Array.isArray(args[1]) ? args[1].map(String) : []);
    case "completeOid":
      return g.completeOid(String(args[0]));
    case "search":
      return g.search(JSON.stringify(args[0]));
    case "completeQuery":
      return g.completeQuery(String(args[0]));
    case "locate":
      await documents;
      return g.locate(JSON.stringify(args[0]));
    case "complete":
      return g.complete(String(args[0]), args[1] == null ? undefined : String(args[1]), args[2] == null ? undefined : String(args[2]), Number(args[3]));
    case "decode":
      return g.decode(JSON.stringify(args[0]), args[1] instanceof Uint8Array ? args[1] : new Uint8Array());
    case "types":
      return g.types(JSON.stringify(args[0]));
    case "backends":
      return Glint.backends();
    case "codegen":
      return g.codegen(JSON.stringify(args[0]));
    case "closure":
      return g.closure(JSON.stringify(args[0]));
    case "artifacts":
      await loadArtifacts(g);
      return g.artifacts(JSON.stringify(args[0]));
    case "artifact":
      await loadArtifacts(g);
      return g.artifact(String(args[0]));
    default:
      throw new Error(JSON.stringify({ code: "bad_request", message: `no method ${method}` }));
  }
}

scope.addEventListener("message", (event: MessageEvent<Message>) => {
  const message = event.data;
  if (message.type === "start") {
    ready ??= start(message.base);
    return;
  }
  answer(message.method, message.args).then(
    (value) => scope.postMessage({ id: message.id, ok: true, value }),
    (error: unknown) => scope.postMessage({ id: message.id, ok: false, error: errorOf(error) }),
  );
});
