import { h, replace } from "./dom";

export interface Combobox {
  element: HTMLElement;
  input: HTMLInputElement;
  /** Replaces the options, also in the list if it is open. */
  setOptions(values: readonly string[]): void;
  /** What the list says when there are no options at all, such as why. */
  setEmptyText(text: string): void;
}

/** An option that is listed as something else than what it puts in the input. */
export interface Choice {
  value: string;
  label: string;
  /** Shown beside the label. */
  detail: string;
}

/** The options for a text, asked for as it is typed. */
export interface Suggestions {
  values: readonly (string | Choice)[];
  /** Whether the text can stand as it is; if so it is not completed, and Enter takes it as typed. */
  complete: boolean;
}

export interface ComboboxOptions {
  id: string;
  placeholder: string;
  label: string;
  /** What the toggle button says to a screen reader; without it, there is no button. */
  toggleLabel?: string;
  /** What the list says when there are no options at all. */
  emptyText?: string;
  /** A field of the normal size instead of a small one. */
  large?: boolean;
  /** Asks for the options each time the text changes, in place of `setOptions`. They are shown as they are, and a
   *  failure shows none. */
  suggest?(typed: string, signal: AbortSignal): Promise<Suggestions>;
  /** What the list says when no option holds what was typed; without it, the list closes. */
  noMatchText?: string;
  /** What to look for in the options, given what was typed; that itself by default. */
  toQuery?(typed: string): string;
  /** Called when an option is chosen with Enter or a click, after `change`; not for Tab, which only fills it in. */
  onChoose?(): void;
}

function valueOf(choice: string | Choice): string {
  return typeof choice === "string" ? choice : choice.value;
}

/** The values that hold `query`, ignoring case: those starting with it first, each group in its given order. */
export function matching(values: readonly string[], query: string): string[] {
  const q = query.trim().toLowerCase();
  if (!q) return [...values];
  const starts: string[] = [];
  const contains: string[] = [];
  for (const value of values) {
    const at = value.toLowerCase().indexOf(q);
    if (at === 0) starts.push(value);
    else if (at > 0) contains.push(value);
  }
  return [...starts, ...contains];
}

/**
 * A text input with a list of options under it, as a datalist would give, but with a button
 * that shows every option whatever the input holds. Typing marks the first match and fills in
 * the rest of it, selected, so Enter or Tab takes it and typing on replaces it. Choosing an
 * option puts it in the input and fires `change` there, as typing and leaving it does.
 */
export function createCombobox(options: ComboboxOptions): Combobox {
  let values: readonly string[] = [];
  /** The last answer of `suggest`. */
  let suggested: readonly (string | Choice)[] = [];
  let shown: (string | Choice)[] = [];
  let active = -1;
  /** What the list was last opened on. */
  let query = "";
  let emptyText = options.emptyText ?? "";
  /** The question to `suggest` that is under way. */
  let asking: AbortController | null = null;

  const listId = `${options.id}-list`;
  const input = h("input", {
    class: options.large ? "form-control" : "form-control form-control-sm",
    type: "text",
    id: options.id,
    placeholder: options.placeholder,
    "aria-label": options.label,
    autocomplete: "off",
    spellcheck: "false",
    role: "combobox",
    "aria-autocomplete": "both",
    "aria-expanded": "false",
    "aria-controls": listId,
  });
  const list = h("div", { class: "dropdown-menu combobox-menu", id: listId, role: "listbox", "aria-label": options.label });
  const toggle = options.toggleLabel
    ? h("button", {
        class: "btn btn-sm btn-outline-secondary dropdown-toggle combobox-toggle",
        type: "button",
        tabindex: -1,
        "aria-label": options.toggleLabel,
        title: options.toggleLabel,
      })
    : null;
  const element = h("div", { class: `input-group ${options.large ? "" : "input-group-sm "}flex-nowrap combobox` }, input, toggle, list);

  const isOpen = () => list.classList.contains("show");

  function setActive(index: number): void {
    list.children[active]?.classList.remove("active");
    active = index;
    const item = list.children[active];
    if (item) {
      item.classList.add("active");
      input.setAttribute("aria-activedescendant", item.id);
      item.scrollIntoView?.({ block: "nearest" });
    } else input.removeAttribute("aria-activedescendant");
  }

  /** Opens the list on the options holding `text`, marking the input's value if it is one; with none, says why. */
  function open(text: string): void {
    query = text;
    shown = options.suggest ? [...suggested] : matching(values, options.toQuery?.(text) ?? text);
    if (shown.length === 0 && values.length > 0 && options.noMatchText === undefined) {
      close();
      return;
    }
    active = -1;
    replace(
      list,
      ...shown.map((choice, i) => {
        const value = valueOf(choice);
        return h(
          "div",
          {
            class: "dropdown-item",
            id: `${listId}-${i}`,
            role: "option",
            "aria-selected": String(value === input.value),
            onclick: () => {
              choose(value);
              options.onChoose?.();
            },
          },
          ...(typeof choice === "string" ? [choice] : [h("span", {}, choice.label), " ", h("span", { class: "combobox-detail" }, choice.detail)]),
        );
      }),
    );
    if (shown.length === 0) replace(list, h("div", { class: "dropdown-item-text small text-secondary" }, values.length ? options.noMatchText : emptyText));
    list.classList.add("show");
    input.setAttribute("aria-expanded", "true");
    const current = shown.map(valueOf).indexOf(input.value);
    if (current >= 0) setActive(current);
  }

  function close(): void {
    asking?.abort();
    list.classList.remove("show");
    input.setAttribute("aria-expanded", "false");
    input.removeAttribute("aria-activedescendant");
    active = -1;
  }

  /** Fires `change` even when the input already holds `value`, since completing it put it there unannounced. */
  function choose(value: string): void {
    close();
    input.value = value;
    input.setSelectionRange(value.length, value.length);
    input.dispatchEvent(new Event("change", { bubbles: true }));
  }

  /** Fills in the rest of the first match after what was typed, selected, with the capitals of the match; not while deleting, or Backspace would put it back. */
  function complete(event: Event): void {
    const typed = input.value;
    const { isComposing, inputType } = event as InputEvent;
    const fillIn = !isComposing && !inputType?.startsWith("delete");
    if (options.suggest) {
      void ask(options.suggest, true, fillIn);
      return;
    }
    open(typed);
    if (typed.trim()) markFirst(typed, fillIn);
  }

  /** Opens the list on what `suggest` answers for the input's text, unless the text changes or the list closes first. */
  async function ask(suggest: NonNullable<ComboboxOptions["suggest"]>, mark: boolean, fillIn: boolean): Promise<void> {
    const typed = input.value;
    asking?.abort();
    // Until the answer is here, the list is about other text, and Enter must not take from it.
    setActive(-1);
    if (!typed.trim()) {
      close();
      return;
    }
    const mine = new AbortController();
    asking = mine;
    let answer: Suggestions;
    try {
      answer = await suggest(typed, mine.signal);
    } catch {
      answer = { values: [], complete: true };
    }
    // The page can also put other text in the input, which is not typed and asks nothing.
    if (mine.signal.aborted || input.value !== typed) return;
    suggested = answer.values;
    if (suggested.length === 0) {
      close();
      return;
    }
    open(typed);
    if (mark && !answer.complete) markFirst(typed, fillIn);
  }

  function markFirst(typed: string, fillIn: boolean): void {
    if (shown.length === 0) return;
    setActive(0);
    if (!fillIn) return;
    const first = valueOf(shown[0] ?? "");
    if (first.toLowerCase().startsWith(typed.toLowerCase())) {
      input.value = first;
      input.setSelectionRange(typed.length, first.length);
    }
  }

  /** Takes back a completion still selected at the end of the input. */
  function uncomplete(): void {
    const start = input.selectionStart ?? input.value.length;
    if (start < input.value.length && input.selectionEnd === input.value.length) input.value = input.value.slice(0, start);
  }

  // Keep the focus in the input while the list is clicked, so blurring it does not close the list first.
  list.addEventListener("mousedown", (event) => event.preventDefault());
  toggle?.addEventListener("mousedown", (event) => event.preventDefault());
  toggle?.addEventListener("click", () => {
    if (isOpen()) close();
    else {
      input.focus();
      open("");
    }
  });
  input.addEventListener("input", complete);
  input.addEventListener("blur", close);
  input.addEventListener("keydown", (event) => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (!isOpen()) {
        if (options.suggest) void ask(options.suggest, false, false);
        else open(values.includes(input.value) ? "" : input.value);
        return;
      }
      if (shown.length === 0) return;
      const step = event.key === "ArrowDown" ? 1 : -1;
      setActive(active < 0 ? (step > 0 ? 0 : shown.length - 1) : (active + step + shown.length) % shown.length);
    } else if ((event.key === "Enter" || event.key === "Tab") && isOpen() && active >= 0) {
      // Tab takes the option and still moves the focus on.
      if (event.key === "Enter") event.preventDefault();
      const choice = shown[active];
      if (choice === undefined) return;
      choose(valueOf(choice));
      if (event.key === "Enter") options.onChoose?.();
    } else if (event.key === "Enter") {
      // Nothing is marked: the text stands as typed, and Enter submits the form the input is in.
      close();
    } else if (event.key === "Escape" && isOpen()) {
      event.preventDefault();
      uncomplete();
      close();
    }
  });

  return {
    element,
    input,
    setOptions(next) {
      values = [...next];
      if (isOpen()) open(query);
    },
    setEmptyText(text) {
      emptyText = text;
      if (isOpen()) open(query);
    },
  };
}
