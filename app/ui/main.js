// Klipp history popup.
//
// ↵ or a click pastes the selected entry into the app you were typing in (or copies it
// when Klipp may not paste), ⌘1–9 / Ctrl+1–9 paste entries 1–9, ⌘↵ / Ctrl+↵ only
// copies, Esc closes. Entry text is clipboard content: it is only ever inserted with
// textContent, never as HTML.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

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

const PAGE = 5;
const COPY_ONLY_KEY = "klipp.copyOnly";
const ICONS = {
  pinOutline:
    '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round" aria-hidden="true"><path d="M10.2 1.8l4 4-1.1.4-2.6 2.6.3 3-1 1-3-3-3.9 3.9-.6-.6 3.9-3.9-3-3 1-1 3 .3 2.6-2.6z"/></svg>',
  pinFilled:
    '<svg viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"><path d="M10.2 1.8l4 4-1.1.4-2.6 2.6.3 3-1 1-3-3-3.9 3.9-.6-.6 3.9-3.9-3-3 1-1 3 .3 2.6-2.6z"/></svg>',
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

function ago(ms) {
  const s = Math.max(0, Math.round((Date.now() - ms) / 1000));
  if (s < 60) return "Just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  if (s < 2 * 86400) return "Yesterday";
  return new Date(ms).toLocaleDateString();
}

function selectedIndex() {
  return entries.findIndex((e) => e.id === selectedId);
}

function toggleShortcut() {
  return appStatus.shortcuts.find((s) => s.action === "Show or hide history")?.keys;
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
    title.textContent = "No matches";
    sub.textContent = "Try a different word.";
  } else {
    const keys = toggleShortcut();
    title.textContent = "Nothing copied yet";
    sub.textContent = keys
      ? `Copy text with ${MOD}C. Open Klipp with ${keys} to paste it later.`
      : `Copy text with ${MOD}C, then open Klipp from the menu bar to paste it later.`;
  }
}

function renderHints() {
  const inList = document.activeElement === list;
  const action = canPaste() ? "Paste" : "Copy";
  const parts = inList
    ? [["↑↓", "Select"], ["↵", action], ["P", "Pin"], [`${MOD}⌫`, "Delete"]]
    : [["↓", "Browse"], ["↵", action], [`${MOD}1–9`, "Quick " + action.toLowerCase()]];
  hints.replaceChildren(
    ...parts.map(([key, label]) => {
      const span = document.createElement("span");
      span.className = "hint";
      const kbd = document.createElement("kbd");
      kbd.textContent = key;
      span.append(kbd, label);
      return span;
    }),
  );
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

    const text = document.createElement("div");
    text.className = "text";
    text.textContent = e.preview.replace(/^\s+/, "") + (e.truncated ? "…" : "");

    const meta = document.createElement("div");
    meta.className = "meta";
    if (e.pinned) {
      const badge = document.createElement("span");
      badge.className = "pin-badge";
      badge.innerHTML = ICONS.pinFilled;
      badge.setAttribute("role", "img");
      badge.setAttribute("aria-label", "Pinned");
      meta.append(badge);
    }
    meta.append(ago(e.lastUsedAt) + (e.truncated ? ` · ${e.charCount.toLocaleString()} chars` : ""));

    const body = document.createElement("div");
    body.className = "body";
    body.append(text, meta);

    const pin = iconButton("pin", e.pinned ? "pinFilled" : "pinOutline", e.pinned ? "Unpin" : "Pin", () =>
      togglePin(e),
    );
    pin.setAttribute("aria-pressed", String(e.pinned));
    const actions = document.createElement("div");
    actions.className = "actions";
    actions.append(pin, iconButton("delete", "trash", "Delete", () => deleteEntry(e)));

    li.append(ordinal, body, actions);
    li.addEventListener("click", () => activate(e, { paste: canPaste() }));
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
  return outer(document.querySelector("header")) + outer(banner) + content + outer(document.querySelector("footer"));
}

/** Sizes the window to its content: whenever the popup is closed (so it opens at
 * the right size) and once each time it opens. */
function fitWindow() {
  if (popupOpen && (awaitingList || !fitPending)) return;
  fitPending = false;
  invoke("fit_popup", { height: Math.ceil(naturalHeight()) }).catch(() => {});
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

/** Pastes (or with `paste: false`, only copies) entry `e`; the popup closes. */
async function activate(e, { paste }) {
  if (!e || activating) return;
  activating = true;
  try {
    const reply = await invoke("paste_entry", { id: e.id, autoPaste: paste });
    announce(String(reply).startsWith("pasting") ? "Pasted" : "Copied");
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
    announce(pinned ? "Pinned" : "Unpinned");
  } catch (err) {
    showError(err);
  }
}

async function deleteEntry(e) {
  const index = entries.findIndex((x) => x.id === e.id);
  const neighbour = entries[index + 1] ?? entries[index - 1];
  try {
    await invoke("delete_entry", { id: e.id });
    if (selectedId === e.id) {
      selectedId = neighbour ? neighbour.id : null;
      followTop = false;
    }
    announce("Deleted");
  } catch (err) {
    showError(err);
  }
}

// --- keyboard ------------------------------------------------------------------

// Shortcuts that work everywhere in the popup.
document.addEventListener(
  "keydown",
  async (ev) => {
    if (ev.isComposing) return;
    const mod = IS_MAC ? ev.metaKey : ev.ctrlKey;
    if (ev.key === "Escape") {
      ev.preventDefault();
      if (!confirmClear.hidden) closeConfirm();
      else hidePopup();
      return;
    }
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
  if (ev.key !== "ArrowDown" && ev.key !== "Enter") return;
  ev.preventDefault();
  if (ev.repeat && ev.key === "Enter") return;
  if (!(await settle()) || !entries.length) return;
  if (ev.key === "ArrowDown") {
    if (selectedId === null) selectedId = entries[0].id;
    select(selectedId, { focusList: true });
  } else {
    // Type to filter, then Enter acts on the highlighted (by default the first) match.
    activate(entries[selectedIndex()] ?? entries[0], { paste: canPaste() });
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
      if (!ev.repeat) activate(current, { paste: canPaste() });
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
  $("confirm-text").textContent = `Delete ${n} unpinned ${n === 1 ? "item" : "items"}? Pinned items stay.`;
  $("confirm-ok").textContent = `Clear ${n}`;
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
    announce(`Deleted ${removed} entries`);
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
  const t = document.createElement("div");
  t.className = "banner-title";
  t.textContent = title;
  copy.append(t);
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
      bannerItem("Couldn’t paste", `The entry is copied; press ${MOD}V. Klipp needs the Accessibility permission.`, {
        label: "Enable…",
        run: openSettings,
      }),
    );
  }
  const notes = [];
  if (st.paused) {
    notes.push(
      bannerItem("Recording paused", "New copies are not saved.", {
        label: "Resume",
        run: () => invoke("set_recording_paused", { paused: false }).catch(showError),
      }),
    );
  } else if (!st.recording && st.problems.length === 0) {
    notes.push(bannerItem("Recording is off"));
  }
  if (st.platform === "macos" && !st.canPaste && !st.needsAccessibility) {
    notes.push(bannerItem("Automatic paste is off", `↵ copies · paste with ${MOD}V`, { label: "Enable…", run: openSettings }));
  }
  const items = warnings.length ? warnings : notes;
  banner.classList.toggle("warning", warnings.length > 0);
  banner.replaceChildren(...items);
  banner.hidden = items.length === 0;
  renderHints();
}

let statusLoaded = false;
async function showStatus() {
  try {
    appStatus = await invoke("app_status");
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

listen("history-changed", refresh);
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
listen("popup-closed", () => {
  session += 1;
  popupOpen = false;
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
