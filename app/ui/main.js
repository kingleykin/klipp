// Klipp history popup.
//
// ↵ or a click pastes the selected entry into the app you were typing in (or copies it
// when Klipp may not paste), ⌘1–9 / Ctrl+1–9 paste entries 1–9, ⌘↵ / Ctrl+↵ only
// copies, Esc closes. Entry text is clipboard content: it is only ever inserted with
// textContent, never as HTML.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const { t } = window.klippI18n;

const IS_MAC = /Mac OS X|Macintosh/.test(navigator.userAgent);
// The glass look needs macOS; everything else gets the solid styling (see style.css).
document.documentElement.dataset.platform = IS_MAC ? "macos" : "linux";
const MOD = IS_MAC ? "⌘" : "Ctrl+";

const $ = (id) => document.getElementById(id);
const search = $("search");
const list = $("list");
const empty = $("empty");
const errorBox = $("error");
const banner = $("banner");
const hints = $("hints");
const status = $("status");
const setup = $("setup");
const historyView = $("history");
const clearButton = $("clear");
const footerNormal = $("footer-normal");
const confirmClear = $("confirm-clear");
const hintsExtra = $("hints-extra");
const preview = $("preview");
const previewTitle = $("preview-title");
const previewMeta = $("preview-meta");
const previewBody = $("preview-content");
const previewMono = $("preview-mono");
const previewZoom = $("preview-zoom");
const toast = $("toast");
const toastText = $("toast-text");
const toastUndo = $("toast-undo");

const PAGE = 5;
/// Tallest the popup gets for the list; the preview may use a little more.
const LIST_MAX_HEIGHT = 480;
const PREVIEW_HEIGHT = 520;
const UNDO_MS = 5000;
const COPY_ONLY_KEY = "klipp.copyOnly";
const ICONS = {
  pinOutline:
    '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round" aria-hidden="true"><path d="M10.2 1.8l4 4-1.1.4-2.6 2.6.3 3-1 1-3-3-3.9 3.9-.6-.6 3.9-3.9-3-3 1-1 3 .3 2.6-2.6z"/></svg>',
  pinFilled:
    '<svg viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"><path d="M10.2 1.8l4 4-1.1.4-2.6 2.6.3 3-1 1-3-3-3.9 3.9-.6-.6 3.9-3.9-3-3 1-1 3 .3 2.6-2.6z"/></svg>',
  image:
    '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.2" aria-hidden="true"><rect x="2" y="3" width="12" height="10" rx="1.5"/><circle cx="6" cy="6.5" r="1.2"/><path d="M3 12l3.5-3.5 2.5 2.5 2-2 2.5 2.5"/></svg>',
  trash:
    '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3 4.5h10M6.5 4.5V3h3v1.5M4.5 4.5l.6 8.5h5.8l.6-8.5"/></svg>',
};

let entries = [];
let selectedId = null;
// Until the user picks an entry, the newest one stays selected, like Win+V.
let followTop = true;
let refreshSeq = 0;
// The refresh in flight, so keys can wait for results that match the screen.
let refreshing = Promise.resolve();
let popupOpen = false;
// Changes whenever the popup opens or closes. A key handler that had to wait
// checks it afterwards, so nothing pastes after Esc closed the popup meanwhile.
let session = 0;
// Set when the popup opens; the next render sizes the window once, then the size
// holds while the user types so the popup does not jump around the caret.
let fitPending = true;
// True from opening until the fresh list arrives: nothing is sized or shown as
// "empty" from the cleared list in between.
let awaitingList = false;
// Guards against pasting twice (key repeat, double click) before the popup hides.
let activating = false;
let appStatus = { canPaste: !IS_MAC, platform: IS_MAC ? "macos" : "linux", shortcuts: [], problems: [] };

function copyOnlyChosen() {
  try {
    return localStorage.getItem(COPY_ONLY_KEY) === "1";
  } catch {
    return false;
  }
}

/** Enter pastes when Klipp may press ⌘V for you, otherwise it copies. */
function canPaste() {
  return appStatus.canPaste;
}

function announce(text) {
  status.textContent = text;
}

function showError(err) {
  errorBox.textContent = String(err);
  errorBox.hidden = false;
}

/** Numbers in the UI language, e.g. 1,234 or 1.234. */
function num(n) {
  return n.toLocaleString(window.klippI18n.locale());
}

function selectedIndex() {
  return entries.findIndex((e) => e.id === selectedId);
}

function toggleShortcut() {
  // `action` is the stable id where the app sends one, else the English label.
  return appStatus.shortcuts.find((s) => s.action === "toggle_history" || s.action === "Show or hide history")?.keys;
}

function iconButton(kind, icon, label, onClick) {
  const b = document.createElement("button");
  b.type = "button";
  b.className = `icon-button ${kind}`;
  b.tabIndex = -1; // keyboard users use P / ⌘⌫ on the list instead
  b.setAttribute("aria-label", label);
  b.title = label;
  b.innerHTML = ICONS[icon]; // static markup from ICONS, never entry content
  b.addEventListener("click", (ev) => {
    ev.stopPropagation();
    onClick();
  });
  return b;
}

// --- rendering -----------------------------------------------------------------

function renderEmptyState() {
  const query = search.value.trim();
  const show = entries.length === 0 && !awaitingList;
  empty.hidden = !show;
  if (!show) return;
  const [title, sub] = empty.children;
  if (query) {
    title.textContent = t("popup.empty.noMatches");
    sub.textContent = t("popup.empty.tryOther");
  } else {
    const keys = toggleShortcut();
    title.textContent = t("popup.empty.nothing");
    sub.textContent = keys
      ? t("popup.empty.withShortcut", { copy: `${MOD}C`, keys })
      : t("popup.empty.withoutShortcut", { copy: `${MOD}C` });
  }
}

function hintSpans(parts) {
  return parts.map(([key, label]) => {
    const span = document.createElement("span");
    span.className = "hint";
    const kbd = document.createElement("kbd");
    kbd.textContent = key;
    span.append(kbd, label);
    return span;
  });
}

function renderHints() {
  const inList = document.activeElement === list;
  const paste = canPaste();
  const action = t(paste ? "popup.hint.paste" : "popup.hint.copy");
  const copy = t("popup.hint.copy");
  const current = entries[selectedIndex()];
  const formatted = Boolean(current?.hasFormatting) && preview.hidden;
  let parts;
  if (!preview.hidden) {
    parts = [["↵", action], [`${MOD}↵`, copy], ["Space", t("popup.hint.closePreview")]];
  } else if (formatted) {
    parts = [["↵", t(paste ? "popup.hint.pasteFormatted" : "popup.hint.copyFormatted")], [`${MOD}↵`, copy]];
  } else if (inList) {
    parts = [["↑↓", t("popup.hint.select")], ["↵", action], ["Space", t("popup.hint.preview")], ["P", t("popup.hint.pin")]];
  } else {
    parts = [["↓", t("popup.hint.browse")], ["↵", action], [`${MOD}1–9`, t(paste ? "popup.hint.quickPaste" : "popup.hint.quickCopy")]];
  }
  hints.replaceChildren(...hintSpans(parts));
  hintsExtra.hidden = !formatted;
  if (formatted) {
    hintsExtra.replaceChildren(
      ...hintSpans([
        ["⇧↵", t(paste ? "popup.hint.pastePlain" : "popup.hint.copyPlain")],
        ["Space", t("popup.hint.preview")],
      ]),
    );
  }
}

function render() {
  list.replaceChildren();
  renderEmptyState();
  renderHints();
  clearButton.hidden = entries.length === 0 && !search.value.trim();

  for (const [i, e] of entries.entries()) {
    const li = document.createElement("li");
    const isSelected = e.id === selectedId;
    li.id = `entry-${e.id}`;
    li.className = "entry" + (e.pinned ? " pinned" : "") + (isSelected ? " selected" : "");
    li.setAttribute("role", "option");
    li.setAttribute("aria-selected", String(isSelected));

    const ordinal = document.createElement("span");
    ordinal.className = "ordinal";
    ordinal.setAttribute("aria-hidden", "true");
    ordinal.textContent = i < 9 ? `${IS_MAC ? "⌘" : "^"}${i + 1}` : "";

    const body = document.createElement("div");
    body.className = "body";
    if (e.kind === "image") {
      li.classList.add("image-entry");
      const title = document.createElement("div");
      title.className = "text single";
      title.textContent = t("popup.entry.image");
      const dims = document.createElement("div");
      dims.className = "meta";
      dims.textContent = t("popup.entry.imageSize", { width: e.imageWidth, height: e.imageHeight });
      body.append(title, dims, metaLine(e, []));
      const summary = document.createElement("div");
      summary.className = "image-summary";
      summary.append(thumbnail(e), body);
      li.append(ordinal, summary);
    } else {
      const text = document.createElement("div");
      text.className = "text";
      text.textContent = e.preview.replace(/^\s+/, "") + (e.truncated ? "…" : "");
      const extra = [];
      if (e.hasFormatting) extra.push(t("popup.entry.formatted"));
      else if (e.truncated) extra.push(t("popup.entry.chars", { count: num(e.charCount) }));
      body.append(text, metaLine(e, extra));
      if (e.hasFormatting) li.title = t("popup.entry.formattedTitle");
      li.append(ordinal, body);
    }

    const pin = iconButton(
      "pin",
      e.pinned ? "pinFilled" : "pinOutline",
      t(e.pinned ? "popup.entry.unpin" : "popup.entry.pin"),
      () => togglePin(e),
    );
    pin.setAttribute("aria-pressed", String(e.pinned));
    const actions = document.createElement("div");
    actions.className = "actions";
    actions.append(pin, iconButton("delete", "trash", t("popup.entry.delete"), () => deleteEntry(e)));

    li.append(actions);
    li.addEventListener("click", (ev) => activate(e, { paste: canPaste(), plain: ev.shiftKey }));
    list.append(li);
  }

  if (selectedId !== null) {
    list.setAttribute("aria-activedescendant", `entry-${selectedId}`);
    document.getElementById(`entry-${selectedId}`)?.scrollIntoView({ block: "nearest" });
  } else {
    list.removeAttribute("aria-activedescendant");
  }
  fitWindow();
}

/** "Just now · Formatted · from Safari", with the pin badge first. */
function metaLine(e, extra) {
  const meta = document.createElement("div");
  meta.className = "meta";
  if (e.pinned) {
    const badge = document.createElement("span");
    badge.className = "pin-badge";
    badge.innerHTML = ICONS.pinFilled;
    badge.setAttribute("role", "img");
    badge.setAttribute("aria-label", t("popup.entry.pinned"));
    meta.append(badge);
  }
  const time = document.createElement("span");
  time.className = "fixed";
  time.textContent = [window.klippI18n.ago(e.lastUsedAt), ...extra].join(" · ");
  meta.append(time);
  if (e.sourceName) {
    const dot = document.createElement("span");
    dot.setAttribute("aria-hidden", "true");
    dot.textContent = "·";
    const source = document.createElement("span");
    source.className = "source";
    source.textContent = t("popup.entry.from", { name: e.sourceName });
    source.title = source.textContent;
    meta.append(dot, source);
  }
  return meta;
}

// Thumbnails are fetched once per entry and kept while the popup lives.
const thumbnails = new Map();
function thumbnail(e) {
  const img = document.createElement("img");
  img.className = "image-thumb";
  img.alt = "";
  img.width = 48;
  img.height = 48;
  const cached = thumbnails.get(e.id);
  if (cached) {
    img.src = cached;
  } else {
    invoke("entry_thumbnail", { id: e.id })
      .then((url) => {
        if (!url) return;
        thumbnails.set(e.id, url);
        img.src = url;
      })
      .catch(() => {});
  }
  return img;
}

/** Height the popup needs for its current content. */
function naturalHeight() {
  if (!setup.hidden) {
    const prev = setup.style.height;
    setup.style.height = "auto";
    const h = setup.scrollHeight;
    setup.style.height = prev;
    return h;
  }
  const outer = (el) => {
    if (el.hidden) return 0;
    const cs = getComputedStyle(el);
    return el.offsetHeight + parseFloat(cs.marginTop) + parseFloat(cs.marginBottom);
  };
  let content;
  if (entries.length) {
    const cs = getComputedStyle(list);
    content = parseFloat(cs.paddingTop) + parseFloat(cs.paddingBottom);
    for (const li of list.children) content += outer(li);
  } else {
    content = outer(empty) + outer(errorBox) + 24;
  }
  return (
    outer(document.querySelector("header")) +
    outer(banner) +
    content +
    outer($("update-strip")) +
    outer(document.querySelector("footer"))
  );
}

/** Sizes the window to its content: whenever the popup is closed (so it opens at
 * the right size) and once each time it opens. */
function fitWindow() {
  if (popupOpen && (awaitingList || !fitPending || !preview.hidden)) return;
  fitPending = false;
  invoke("fit_popup", { height: Math.min(LIST_MAX_HEIGHT, Math.ceil(naturalHeight())) }).catch(() => {});
}

function select(id, { focusList = false } = {}) {
  if (id !== selectedId) followTop = false;
  selectedId = id;
  render();
  if (focusList) list.focus();
}

function moveSelection(delta) {
  if (!entries.length) return;
  const current = selectedIndex();
  const next = Math.max(0, Math.min(entries.length - 1, (current < 0 ? 0 : current) + delta));
  select(entries[next].id);
}

function refresh() {
  const seq = ++refreshSeq;
  refreshing = (async () => {
    try {
      const result = await invoke("list_history", { query: search.value || null });
      if (seq !== refreshSeq) return; // a newer refresh already ran
      entries = result;
      awaitingList = false;
      if (followTop || !entries.some((e) => e.id === selectedId)) {
        selectedId = entries.length ? entries[0].id : null;
      }
      errorBox.hidden = true;
      render();
    } catch (err) {
      showError(err);
    }
  })();
  return refreshing;
}

// Searching scans every stored entry, so wait for a short pause in typing.
let searchTimer = null;
search.addEventListener("input", () => {
  selectedId = null;
  followTop = true;
  clearTimeout(searchTimer);
  searchTimer = setTimeout(() => {
    searchTimer = null;
    refresh();
  }, 150);
});

/** Waits until `entries` matches the search box: runs a pending search now and
 * waits for refreshes in flight, again if the query changed meanwhile. Returns
 * false if the popup opened or closed while waiting; the caller must then stop. */
async function settle() {
  const mine = session;
  for (;;) {
    if (searchTimer !== null) {
      clearTimeout(searchTimer);
      searchTimer = null;
      refresh();
    }
    const current = refreshing;
    await current;
    if (session !== mine) return false;
    if (current === refreshing && searchTimer === null) return true;
  }
}

// --- actions -------------------------------------------------------------------

/** Pastes (or with `paste: false`, only copies) entry `e`, with its original
 * formatting unless `plain`; the popup closes. */
async function activate(e, { paste, plain = false }) {
  if (!e || activating) return;
  activating = true;
  try {
    const reply = await invoke("paste_entry", { id: e.id, autoPaste: paste, plain });
    announce(t(String(reply).startsWith("pasting") ? "popup.announce.pasted" : "popup.announce.copied"));
  } catch (err) {
    showError(err);
  } finally {
    activating = false;
  }
}

function hidePopup() {
  invoke("hide_popup").catch(showError);
}

async function togglePin(e) {
  const pinned = !e.pinned;
  try {
    await invoke("set_pinned", { id: e.id, pinned });
    announce(t(pinned ? "popup.announce.pinned" : "popup.announce.unpinned"));
  } catch (err) {
    showError(err);
  }
}

async function deleteEntry(e) {
  const index = entries.findIndex((x) => x.id === e.id);
  const neighbour = entries[index + 1] ?? entries[index - 1];
  // Move the selection first: the list refreshes as soon as the entry is gone.
  const wasSelected = selectedId === e.id;
  if (wasSelected) {
    selectedId = neighbour ? neighbour.id : null;
    followTop = false;
  }
  try {
    const deleted = await invoke("delete_entry", { id: e.id });
    if (deleted) showToast(t("popup.toast.deleted"), true);
  } catch (err) {
    if (wasSelected) selectedId = e.id;
    showError(err);
    showToast(t("popup.toast.deleteFailed"), false);
  }
}

// --- undo toast ------------------------------------------------------------------

let toastTimer = null;

function showToast(text, withUndo) {
  clearTimeout(toastTimer);
  toastText.textContent = text;
  toastUndo.hidden = !withUndo;
  toast.querySelector("kbd").hidden = !withUndo;
  toast.hidden = false;
  document.body.classList.add("has-toast");
  announce(withUndo ? t("popup.toast.undoHint", { text, keys: `${MOD}Z` }) : text);
  toastTimer = setTimeout(hideToast, withUndo ? UNDO_MS : 1500);
}

function hideToast() {
  clearTimeout(toastTimer);
  toast.hidden = true;
  document.body.classList.remove("has-toast");
}

async function undoDelete() {
  try {
    const id = await invoke("undo_delete");
    selectedId = id;
    followTop = false;
    await refresh();
    showToast(t(entries.some((x) => x.id === id) ? "popup.toast.restored" : "popup.toast.restoredHidden"), false);
  } catch (err) {
    showToast(String(err), false);
  }
}

toastUndo.addEventListener("click", undoDelete);

// --- preview -------------------------------------------------------------------

let previewId = null;

async function openPreview(e) {
  if (!e) return;
  previewId = e.id;
  const mine = session;
  preview.hidden = false;
  list.hidden = true;
  empty.hidden = true;
  previewTitle.textContent = t(
    e.kind === "image" ? "popup.preview.image" : e.hasFormatting ? "popup.preview.formatted" : "popup.preview.text",
  );
  previewMeta.replaceChildren();
  previewBody.classList.remove("monospace", "actual-size");
  previewMono.setAttribute("aria-pressed", "false");
  previewBody.textContent = t("popup.preview.loading");
  previewMono.hidden = e.kind === "image";
  previewZoom.hidden = e.kind !== "image";
  renderHints();
  invoke("fit_popup", { height: PREVIEW_HEIGHT }).catch(() => {});
  preview.focus();
  try {
    const p = await invoke("entry_preview", { id: e.id });
    if (mine !== session || previewId !== e.id) return;
    const when = new Date(p.createdAt).toLocaleString(window.klippI18n.locale(), {
      dateStyle: "medium",
      timeStyle: "short",
    });
    const line1 = [p.sourceName ? t("popup.entry.from", { name: p.sourceName }) : null, when]
      .filter(Boolean)
      .join(" · ");
    const kindText =
      p.kind === "image"
        ? `${p.imageWidth}×${p.imageHeight} · PNG`
        : `${t("popup.preview.characters", { count: num(p.charCount) })} · ${t(
            p.hasFormatting ? "popup.preview.formattedKind" : "popup.preview.plainKind",
          )}`;
    const line2 = [kindText, e.pinned ? t("popup.entry.pinned") : null].filter(Boolean).join(" · ");
    previewMeta.replaceChildren(
      ...[line1, line2].map((line) => {
        const d = document.createElement("div");
        d.textContent = line;
        return d;
      }),
    );
    previewBody.replaceChildren();
    if (p.kind === "image" && p.image) {
      const img = document.createElement("img");
      img.className = "preview-image";
      img.alt = t("popup.preview.imageAlt", { width: p.imageWidth, height: p.imageHeight });
      img.src = p.image;
      previewBody.classList.toggle("actual-size", previewZoom.dataset.mode === "actual");
      previewBody.append(img);
    } else {
      if (p.hasFormatting) {
        const note = document.createElement("p");
        note.className = "preview-note";
        note.textContent = t("popup.preview.formattedNote");
        previewBody.append(note);
      }
      const text = document.createElement("div");
      text.className = "preview-text";
      text.textContent = p.text + (p.truncated ? "\n…" : "");
      previewBody.append(text);
    }
  } catch {
    if (mine === session) previewBody.textContent = t("popup.preview.failed");
  }
}

function closePreview() {
  if (preview.hidden) return;
  preview.hidden = true;
  previewId = null;
  list.hidden = false;
  fitPending = true;
  render();
  list.focus();
}

previewMono.addEventListener("click", () => {
  const on = previewBody.classList.toggle("monospace");
  previewMono.setAttribute("aria-pressed", String(on));
});
previewZoom.addEventListener("click", () => {
  const actual = previewZoom.dataset.mode !== "actual";
  previewZoom.dataset.mode = actual ? "actual" : "fit";
  previewZoom.textContent = actual ? t("popup.preview.fit") : "100%";
  previewBody.classList.toggle("actual-size", actual);
});

preview.addEventListener("keydown", (ev) => {
  if (ev.isComposing) return;
  const mod = IS_MAC ? ev.metaKey : ev.ctrlKey;
  const e = entries.find((x) => x.id === previewId);
  if (ev.key === " " && !mod) {
    closePreview();
  } else if (ev.key === "Enter" && !ev.repeat) {
    activate(e, { paste: canPaste() && !mod, plain: ev.shiftKey });
  } else if (mod && ev.key === "Backspace" && e) {
    closePreview();
    deleteEntry(e);
  } else {
    return;
  }
  ev.preventDefault();
  ev.stopPropagation();
});


// --- keyboard ------------------------------------------------------------------

// Shortcuts that work everywhere in the popup.
document.addEventListener(
  "keydown",
  async (ev) => {
    if (ev.isComposing) return;
    const mod = IS_MAC ? ev.metaKey : ev.ctrlKey;
    if (ev.key === "Escape") {
      ev.preventDefault();
      if (!preview.hidden) closePreview();
      else if (!confirmClear.hidden) closeConfirm();
      else hidePopup();
      return;
    }
    if (mod && ev.key === ",") {
      ev.preventDefault();
      invoke("open_settings").catch(showError);
      return;
    }
    if (mod && (ev.key === "z" || ev.key === "Z") && document.activeElement !== search) {
      ev.preventDefault();
      if (!toastUndo.hidden && !toast.hidden) undoDelete();
      return;
    }
    if (!preview.hidden) return;
    if (!setup.hidden || !confirmClear.hidden) return;
    if (mod && /^[1-9]$/.test(ev.key)) {
      ev.preventDefault();
      ev.stopPropagation();
      if (ev.repeat || !(await settle())) return;
      activate(entries[Number(ev.key) - 1], { paste: canPaste() });
    } else if (mod && ev.key === "Enter") {
      ev.preventDefault();
      ev.stopPropagation();
      if (ev.repeat || !(await settle())) return;
      activate(entries[selectedIndex()] ?? entries[0], { paste: false });
    }
  },
  true,
);

search.addEventListener("keydown", async (ev) => {
  if (ev.isComposing || ev.metaKey || ev.ctrlKey || ev.altKey) return;
  if (!preview.hidden) return;
  if (ev.key !== "ArrowDown" && ev.key !== "Enter") return;
  ev.preventDefault();
  if (ev.repeat && ev.key === "Enter") return;
  if (!(await settle()) || !entries.length) return;
  if (ev.key === "ArrowDown") {
    if (selectedId === null) selectedId = entries[0].id;
    select(selectedId, { focusList: true });
  } else {
    // Type to filter, then Enter acts on the highlighted (by default the first) match.
    activate(entries[selectedIndex()] ?? entries[0], { paste: canPaste(), plain: ev.shiftKey });
  }
});

list.addEventListener("keydown", (ev) => {
  if (ev.isComposing) return;
  const mod = IS_MAC ? ev.metaKey : ev.ctrlKey;
  const current = entries[selectedIndex()];
  if (mod && ev.key === "Backspace") {
    if (current) deleteEntry(current);
    ev.preventDefault();
    return;
  }
  if (ev.metaKey || ev.ctrlKey) return;
  switch (ev.key) {
    case "ArrowDown":
      moveSelection(1);
      break;
    case "ArrowUp":
      if (selectedIndex() <= 0) search.focus();
      else moveSelection(-1);
      break;
    case "PageDown":
      moveSelection(PAGE);
      break;
    case "PageUp":
      moveSelection(-PAGE);
      break;
    case "Home":
      moveSelection(-entries.length);
      break;
    case "End":
      moveSelection(entries.length);
      break;
    case "Enter":
      if (!ev.repeat) activate(current, { paste: canPaste(), plain: ev.shiftKey });
      break;
    case " ":
      openPreview(current);
      break;
    case "p":
    case "P":
      if (current && !ev.altKey) togglePin(current);
      break;
    case "Delete":
      if (current) deleteEntry(current);
      break;
    case "Backspace":
      // Edits the search rather than deleting an entry by accident.
      search.focus();
      search.value = search.value.slice(0, -1);
      search.dispatchEvent(new Event("input"));
      break;
    default:
      // Any other printable key starts a search, keeping the character typed.
      if (ev.key.length === 1 && !ev.altKey) {
        search.focus();
        search.value += ev.key;
        search.dispatchEvent(new Event("input"));
        break;
      }
      return;
  }
  ev.preventDefault();
});

list.addEventListener("focus", renderHints);
list.addEventListener("blur", renderHints);
search.addEventListener("focus", renderHints);

// --- clear ---------------------------------------------------------------------

async function openConfirm() {
  let n;
  try {
    n = await invoke("count_unpinned");
  } catch (err) {
    showError(err);
    return;
  }
  $("confirm-text").textContent = t(n === 1 ? "popup.clear.confirm.one" : "popup.clear.confirm.other", { count: num(n) });
  $("confirm-ok").textContent = t("popup.clear.okCount", { count: num(n) });
  $("confirm-ok").disabled = n === 0;
  footerNormal.hidden = true;
  confirmClear.hidden = false;
  $("confirm-cancel").focus();
}

function closeConfirm() {
  confirmClear.hidden = true;
  footerNormal.hidden = false;
}

clearButton.addEventListener("click", openConfirm);
$("confirm-cancel").addEventListener("click", () => {
  closeConfirm();
  search.focus();
});
$("confirm-ok").addEventListener("click", async () => {
  closeConfirm();
  try {
    const removed = await invoke("clear_history", { keepPinned: true });
    announce(t(removed === 1 ? "popup.announce.cleared.one" : "popup.announce.cleared.other", { count: num(removed) }));
  } catch (err) {
    showError(err);
  }
  search.focus();
});

// --- status: setup, problems, permission, pause --------------------------------

function bannerItem(title, sub, action) {
  const item = document.createElement("div");
  item.className = "banner-item";
  const copy = document.createElement("div");
  copy.className = "banner-copy";
  const heading = document.createElement("div");
  heading.className = "banner-title";
  heading.textContent = title;
  copy.append(heading);
  if (sub) {
    const s = document.createElement("div");
    s.className = "banner-sub";
    s.textContent = sub;
    copy.append(s);
  }
  item.append(copy);
  if (action) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "banner-action";
    b.textContent = action.label;
    b.addEventListener("click", action.run);
    item.append(b);
  }
  return item;
}

const openSettings = () => invoke("open_accessibility_settings").catch(showError);

function renderStatus() {
  const st = appStatus;
  const root = document.documentElement;
  root.dataset.platform = st.platform;
  root.classList.toggle("reduce-transparency", Boolean(st.reduceTransparency));

  const needsSetup = st.platform === "macos" && !st.canPaste && !copyOnlyChosen();
  setup.hidden = !needsSetup;
  historyView.hidden = needsSetup;

  const warnings = st.problems.map((p) => bannerItem(p));
  if (st.needsAccessibility) {
    warnings.push(
      bannerItem(t("popup.banner.pasteFailed"), t("popup.banner.pasteFailedSub", { paste: `${MOD}V` }), {
        label: t("popup.banner.enable"),
        run: openSettings,
      }),
    );
  }
  const notes = [];
  if (st.paused) {
    notes.push(
      bannerItem(t("popup.banner.paused"), t("popup.banner.pausedSub"), {
        label: t("popup.banner.resume"),
        run: () => invoke("set_recording_paused", { paused: false }).catch(showError),
      }),
    );
  } else if (!st.recording && st.problems.length === 0) {
    notes.push(bannerItem(t("popup.banner.recordingOff")));
  }
  if (st.platform === "macos" && !st.canPaste && !st.needsAccessibility) {
    notes.push(
      bannerItem(t("popup.banner.autoPasteOff"), t("popup.banner.autoPasteOffMac", { paste: `${MOD}V` }), {
        label: t("popup.banner.enable"),
        run: openSettings,
      }),
    );
  } else if (st.platform === "linux" && !st.canPaste) {
    notes.push(bannerItem(t("popup.banner.autoPasteOff"), t("popup.banner.autoPasteOffLinux")));
  }
  const items = warnings.length ? warnings : notes;
  banner.classList.toggle("warning", warnings.length > 0);
  banner.replaceChildren(...items);
  banner.hidden = items.length === 0;
  renderHints();
}

// The static markup is translated once, from the first status; a later change of
// language reloads the page ("language-changed").
let languageApplied = false;
function applyLanguage(language) {
  if (languageApplied) return;
  languageApplied = true;
  window.klippI18n.setLanguage(language);
  window.klippI18n.apply();
  // The update notice may have been drawn before the language was known.
  renderUpdateStrip();
}

let statusLoaded = false;
async function showStatus() {
  try {
    appStatus = await invoke("app_status");
    applyLanguage(appStatus.language);
    // The popup may have been opened before this script was listening for
    // "popup-opened" (at launch); take the real state from the app once.
    if (!statusLoaded) {
      statusLoaded = true;
      popupOpen = Boolean(appStatus.popupOpen);
    }
    renderStatus();
    render();
  } catch (err) {
    showError(err);
  }
}

$("setup-open").addEventListener("click", openSettings);
// After an update or reinstall, System Settings may keep an entry for the old
// copy of Klipp that no longer applies: clear it and ask again.
$("setup-reset").addEventListener("click", () => invoke("reset_accessibility").catch(showError));
$("setup-skip").addEventListener("click", () => {
  try {
    localStorage.setItem(COPY_ONLY_KEY, "1");
  } catch {
    // Storage unavailable: the choice lasts until the popup reloads.
  }
  renderStatus();
  fitPending = true;
  render();
  search.focus();
});

// --- start ---------------------------------------------------------------------

// --- update needs the user --------------------------------------------------------

// An update waits for the user (found with automatic updates off, or a package
// that needs a password): say so above the footer. Hiding it lasts for that
// version and state; the menu-bar dot and Settings still show it.
const UPDATE_HIDDEN_KEY = "klipp.updateHidden";
let updateStatus = null;

function updateNoticeId(s) {
  return s && (s.state === "available" || s.state === "downloaded") ? `${s.state}:${s.version}` : null;
}

function renderUpdateStrip() {
  const id = updateNoticeId(updateStatus);
  let hidden = null;
  try {
    hidden = localStorage.getItem(UPDATE_HIDDEN_KEY);
  } catch {
    // Storage unavailable: the notice shows until the update is handled.
  }
  const strip = $("update-strip");
  const show = id !== null && hidden !== id;
  if (show) {
    const key = updateStatus.state === "available" ? "popup.update.available" : "popup.update.downloaded";
    $("update-strip-text").textContent = t(key, { version: updateStatus.version });
    $("update-strip-action").textContent = t("popup.update.install");
  }
  if (strip.hidden !== !show) {
    strip.hidden = !show;
    fitPending = true;
    fitWindow();
  }
}

$("update-strip-action").addEventListener("click", () => invoke("update_action").catch(showError));
$("update-strip-dismiss").addEventListener("click", () => {
  try {
    localStorage.setItem(UPDATE_HIDDEN_KEY, updateNoticeId(updateStatus) ?? "");
  } catch {
    // Storage unavailable: hide it for now anyway.
  }
  $("update-strip").hidden = true;
  fitPending = true;
  fitWindow();
});
listen("update-status", (ev) => {
  updateStatus = ev.payload;
  renderUpdateStrip();
});
invoke("update_status")
  .then((s) => {
    updateStatus = s;
    renderUpdateStrip();
  })
  .catch(() => {});

listen("history-changed", refresh);
listen("language-changed", () => location.reload());
listen("status-changed", showStatus);
// Each time the popup opens: fresh search, newest entry selected, typing goes to search.
listen("popup-opened", () => {
  session += 1;
  popupOpen = true;
  fitPending = true;
  activating = false;
  search.value = "";
  // Results of an old search must not be acted on before the fresh list arrives.
  entries = [];
  awaitingList = true;
  selectedId = null;
  followTop = true;
  errorBox.hidden = true;
  closeConfirm();
  refresh();
  showStatus();
  search.focus();
});
listen("confirm-clear", () => {
  if (setup.hidden) openConfirm();
});
listen("popup-closed", () => {
  session += 1;
  popupOpen = false;
  if (!preview.hidden) {
    preview.hidden = true;
    list.hidden = false;
    previewId = null;
  }
  // Prepare for next time: newest first, and the right size before it opens.
  search.value = "";
  followTop = true;
  refresh();
});
// Coming back from System Settings: pick up a newly granted permission.
window.addEventListener("focus", showStatus);
setInterval(() => {
  if (popupOpen) render(); // keep "… ago" fresh
}, 60_000);
showStatus().then(refresh);
