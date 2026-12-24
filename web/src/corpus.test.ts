// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { type Method, type ModuleListItem, type ModulePage, setBackend } from "./api";
import { createCorpusBrowser, createOidPage } from "./corpus";
import { useBackend } from "./test-backend";

const TOTAL = 120;

function item(index: number): ModuleListItem {
  return { name: `Module${index}`, oid: null, body: "rfc", document: "rfc1000", edition: null, url: null, section: null, status: "clean", obsoleted_by: [] };
}

const CORPUS = { glint_version: "0.1.0", schema: 1, build: "t", modules: TOTAL, documents: 1, oid_assignments: 0, oid_nodes: 0, by_status: {}, notices: [] };

/** `modules(query, offset, limit)` paged over TOTAL modules; `corpus()` the summary. */
function respond(method: Method, args: unknown[]): unknown {
  if (method === "corpus") return CORPUS;
  const offset = Number(args[1]);
  const limit = Number(args[2]);
  const count = Math.max(0, Math.min(limit, TOTAL - offset));
  const page: ModulePage = { total: TOTAL, offset, limit, modules: Array.from({ length: count }, (_, i) => item(offset + i)) };
  return page;
}

function button(root: HTMLElement, label: string): HTMLButtonElement {
  const found = [...root.querySelectorAll("button")].find((b) => b.textContent === label);
  if (!found) throw new Error(`no ${label} button`);
  return found;
}

async function settle(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 20));
}

afterEach(() => {
  setBackend(null);
  vi.unstubAllGlobals();
});

describe("corpus browser paging", () => {
  it("steps through the list with Next and Previous", async () => {
    useBackend(respond);
    document.body.innerHTML = '<section id="root"></section>';
    const root = document.getElementById("root") as HTMLElement;
    vi.stubGlobal("scrollTo", vi.fn());
    window.scrollTo = vi.fn() as unknown as typeof window.scrollTo;
    createCorpusBrowser(root).show("");
    await settle();

    expect(root.textContent).toContain("1–50 of 120");
    expect(root.textContent).toContain("Module0");
    expect(button(root, "Previous").disabled).toBe(true);

    button(root, "Next").click();
    await settle();
    expect(root.textContent).toContain("51–100 of 120");
    expect(root.textContent).toContain("Module50");
    expect(root.textContent).not.toContain("Module0 ");

    button(root, "Next").click();
    await settle();
    expect(root.textContent).toContain("101–120 of 120");
    expect(button(root, "Next").disabled).toBe(true);

    button(root, "Previous").click();
    await settle();
    expect(root.textContent).toContain("51–100 of 120");
  });

  it("links an RFC module to the editor and a module of another body to its own document", async () => {
    const itu = { ...item(1), name: "Itu1", body: "itu-t", document: "X.509", edition: "10/2012", url: null };
    useBackend((method, args) => (method === "corpus" ? respond(method, args) : { total: 2, offset: 0, limit: 50, modules: [item(0), itu] }));
    document.body.innerHTML = '<section id="root"></section>';
    const root = document.getElementById("root") as HTMLElement;
    createCorpusBrowser(root).show("");
    await settle();
    expect(root.querySelector('a[href="#rfc1000?module=Module0"]')).not.toBeNull();
    expect(root.querySelector('a[href="#X.509?module=Itu1"]')).not.toBeNull();
  });

  it("links each of two same-named modules in one RFC to its own OID", async () => {
    const twin = (oid: string): ModuleListItem => ({ ...item(0), name: "ERS", document: "rfc4998", oid });
    const itu = { ...item(1), name: "Itu1", body: "itu-t", document: "X.509", edition: "10/2012", url: null, oid: "2.5.1.1.7" };
    useBackend((method, args) =>
      method === "corpus" ? respond(method, args) : { total: 3, offset: 0, limit: 50, modules: [twin("1.3.6.1.5.5.11.0.1.1"), twin("1.3.6.1.5.5.11.0.2.1"), itu] },
    );
    document.body.innerHTML = '<section id="root"></section>';
    const root = document.getElementById("root") as HTMLElement;
    createCorpusBrowser(root).show("");
    await settle();
    expect(root.querySelector('a[href="#rfc4998?module=ERS&oid=1.3.6.1.5.5.11.0.1.1"]')).not.toBeNull();
    expect(root.querySelector('a[href="#rfc4998?module=ERS&oid=1.3.6.1.5.5.11.0.2.1"]')).not.toBeNull();
    expect(root.querySelector('a[href="#X.509?module=Itu1&oid=2.5.1.1.7"]')).not.toBeNull();
  });
});

describe("corpus browser sorting", () => {
  it("sorts the whole list by severity across pages and pages through the sorted list", async () => {
    // Module119 is the only module with errors, and it would be on the third page in the server's order.
    const call = useBackend((method, args) => {
      if (method === "corpus") return respond(method, args);
      const modules = Array.from({ length: TOTAL }, (_, i) => ({ ...item(i), status: i === TOTAL - 1 ? ("errors" as const) : ("clean" as const) }));
      const offset = Number(args[1]);
      const limit = Number(args[2]);
      return { total: TOTAL, offset, limit, modules: modules.slice(offset, offset + limit) };
    });
    document.body.innerHTML = '<section id="root"></section>';
    const root = document.getElementById("root") as HTMLElement;
    window.scrollTo = vi.fn() as unknown as typeof window.scrollTo;
    window.location.hash = "";
    const browser = createCorpusBrowser(root);
    browser.show("");
    await settle();
    expect(root.textContent).not.toContain("Module119");

    button(root, "Status").click();
    expect(root.querySelector("th[aria-sort]")?.getAttribute("aria-sort")).toBe("descending");
    expect(root.querySelector("tbody tr")?.textContent).toContain("Module119");
    expect(root.textContent).toContain("1–50 of 120");

    button(root, "Next").click();
    expect(root.textContent).toContain("51–100 of 120");

    button(root, "Status ▼").click();
    expect(root.querySelector("th[aria-sort]")?.getAttribute("aria-sort")).toBe("ascending");
    expect(root.textContent).toContain("1–50 of 120");
    expect(root.textContent).not.toContain("Module119");

    button(root, "Status ▲").click();
    expect(root.querySelector("th[aria-sort]")).toBeNull();
    expect(window.location.hash).toBe("#corpus");

    button(root, "OID").click();
    expect(window.location.hash).toBe("#corpus?sort=oid");
    button(root, "OID ▲").click();
    expect(window.location.hash).toBe("#corpus?sort=-oid");

    // Opening a link with a sort in it shows that sort, and moving between sorts does not fetch again.
    browser.show("", { key: "status", direction: "desc" });
    expect(root.querySelector("tbody tr")?.textContent).toContain("Module119");
    browser.show("", null);
    expect(root.querySelector("th[aria-sort]")).toBeNull();

    // The list was fetched once, in one request, and sorting and paging never asked again.
    const moduleRequests = call.mock.calls.filter(([method]) => method === "modules");
    expect(moduleRequests).toHaveLength(1);
    expect(moduleRequests[0]?.[1]?.[2]).toBe(500);
  });

  it("keeps asking until it has every module when an answer holds less than asked", async () => {
    useBackend((method, args) => {
      if (method === "corpus") return respond(method, args);
      const offset = Number(args[1]);
      const count = Math.min(70, TOTAL - offset);
      return { total: TOTAL, offset, limit: 70, modules: Array.from({ length: count }, (_, i) => item(offset + i)) };
    });
    document.body.innerHTML = '<section id="root"></section>';
    const root = document.getElementById("root") as HTMLElement;
    createCorpusBrowser(root).show("");
    await settle();
    expect(root.textContent).toContain("1–50 of 120");
  });
});

describe("OID lookup page", () => {
  function setup(): { root: HTMLElement; input: HTMLInputElement; fetchMock: ReturnType<typeof useBackend> } {
    const fetchMock = useBackend((_method, args) => ({
      oid: String(args[0]),
      parent: null,
      module: null,
      labels: [{ label: "pkix", documents: ["rfc5280"] }],
      label_notes: (args[1] as string[]).includes("pkcs") ? ["The corpus calls 1.3.6.1.5.5.7 pkix, not pkcs."] : [],
      allowlisted: null,
      assignments: [],
      children: [],
      truncated: false,
    }));
    document.body.innerHTML = '<section id="root"></section>';
    const root = document.getElementById("root") as HTMLElement;
    window.location.hash = "";
    createOidPage(root).show();
    return { root, input: root.querySelector("input") as HTMLInputElement, fetchMock };
  }

  function submit(root: HTMLElement): void {
    root.querySelector("form")?.dispatchEvent(new Event("submit", { cancelable: true }));
  }

  it("explains the formats with examples that look themselves up", () => {
    const { root, input } = setup();
    expect(root.textContent).toContain("Formats you can paste");
    const example = [...root.querySelectorAll("button")].find((b) => b.textContent?.startsWith("{ iso(1)"));
    example?.click();
    expect(input.value).toContain("pkcs-1(1)");
    expect(window.location.hash).toBe("#oid/1.2.840.113549.1.1");
  });

  it("looks up the example OID when the box is empty", () => {
    const { root } = setup();
    submit(root);
    expect(window.location.hash).toBe("#oid/1.3.6.1.5.5.7");
  });

  it("reduces names with numbers in parentheses to dotted digits", () => {
    const { root, input } = setup();
    input.value = "iso(1)\n  identified-organization(3) dod(6) internet(1)";
    submit(root);
    expect(window.location.hash).toBe("#oid/1.3.6.1");
  });

  it("has the typed arc names checked and shows what the corpus says", async () => {
    const { root, input, fetchMock } = setup();
    // Already in the address bar, so submitting looks up at once, without the router.
    window.location.hash = "#oid/1.3.6.1.5.5.7";
    input.value = "iso(1) identified-organization(3) dod(6) internet(1) security(5) 5 pkcs(7)";
    submit(root);
    await settle();
    expect(fetchMock.mock.calls[0]?.slice(0, 2)).toEqual(["oid", ["1.3.6.1.5.5.7", ["iso", "identified-organization", "dod", "internet", "security", "", "pkcs"]]]);
    expect(root.textContent).toContain("The corpus calls 1.3.6.1.5.5.7 pkix, not pkcs.");
  });

  it("says so when the text is not an OID", async () => {
    const { root, input } = setup();
    input.value = "not an oid";
    submit(root);
    await vi.waitFor(() => expect(root.textContent).toContain("That is not an OID"));
  });

  describe("names and suggestions", () => {
    const option = (text: string, label: string, detail: string) => ({ text, label, detail });
    const type = (input: HTMLInputElement, text: string) => {
      input.value = text;
      input.dispatchEvent(new InputEvent("input", { inputType: "insertText" }));
    };
    const options = (root: HTMLElement) => [...root.querySelectorAll<HTMLElement>("[role=option]")];
    const answer = (...completions: { text: string; label: string; detail: string }[]) =>
      useBackend((method) => (method === "completeOid" ? { completions } : new Promise(() => {})));

    it("lists names with their OIDs, and looks up the one that is chosen", async () => {
      const { root, input } = setup();
      answer(option("2.5.29.15", "id-ce-keyUsage", "2.5.29.15"));
      type(input, "id-ce-k");
      await vi.waitFor(() => expect(options(root).map((o) => o.textContent)).toEqual(["id-ce-keyUsage 2.5.29.15"]));
      expect(input.value).toBe("id-ce-k");
      input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
      expect(input.value).toBe("2.5.29.15");
      expect(window.location.hash).toBe("#oid/2.5.29.15");
    });

    it("leaves an OID that can be looked up as it is typed", async () => {
      const { root, input } = setup();
      answer(option("2.5.29.14", "2.5.29.14", "id-ce-subjectKeyIdentifier"));
      type(input, "2.5.29.1");
      await vi.waitFor(() => expect(options(root)).toHaveLength(1));
      expect(input.value).toBe("2.5.29.1");
      expect(root.querySelector("[role=option].active")).toBeNull();
    });

    it("completes the next arc in braces", async () => {
      const { root, input } = setup();
      answer(option("{ iso(1) identified-organization(3)", "identified-organization(3)", "1.3"));
      type(input, "{ iso(1) ident");
      await vi.waitFor(() => expect(input.value).toBe("{ iso(1) identified-organization(3)"));
      submit(root);
      expect(window.location.hash).toBe("#oid/1.3");
    });

    it("looks up a name that is typed in full", async () => {
      const { root, input } = setup();
      answer(option("2.5.29", "id-ce", "2.5.29"), option("2.5.29.15", "id-ce-keyUsage", "2.5.29.15"));
      input.value = "id-ce";
      submit(root);
      await vi.waitFor(() => expect(window.location.hash).toBe("#oid/2.5.29"));
    });

    it("looks up a name in other capitals, unless one is written just so", async () => {
      const { root, input } = setup();
      answer(option("2.5.29", "id-ce", "2.5.29"), option("2.5.29", "Id-Ce", "2.5.29"));
      input.value = "ID-CE";
      submit(root);
      await vi.waitFor(() => expect(window.location.hash).toBe("#oid/2.5.29"));
      answer(option("1.2", "ID-X", "1.2"), option("1.3", "id-x", "1.3"));
      input.value = "ID-X";
      submit(root);
      await vi.waitFor(() => expect(window.location.hash).toBe("#oid/1.2"));
    });

    it("looks up a listed OID that is already in the address bar", async () => {
      const { root, input } = setup();
      window.location.hash = "#oid/2.5.4";
      const asked: unknown[] = [];
      useBackend((method, args) => {
        if (method === "completeOid") return { completions: [option("2.5.4", "id-at", "2.5.4"), option("2.6.5.2", "id-at", "2.6.5.2")] };
        asked.push(args[0]);
        return new Promise(() => {});
      });
      input.value = "id-at";
      submit(root);
      await vi.waitFor(() => expect(root.querySelectorAll("li a")).toHaveLength(2));
      root.querySelector<HTMLElement>("li a")?.click();
      await vi.waitFor(() => expect(asked).toEqual(["2.5.4"]));
      expect(input.value).toBe("2.5.4");
      // The link is still followed, which would change the address in the next test.
      await settle();
    });

    it("asks for suggestions without the invisible characters of pasted text", async () => {
      const { input } = setup();
      const asked: unknown[] = [];
      useBackend((_method, args) => {
        asked.push(args[0]);
        return { completions: [] };
      });
      type(input, "2.5.\u200b4");
      await vi.waitFor(() => expect(asked).toEqual(["2.5.4"]));
    });

    it("asks which one when a name has several OIDs", async () => {
      const { root, input } = setup();
      answer(option("2.5.4", "id-at", "2.5.4"), option("2.6.5.2", "id-at", "2.6.5.2"));
      input.value = "id-at";
      submit(root);
      await vi.waitFor(() => expect(root.textContent).toContain("several OIDs named id-at"));
      expect([...root.querySelectorAll("a")].map((a) => a.getAttribute("href"))).toEqual(["#oid/2.5.4", "#oid/2.6.5.2"]);
      expect(window.location.hash).toBe("");
    });

    it("says so when the corpus has no such name, or cannot be asked", async () => {
      const { root, input } = setup();
      for (const respond of [() => ({ completions: [option("2.5.29.15", "id-ce-keyUsage", "2.5.29.15")] }), () => Promise.reject(new Error("no corpus"))]) {
        useBackend(respond);
        input.value = "id-ce-key";
        submit(root);
        await vi.waitFor(() => expect(root.textContent).toContain("That is not an OID"));
      }
    });

    it("drops a name that is found after something else was looked up", async () => {
      const { root, input } = setup();
      let found: (value: unknown) => void = () => {};
      useBackend(() => new Promise((resolve) => (found = resolve)));
      input.value = "id-ce";
      submit(root);
      const late = found;
      input.value = "1.3.6.1";
      submit(root);
      late({ completions: [option("2.5.29", "id-ce", "2.5.29")] });
      await settle();
      expect(window.location.hash).toBe("#oid/1.3.6.1");
      expect(input.value).toBe("1.3.6.1");
    });
  });

  it("looks up again when the OID is already in the address bar", async () => {
    const { root, fetchMock } = setup();
    window.location.hash = "#oid/1.3.6.1.5.5.7";
    submit(root);
    await settle();
    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(root.textContent).toContain("pkix(7) in RFC 5280");
  });
});
