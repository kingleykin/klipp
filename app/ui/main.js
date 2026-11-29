// Klipp history window.
// Entry text is clipboard content: it is only ever inserted with textContent, never as HTML.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

// The glass look needs macOS; everything else gets the solid styling (see style.css).
document.documentElement.dataset.platform = /Mac OS X|Macintosh/.test(navigator.userAgent) ? "macos" : "linux";

const search = document.getElementById("search");
const list = document.getElementById("list");
const empty = document.getElementById("empty");
const errorBox = document.getElementById("error");
const clearButton = document.getElementById("clear");
const status = document.getElementById("status");
const banner = document.getElementById("banner");

const PAGE = 5;
const ICONS = {
  pin: '<svg viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"><path d="M10.2 1.3a1 1 0 0 1 1.4 0l3.1 3.1a1 1 0 0 1 0 1.4l-.7.7a1 1 0 0 1-1 .25L10.4 8.9l.3 2.9a1 1 0 0 1-.29.8l-.7.7a.5.5 0 0 1-.7 0L6.2 10.5 2.6 14.1a.5.5 0 0 1-.7-.7l3.6-3.6-2.8-2.8a.5.5 0 0 1 0-.7l.7-.7a1 1 0 0 1 .8-.29l2.9.3 2.15-2.6a1 1 0 0 1 .25-1z"/></svg>',
  delete: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8"/></svg>',
};

let entries = [];
let selectedId = null;
// Until the user picks an entry, the newest one stays selected, like Win+V.
let followTop = true;
let refreshSeq = 0;

function announce(text) {
  status.textContent = text;
}

function showError(err) {
  errorBox.textContent = String(err);
  errorBox.hidden = false;
}

function usedAgo(ms) {
  const s = Math.max(0, Math.round((Date.now() - ms) / 1000));
  if (s < 60) return "Used just now";
  if (s < 3600) return `Used ${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `Used ${Math.floor(s / 3600)} h ago`;
  return `Used ${new Date(ms).toLocaleDateString()}`;
}

function selectedIndex() {
  return entries.findIndex((e) => e.id === selectedId);
}

function iconButton(kind, label, onClick) {
  const b = document.createElement("button");
  b.type = "button";
  b.className = `icon-button ${kind}`;
  b.tabIndex = -1; // keyboard users use P / Delete on the list instead
  b.setAttribute("aria-label", label);
  b.title = label;
  b.innerHTML = ICONS[kind]; // static markup from ICONS, never entry content
  b.addEventListener("click", (ev) => {
    ev.stopPropagation();
    onClick();
  });
  return b;
}

function renderEmptyState() {
  const query = search.value.trim();
  const show = entries.length === 0;
  empty.hidden = !show;
  if (!show) return;
  const [title, sub] = empty.children;
  if (query) {
    title.textContent = `No results for “${query}”`;
    sub.textContent = "Try a different search.";
  } else {
    title.textContent = "Your clipboard history starts here";
    sub.textContent = "Copy some text and it will show up in this list.";
  }
}

function render() {
  list.replaceChildren();
  renderEmptyState();

  for (const e of entries) {
    const li = document.createElement("li");
    const isSelected = e.id === selectedId;
    li.id = `entry-${e.id}`;
    li.className = "entry" + (e.pinned ? " pinned" : "") + (isSelected ? " selected" : "");
    li.setAttribute("role", "option");
    li.setAttribute("aria-selected", String(isSelected));

    const text = document.createElement("div");
    text.className = "text";
    text.textContent = e.preview.replace(/^\s+/, "") + (e.truncated ? "…" : "");

    const meta = document.createElement("div");
    meta.className = "meta";
    if (e.pinned) {
      const badge = document.createElement("span");
      badge.className = "pin-badge";
      badge.innerHTML = ICONS.pin;
      badge.setAttribute("role", "img");
      badge.setAttribute("aria-label", "Pinned");
      meta.append(badge);
    }
    meta.append(`${usedAgo(e.lastUsedAt)} · ${e.charCount.toLocaleString()} chars`);

    const body = document.createElement("div");
    body.className = "body";
    body.append(text, meta);

    const pin = iconButton("pin", e.pinned ? "Unpin" : "Pin", () => togglePin(e));
    pin.setAttribute("aria-pressed", String(e.pinned));
    const actions = document.createElement("div");
    actions.className = "actions";
    actions.append(pin, iconButton("delete", "Delete", () => deleteEntry(e)));

    li.append(body, actions);
    li.addEventListener("click", () => select(e.id, { focusList: true }));
    list.append(li);
  }

  if (selectedId !== null) {
    list.setAttribute("aria-activedescendant", `entry-${selectedId}`);
    document.getElementById(`entry-${selectedId}`)?.scrollIntoView({ block: "nearest" });
  } else {
    list.removeAttribute("aria-activedescendant");
  }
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

async function refresh() {
  const seq = ++refreshSeq;
  try {
    const result = await invoke("list_history", { query: search.value || null });
    if (seq !== refreshSeq) return; // a newer refresh already ran
    entries = result;
    if (followTop || !entries.some((e) => e.id === selectedId)) {
      selectedId = entries.length ? entries[0].id : null;
    }
    errorBox.hidden = true;
    render();
  } catch (err) {
    showError(err);
  }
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
    if (selectedId === e.id) selectedId = neighbour ? neighbour.id : null;
    announce("Deleted");
  } catch (err) {
    showError(err);
  }
}

// --- keyboard -------------------------------------------------------------

// Searching scans every stored entry, so wait for a short pause in typing.
let searchTimer = null;
search.addEventListener("input", () => {
  selectedId = null;
  followTop = true;
  clearTimeout(searchTimer);
  searchTimer = setTimeout(refresh, 150);
});

search.addEventListener("keydown", (ev) => {
  if ((ev.key === "ArrowDown" || ev.key === "Enter") && entries.length) {
    if (selectedId === null) selectedId = entries[0].id;
    select(selectedId, { focusList: true });
    ev.preventDefault();
  } else if (ev.key === "Escape" && search.value) {
    search.value = "";
    refresh();
    ev.preventDefault();
  }
});

list.addEventListener("keydown", (ev) => {
  const current = entries[selectedIndex()];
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
    case "p":
    case "P":
      if (current && !ev.metaKey && !ev.ctrlKey && !ev.altKey) togglePin(current);
      else return;
      break;
    case "Delete":
    case "Backspace":
      if (current) deleteEntry(current);
      break;
    case "Escape":
      search.focus();
      break;
    default:
      // Any other printable key goes to the search box.
      if (ev.key.length === 1 && !ev.metaKey && !ev.ctrlKey && !ev.altKey) {
        search.focus();
      }
      return;
  }
  ev.preventDefault();
});

// --- clear ----------------------------------------------------------------

// Clearing needs a second, explicit click; Escape, leaving the button or 4 s cancel it.
let clearTimer = null;

function disarmClear() {
  clearTimeout(clearTimer);
  clearTimer = null;
  clearButton.classList.remove("armed");
  clearButton.textContent = "Clear unpinned…";
}

clearButton.addEventListener("click", async () => {
  if (clearTimer === null) {
    // Count all unpinned entries, not just the ones the current search shows:
    // clearing deletes all of them.
    let n;
    try {
      n = await invoke("count_unpinned");
    } catch (err) {
      showError(err);
      return;
    }
    const scope = search.value.trim() ? " (not just these results)" : "";
    clearButton.classList.add("armed");
    clearButton.textContent = `Delete all ${n} unpinned${scope}? Click again`;
    announce(`Click again to delete all ${n} unpinned entries${scope}. Pinned entries are kept.`);
    clearTimer = setTimeout(disarmClear, 4000);
    return;
  }
  disarmClear();
  try {
    const removed = await invoke("clear_history", { keepPinned: true });
    announce(`Deleted ${removed} entries`);
  } catch (err) {
    showError(err);
  }
});
clearButton.addEventListener("blur", disarmClear);
clearButton.addEventListener("keydown", (ev) => {
  if (ev.key === "Escape") disarmClear();
});

// --- problems (bad config, database errors) --------------------------------

async function showStatus() {
  try {
    const { recording, problems } = await invoke("app_status");
    const lines = [...problems];
    if (!recording && lines.length === 0) lines.push("Clipboard recording is off.");
    banner.replaceChildren(
      ...lines.map((line) => {
        const p = document.createElement("p");
        p.textContent = line;
        return p;
      }),
    );
    banner.hidden = lines.length === 0;
  } catch (err) {
    showError(err);
  }
}

// --- start ----------------------------------------------------------------

showStatus();
listen("history-changed", refresh);
setInterval(render, 60_000); // keep "Used … ago" fresh
refresh();
