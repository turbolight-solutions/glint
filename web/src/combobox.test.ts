// @vitest-environment jsdom
import { describe, expect, it, vi } from "vitest";
import { type ComboboxOptions, type Suggestions, createCombobox, matching } from "./combobox";

describe("matching", () => {
  const values = ["Certificate", "TBSCertificate", "CertificateList", "Name"];

  it("offers everything for an empty query", () => {
    expect(matching(values, " ")).toEqual(values);
  });

  it("puts prefix matches before others, ignoring case", () => {
    expect(matching(values, "cert")).toEqual(["Certificate", "CertificateList", "TBSCertificate"]);
  });

  it("offers nothing when nothing matches", () => {
    expect(matching(values, "Extension")).toEqual([]);
  });
});

function setup(values = ["Certificate", "TBSCertificate", "Name"], extra: Partial<ComboboxOptions> = {}) {
  const combo = createCombobox({
    id: "t",
    placeholder: "Type",
    label: "Type",
    toggleLabel: "Show types",
    emptyText: "No module",
    noMatchText: "No match",
    ...extra,
  });
  document.body.replaceChildren(combo.element);
  combo.setOptions(values);
  const changes: string[] = [];
  combo.input.addEventListener("change", () => changes.push(combo.input.value));
  const menu = combo.element.querySelector<HTMLElement>("[role=listbox]")!;
  const items = () => [...menu.querySelectorAll<HTMLElement>("[role=option]")].map((o) => o.textContent);
  const toggle = combo.element.querySelector<HTMLButtonElement>("button")!;
  const key = (k: string) => combo.input.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }));
  return { combo, changes, menu, items, toggle, key };
}

describe("createCombobox", () => {
  it("shows every option from the toggle, whatever the input holds", () => {
    const { combo, menu, items, toggle } = setup();
    combo.input.value = "Name";
    toggle.click();
    expect(menu.classList.contains("show")).toBe(true);
    expect(items()).toEqual(["Certificate", "TBSCertificate", "Name"]);
    expect(combo.input.getAttribute("aria-expanded")).toBe("true");
    toggle.click();
    expect(menu.classList.contains("show")).toBe(false);
  });

  const type = (combo: { input: HTMLInputElement }, text: string, inputType = "insertText") => {
    combo.input.value = text;
    combo.input.setSelectionRange(text.length, text.length);
    combo.input.dispatchEvent(new InputEvent("input", { inputType }));
  };

  it("filters as you type and chooses with the keyboard", () => {
    const { combo, changes, items, key } = setup();
    type(combo, "cert");
    expect(items()).toEqual(["Certificate", "TBSCertificate"]);
    key("ArrowDown");
    key("Enter");
    expect(combo.input.value).toBe("TBSCertificate");
    expect(changes).toEqual(["TBSCertificate"]);
  });

  it("fills in the first match, selected, and takes it on Enter", () => {
    const { combo, changes, menu, key } = setup();
    type(combo, "cert");
    expect(combo.input.value).toBe("Certificate");
    expect([combo.input.selectionStart, combo.input.selectionEnd]).toEqual([4, 11]);
    expect(menu.querySelector(".active")?.textContent).toBe("Certificate");
    key("Enter");
    expect(changes).toEqual(["Certificate"]);
    expect(menu.classList.contains("show")).toBe(false);
  });

  it("takes the marked match on Tab", () => {
    const { combo, changes, key } = setup();
    type(combo, "tbs");
    key("Tab");
    expect(changes).toEqual(["TBSCertificate"]);
  });

  it("marks but does not fill in while deleting", () => {
    const { combo, menu } = setup();
    type(combo, "Cer", "deleteContentBackward");
    expect(combo.input.value).toBe("Cer");
    expect(menu.querySelector(".active")?.textContent).toBe("Certificate");
  });

  it("fills in only a prefix match, and Escape takes it back", () => {
    const { combo, key } = setup();
    type(combo, "ert");
    expect(combo.input.value).toBe("ert");
    type(combo, "Na");
    expect(combo.input.value).toBe("Name");
    key("Escape");
    expect(combo.input.value).toBe("Na");
  });

  it("marks nothing for an empty input", () => {
    const { combo, menu } = setup();
    type(combo, "", "deleteContentBackward");
    expect(menu.classList.contains("show")).toBe(true);
    expect(menu.querySelector(".active")).toBeNull();
  });

  it("chooses on click and closes on Escape", () => {
    const { changes, menu, toggle, key } = setup();
    toggle.click();
    menu.querySelectorAll<HTMLElement>("[role=option]")[2]?.click();
    expect(changes).toEqual(["Name"]);
    expect(menu.classList.contains("show")).toBe(false);
    key("ArrowDown");
    expect(menu.classList.contains("show")).toBe(true);
    key("Escape");
    expect(menu.classList.contains("show")).toBe(false);
  });

  it("says why when there is nothing to offer", () => {
    const { combo, menu, items, toggle, key } = setup([]);
    toggle.click();
    expect(menu.classList.contains("show")).toBe(true);
    expect(items()).toEqual([]);
    expect(menu.textContent).toBe("No module");
    key("ArrowDown");
    key("Enter");
    expect(combo.input.value).toBe("");
    combo.setEmptyText("Loading");
    toggle.click();
    toggle.click();
    expect(menu.textContent).toBe("Loading");
  });

  it("tells of a choice made with Enter or a click, but not with Tab", () => {
    const onChoose = vi.fn();
    const { combo, menu, toggle, key } = setup(undefined, { onChoose });
    type(combo, "tbs");
    key("Tab");
    expect(combo.input.value).toBe("TBSCertificate");
    expect(onChoose).not.toHaveBeenCalled();
    type(combo, "cert");
    key("Enter");
    expect(onChoose).toHaveBeenCalledTimes(1);
    toggle.click();
    menu.querySelectorAll<HTMLElement>("[role=option]")[2]?.click();
    expect(onChoose).toHaveBeenCalledTimes(2);
  });

  it("leaves Enter to the form when nothing matches, and shows no list without a text for that", () => {
    const onChoose = vi.fn();
    const { combo, menu } = setup(undefined, { onChoose, noMatchText: undefined });
    type(combo, "Extension");
    expect(menu.classList.contains("show")).toBe(false);
    const enter = new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true });
    combo.input.dispatchEvent(enter);
    expect(enter.defaultPrevented).toBe(false);
    expect(onChoose).not.toHaveBeenCalled();
    expect(combo.input.value).toBe("Extension");
  });

  it("fills an open list when the options arrive", () => {
    const { combo, menu, items } = setup([]);
    type(combo, "cert");
    expect(menu.textContent).toBe("No module");
    combo.setOptions(["Name", "Certificate"]);
    expect(menu.classList.contains("show")).toBe(true);
    expect(items()).toEqual(["Certificate"]);
  });

  it("says when nothing matches what was typed", () => {
    const { combo, menu, items } = setup();
    type(combo, "Extension");
    expect(menu.classList.contains("show")).toBe(true);
    expect(items()).toEqual([]);
    expect(menu.textContent).toBe("No match");
  });
});

describe("createCombobox with suggestions", () => {
  function suggesting(answers: Record<string, Suggestions | Promise<Suggestions>>) {
    const suggest = vi.fn((typed: string, _signal: AbortSignal) => {
      const answer = answers[typed];
      return answer ? Promise.resolve(answer) : Promise.reject(new Error("no answer"));
    });
    const onChoose = vi.fn();
    const made = setup([], { suggest, onChoose, toggleLabel: undefined, noMatchText: undefined });
    const type = (text: string, inputType = "insertText") => {
      made.combo.input.value = text;
      made.combo.input.setSelectionRange(text.length, text.length);
      made.combo.input.dispatchEvent(new InputEvent("input", { inputType }));
    };
    const active = () => made.menu.querySelector(".active")?.textContent;
    return { ...made, suggest, onChoose, type, active };
  }
  const WITH = { values: ["WITH", "WITH SYNTAX"], complete: false };

  it("has no button, and fills in the first answer", async () => {
    const { combo, items, type, active } = suggesting({ WI: WITH });
    expect(combo.element.querySelector("button")).toBeNull();
    type("WI");
    await vi.waitFor(() => expect(items()).toEqual(["WITH", "WITH SYNTAX"]));
    expect(active()).toBe("WITH");
    expect(combo.input.value).toBe("WITH");
    expect(combo.input.selectionStart).toBe(2);
  });

  it("gives text typed to the end the capitals of the match", async () => {
    const { combo, type } = suggesting({ "WITH SYNTax": { values: ["WITH SYNTAX"], complete: false } });
    type("WITH SYNTax");
    await vi.waitFor(() => expect(combo.input.value).toBe("WITH SYNTAX"));
    expect(combo.input.selectionStart).toBe(11);
  });

  it("chooses a longer one with the keyboard", async () => {
    const { combo, items, type, key, onChoose } = suggesting({ WI: WITH });
    type("WI");
    await vi.waitFor(() => expect(items()).toHaveLength(2));
    key("ArrowDown");
    key("Enter");
    expect(combo.input.value).toBe("WITH SYNTAX");
    expect(onChoose).toHaveBeenCalledTimes(1);
  });

  it("leaves text that can stand as it is", async () => {
    const { combo, items, type, key, active, onChoose } = suggesting({ "WITH ": { values: ["WITH SYNTAX"], complete: true } });
    type("WITH ");
    await vi.waitFor(() => expect(items()).toEqual(["WITH SYNTAX"]));
    expect(active()).toBeUndefined();
    key("Enter");
    expect(combo.input.value).toBe("WITH ");
    expect(onChoose).not.toHaveBeenCalled();
  });

  it("lists a choice by its label and detail, and puts its value in the input", async () => {
    const { combo, items, type, key, onChoose } = suggesting({
      "id-ce-k": { values: [{ value: "2.5.29.15", label: "id-ce-keyUsage", detail: "2.5.29.15" }], complete: false },
    });
    type("id-ce-k");
    await vi.waitFor(() => expect(items()).toEqual(["id-ce-keyUsage 2.5.29.15"]));
    expect(combo.input.value).toBe("id-ce-k");
    key("Enter");
    expect(combo.input.value).toBe("2.5.29.15");
    expect(onChoose).toHaveBeenCalledTimes(1);
  });

  it("takes the value of a choice with Tab, without choosing it", async () => {
    const { combo, type, key, active, onChoose } = suggesting({ "id-ce-k": { values: [{ value: "2.5.29.15", label: "id-ce-keyUsage", detail: "2.5.29.15" }], complete: false } });
    type("id-ce-k");
    await vi.waitFor(() => expect(active()).toBeDefined());
    key("Tab");
    expect(combo.input.value).toBe("2.5.29.15");
    expect(onChoose).not.toHaveBeenCalled();
  });

  it("drops an answer when the page has put other text in the input", async () => {
    let late: (answer: Suggestions) => void = () => {};
    const { combo, menu, type } = suggesting({ WI: new Promise((resolve) => (late = resolve)) });
    type("WI");
    combo.input.value = "ANY";
    late(WITH);
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(combo.input.value).toBe("ANY");
    expect(menu.classList.contains("show")).toBe(false);
  });

  it("drops an answer about text that has changed, and takes nothing from the list meanwhile", async () => {
    let late: (answer: Suggestions) => void = () => {};
    const { items, type, key, active, suggest, onChoose } = suggesting({
      WI: WITH,
      WIT: new Promise((resolve) => (late = resolve)),
      EN: { values: ["ENCODED BY"], complete: false },
    });
    type("WI");
    await vi.waitFor(() => expect(active()).toBe("WITH"));
    type("WIT");
    expect(active()).toBeUndefined();
    type("EN");
    expect(suggest.mock.calls[1]?.[1].aborted).toBe(true);
    await vi.waitFor(() => expect(items()).toEqual(["ENCODED BY"]));
    late(WITH);
    await Promise.resolve();
    await Promise.resolve();
    expect(items()).toEqual(["ENCODED BY"]);
    key("Enter");
    expect(onChoose).toHaveBeenCalledTimes(1);
  });

  it("opens nothing after Enter or a failure", async () => {
    let late: (answer: Suggestions) => void = () => {};
    const { menu, type, key, suggest } = suggesting({ WI: WITH, WIT: new Promise((resolve) => (late = resolve)) });
    type("WIT");
    key("Enter");
    expect(suggest.mock.calls[0]?.[1].aborted).toBe(true);
    late(WITH);
    await Promise.resolve();
    await Promise.resolve();
    expect(menu.classList.contains("show")).toBe(false);
    type("WI");
    await vi.waitFor(() => expect(menu.classList.contains("show")).toBe(true));
    type("?");
    await vi.waitFor(() => expect(menu.classList.contains("show")).toBe(false));
  });
});
