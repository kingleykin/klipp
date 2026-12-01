// Klipp Settings window. Every change goes through a Rust command that applies and
// saves it; the page only shows what the app confirmed.
const { invoke } = window.__TAURI__.core;
const { t } = window.klippI18n;

const IS_MAC = /Mac OS X|Macintosh/.test(navigator.userAgent);
document.documentElement.dataset.platform = IS_MAC ? "macos" : "linux";
const PANE_KEY = "klipp.settingsPane";
const $ = (id) => document.getElementById(id);

let settings = null;

/** Numbers in the UI language, e.g. 10,000 or 10.000. */
function num(n) {
  return n.toLocaleString(window.klippI18n.locale());
}

/** `key` translated, or `fallback` when no dictionary has it. */
function tOr(key, fallback) {
  const text = t(key);
  return text === key ? fallback : text;
}

// --- navigation ------------------------------------------------------------------

function showPane(name) {
  for (const b of document.querySelectorAll(".settings-nav button")) {
    if (b.dataset.pane === name) b.setAttribute("aria-current", "page");
    else b.removeAttribute("aria-current");
  }
  for (const s of document.querySelectorAll("section[data-pane]")) s.hidden = s.dataset.pane !== name;
  try {
    localStorage.setItem(PANE_KEY, name);
  } catch {
    // Remembering the pane is only a convenience.
  }
}

for (const b of document.querySelectorAll(".settings-nav button")) {
  b.addEventListener("click", () => showPane(b.dataset.pane));
}

function say(id, text, error = false) {
  const el = $(id);
  el.textContent = text;
  el.classList.toggle("error", error);
}

let sayTimer = null;
function sayBriefly(id, text) {
  say(id, text);
  clearTimeout(sayTimer);
  sayTimer = setTimeout(() => say(id, ""), 2000);
}

// --- shortcuts -------------------------------------------------------------------

/** What a shortcut does, by its stable action id. */
const helpFor = (action) => tOr(`shortcut.help.${action}`, "");
/** The shortcut's name by its action id; the app's English label for an unknown id. */
const labelFor = (s) => tOr(`shortcut.label.${s.action}`, s.label);

// KeyboardEvent.code → Klipp key name. Codes do not depend on the keyboard layout.
function keyName(code) {
  let m;
  if ((m = /^Key([A-Z])$/.exec(code))) return m[1];
  if ((m = /^Digit([0-9])$/.exec(code))) return m[1];
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) return code;
  const named = {
    Space: "Space",
    Enter: "Enter",
    Tab: "Tab",
    Backspace: "Backspace",
    Delete: "Delete",
    Insert: "Insert",
    Home: "Home",
    End: "End",
    PageUp: "PageUp",
    PageDown: "PageDown",
    ArrowUp: "Up",
    ArrowDown: "Down",
    ArrowLeft: "Left",
    ArrowRight: "Right",
  };
  return named[code] ?? null;
}

function modifierSymbols(ev) {
  if (IS_MAC) {
    return (ev.ctrlKey ? "⌃" : "") + (ev.altKey ? "⌥" : "") + (ev.shiftKey ? "⇧" : "") + (ev.metaKey ? "⌘" : "");
  }
  return [ev.metaKey && "Super", ev.ctrlKey && "Ctrl", ev.altKey && "Alt", ev.shiftKey && "Shift"]
    .filter(Boolean)
    .join("+");
}

function spec(ev, key) {
  return [ev.metaKey && (IS_MAC ? "Cmd" : "Super"), ev.ctrlKey && "Ctrl", ev.altKey && "Alt", ev.shiftKey && "Shift", key]
    .filter(Boolean)
    .join("+");
}

let recording = null; // { action, button, helper, previous }

function stopRecording(restore) {
  if (!recording) return;
  const r = recording;
  recording = null;
  r.button.classList.remove("recording");
  if (restore) {
    r.button.textContent = r.previous ?? t("settings.shortcuts.record");
    r.button.classList.toggle("unassigned", !r.previous);
    r.helper.textContent = helpFor(r.action);
    r.helper.classList.remove("error");
  }
  invoke("suspend_shortcuts", { suspended: false }).catch(() => {});
}

async function startRecording(action, button, helper) {
  if (recording) stopRecording(true);
  recording = { action, button, helper, previous: button.classList.contains("unassigned") ? null : button.textContent };
  button.classList.add("recording");
  button.classList.remove("conflict", "saved", "unassigned");
  button.textContent = t("settings.shortcuts.press");
  helper.textContent = t("settings.shortcuts.recordingHelp");
  helper.classList.remove("error");
  await invoke("suspend_shortcuts", { suspended: true }).catch(() => {});
}

// Captures keys before anything else on the page (so ⌘W is recorded, not run).
document.addEventListener(
  "keydown",
  async (ev) => {
    if (!recording || ev.isComposing) return;
    ev.preventDefault();
    ev.stopPropagation();
    if (ev.repeat) return;
    if (ev.key === "Escape" && !ev.metaKey && !ev.ctrlKey && !ev.altKey && !ev.shiftKey) {
      stopRecording(true);
      return;
    }
    if (ev.key === "Tab" && !ev.metaKey && !ev.ctrlKey && !ev.altKey) {
      stopRecording(true);
      return;
    }
    const key = keyName(ev.code);
    const r = recording;
    if (!key) {
      // Only modifiers so far: show them live.
      const mods = modifierSymbols(ev);
      r.button.textContent = mods ? mods + (IS_MAC ? "…" : "+…") : t("settings.shortcuts.press");
      return;
    }
    recording = null;
    r.button.classList.remove("recording");
    r.button.textContent = modifierSymbols(ev) + (IS_MAC ? "" : "+") + key;
    r.helper.textContent = t("settings.shortcuts.checking");
    r.button.disabled = true;
    try {
      const shown = await invoke("set_shortcut", { action: r.action, keys: spec(ev, key) });
      r.button.textContent = shown ?? t("settings.shortcuts.record");
      r.button.classList.add("saved");
      r.helper.textContent = t("settings.saved");
      setTimeout(() => {
        r.button.classList.remove("saved");
        r.helper.textContent = helpFor(r.action);
      }, 2000);
    } catch (err) {
      r.button.classList.add("conflict");
      r.button.setAttribute("aria-invalid", "true");
      r.helper.textContent = String(err);
      r.helper.classList.add("error");
      setTimeout(() => {
        r.button.classList.remove("conflict");
        r.button.removeAttribute("aria-invalid");
        r.button.textContent = r.previous ?? t("settings.shortcuts.record");
        r.button.classList.toggle("unassigned", !r.previous);
      }, 2500);
    } finally {
      r.button.disabled = false;
      invoke("suspend_shortcuts", { suspended: false }).catch(() => {});
    }
  },
  true,
);

window.addEventListener("blur", () => stopRecording(true));

function renderSystemShortcuts() {
  // Wayland: the desktop owns global shortcuts; Klipp can only ask it to show them.
  const bound = new Map(settings.boundShortcuts);
  const rows = settings.shortcuts.map((s) => {
      const row = document.createElement("div");
      row.className = "row";
      const label = document.createElement("span");
      label.className = "row-label";
      label.textContent = labelFor(s);
      const keys = document.createElement("span");
      keys.className = "helper";
      keys.textContent =
        bound.get(s.action) ?? t(s.keys ? "settings.shortcuts.notSetUp" : "settings.shortcuts.notSet");
      row.append(label, keys);
      return row;
    });
  const note = document.createElement("p");
  note.className = "helper";
  note.style.padding = "12px";
  note.textContent = t("settings.shortcuts.waylandNote");
  const button = document.createElement("button");
  button.type = "button";
  button.className = "secondary";
  button.style.margin = "0 12px 12px";
  button.textContent = t(bound.size ? "settings.shortcuts.changeInSystem" : "settings.shortcuts.setUpInSystem");
  button.addEventListener("click", async () => {
    say("shortcuts-status", t("settings.shortcuts.opening"));
    try {
      await invoke("configure_system_shortcuts");
      say("shortcuts-status", "");
    } catch (err) {
      say("shortcuts-status", String(err), true);
    }
  });
  const extra = [];
  const toggleKeys = bound.get("toggle_history") ?? "";
  // Input methods see keys before the desktop's shortcuts while a text field
  // has focus, and some type a letter for Super combinations (the shortcut never
  // fires); combinations with Ctrl or Alt get through.
  const caught = /super|meta|logo/i.test(toggleKeys) && !/ctrl|control|primary|alt/i.test(toggleKeys);
  if (settings.inputMethod && caught) {
    const keys = toggleKeys;
    const warning = document.createElement("p");
    warning.className = "notice warning";
    warning.style.margin = "0 12px 12px";
    warning.textContent = t("settings.shortcuts.inputMethodWarning", { inputMethod: settings.inputMethod, keys });
    extra.push(warning);
  }
  $("shortcut-rows").replaceChildren(...rows, note, ...extra, button);
  $("restore-defaults").hidden = true;
}

function renderShortcuts() {
  if (settings.systemShortcuts) {
    renderSystemShortcuts();
    return;
  }
  const rows = settings.shortcuts.map((s) => {
    const row = document.createElement("div");
    row.className = "shortcut";
    const controls = document.createElement("div");
    controls.className = "shortcut-controls";
    const label = document.createElement("span");
    label.className = "row-label";
    label.textContent = labelFor(s);
    const button = document.createElement("button");
    button.type = "button";
    button.className = "recorder" + (s.keys ? "" : " unassigned");
    button.textContent = s.keys ?? t("settings.shortcuts.record");
    button.setAttribute("aria-label", t("settings.shortcuts.changeFor", { label: labelFor(s) }));
    const remove = document.createElement("button");
    remove.type = "button";
    remove.className = "remove";
    remove.textContent = t("settings.remove");
    remove.disabled = !s.keys;
    const helper = document.createElement("p");
    helper.className = "helper";
    helper.textContent = helpFor(s.action);
    button.addEventListener("click", () => startRecording(s.action, button, helper));
    remove.addEventListener("click", async () => {
      try {
        await invoke("set_shortcut", { action: s.action, keys: null });
        helper.textContent = t("settings.shortcuts.removed");
        await load();
      } catch (err) {
        helper.textContent = String(err);
        helper.classList.add("error");
      }
    });
    controls.append(label, button, remove);
    row.append(controls, helper);
    return row;
  });
  $("shortcut-rows").replaceChildren(...rows);
}

$("restore-defaults").addEventListener("click", async () => {
  try {
    await invoke("restore_default_shortcuts");
    await load();
    sayBriefly("shortcuts-status", t("settings.shortcuts.restored"));
  } catch (err) {
    say("shortcuts-status", String(err), true);
  }
});

// --- history ---------------------------------------------------------------------

const maxItems = $("max-items");
let pendingLimit = null;

function parseWhole(input, lo, hi) {
  const text = input.value.trim();
  if (!/^\d+$/.test(text)) return null;
  const n = Number(text);
  return n >= lo && n <= hi ? n : null;
}

async function commitLimit() {
  const n = parseWhole(maxItems, 1, settings.maxItemsLimit);
  if (n === null) {
    maxItems.setAttribute("aria-invalid", "true");
    say("history-status", t("settings.history.maxItemsInvalid", { max: num(settings.maxItemsLimit) }), true);
    return;
  }
  maxItems.removeAttribute("aria-invalid");
  if (n === settings.maxItems) return;
  const removes = await invoke("count_over_limit", { maxItems: n }).catch(() => 0);
  if (removes > 0) {
    pendingLimit = n;
    $("limit-confirm-title").textContent = t("settings.history.limitTitle", { count: num(n) });
    $("limit-confirm-text").textContent = t(
      removes === 1 ? "settings.history.limitText.one" : "settings.history.limitText.other",
      { count: num(removes) },
    );
    $("limit-ok").textContent = t("settings.history.limitOk", { count: num(n) });
    $("limit-confirm").hidden = false;
    $("limit-cancel").focus();
    return;
  }
  await saveLimit(n);
}

async function saveLimit(n) {
  try {
    await invoke("set_max_items", { maxItems: n });
    settings.maxItems = n;
    sayBriefly("history-status", t("settings.saved"));
  } catch (err) {
    say("history-status", String(err), true);
    maxItems.value = settings.maxItems;
  }
}

maxItems.addEventListener("keydown", (ev) => {
  if (ev.key === "Enter") commitLimit();
  if (ev.key === "Escape") {
    maxItems.value = settings.maxItems;
    maxItems.removeAttribute("aria-invalid");
    say("history-status", "");
  }
});
maxItems.addEventListener("blur", commitLimit);
$("limit-cancel").addEventListener("click", () => {
  $("limit-confirm").hidden = true;
  maxItems.value = settings.maxItems;
  pendingLimit = null;
});
$("limit-ok").addEventListener("click", async () => {
  $("limit-confirm").hidden = true;
  if (pendingLimit !== null) await saveLimit(pendingLimit);
  pendingLimit = null;
});

const poll = $("poll");
async function commitPoll() {
  const n = parseWhole(poll, 50, 5000);
  if (n === null) {
    poll.setAttribute("aria-invalid", "true");
    say("history-status", t("settings.history.pollInvalid"), true);
    return;
  }
  poll.removeAttribute("aria-invalid");
  if (n === settings.pollIntervalMs) return;
  try {
    await invoke("set_poll_interval", { ms: n });
    settings.pollIntervalMs = n;
    sayBriefly("history-status", t("settings.history.savedRestart"));
  } catch (err) {
    say("history-status", String(err), true);
  }
}
poll.addEventListener("keydown", (ev) => ev.key === "Enter" && commitPoll());
poll.addEventListener("blur", commitPoll);

// --- general ---------------------------------------------------------------------

$("language").addEventListener("change", async (ev) => {
  const wanted = ev.target.value;
  say("general-status", t("settings.saving"));
  try {
    const resolved = await invoke("set_language", { language: wanted });
    settings.languageSetting = wanted;
    sayBriefly("general-status", t("settings.saved"));
    // The app also sends "language-changed", which reloads every window; this
    // covers the case where that event does not reach this one.
    if (resolved !== window.klippI18n.language()) location.reload();
  } catch (err) {
    ev.target.value = settings.languageSetting ?? "auto";
    say("general-status", String(err), true);
  }
});

$("login").addEventListener("change", async (ev) => {
  const wanted = ev.target.checked;
  say("general-status", t("settings.saving"));
  try {
    const actual = await invoke("set_launch_at_login", { enabled: wanted });
    ev.target.checked = actual;
    sayBriefly("general-status", t("settings.saved"));
  } catch (err) {
    ev.target.checked = !wanted;
    say("general-status", String(err), true);
  }
});

// --- privacy ---------------------------------------------------------------------

function renderExcluded() {
  const box = $("excluded");
  if (!settings.excludedApps.length) {
    const empty = document.createElement("div");
    empty.className = "empty-state";
    const title = document.createElement("div");
    title.className = "title";
    title.textContent = t("settings.privacy.emptyTitle");
    const text = document.createElement("div");
    text.className = "helper";
    text.textContent = t("settings.privacy.emptyText");
    empty.append(title, text);
    box.replaceChildren(empty);
    return;
  }
  box.replaceChildren(
    ...settings.excludedApps.map((app) => {
      const row = document.createElement("div");
      row.className = "app-row";
      const names = document.createElement("div");
      names.className = "names";
      const name = document.createElement("div");
      name.textContent = app.name;
      names.append(name);
      if (app.name !== app.id) {
        const id = document.createElement("div");
        id.className = "id";
        id.textContent = app.id;
        names.append(id);
      }
      const remove = document.createElement("button");
      remove.type = "button";
      remove.className = "remove";
      remove.textContent = t("settings.remove");
      remove.addEventListener("click", async () => {
        try {
          await invoke("remove_excluded_app", { id: app.id });
          await load();
          sayBriefly("privacy-status", t("settings.privacy.removed", { name: app.name }));
        } catch (err) {
          say("privacy-status", String(err), true);
        }
      });
      row.append(names, remove);
      return row;
    }),
  );
}

let runningApps = null;

function renderRunning() {
  const q = $("app-search").value.trim().toLowerCase();
  const matches = (runningApps ?? []).filter((a) => !q || a.name.toLowerCase().includes(q) || a.id.toLowerCase().includes(q));
  const list = $("running");
  if (!matches.length) {
    const li = document.createElement("li");
    li.className = "helper";
    li.textContent =
      runningApps === null
        ? t("settings.privacy.finding")
        : runningApps.length
          ? t("settings.privacy.noMatches")
          : t("settings.privacy.cannotList", { tab: $("tab-manual").textContent });
    list.replaceChildren(li);
    return;
  }
  list.replaceChildren(
    ...matches.map((a) => {
      const li = document.createElement("li");
      const b = document.createElement("button");
      b.type = "button";
      const name = document.createElement("div");
      name.textContent = a.name;
      const id = document.createElement("div");
      id.className = "id";
      id.textContent = a.id;
      b.append(name, id);
      b.addEventListener("click", () => addApp(a.id));
      li.append(b);
      return li;
    }),
  );
}

async function addApp(id) {
  try {
    await invoke("add_excluded_app", { id });
    $("picker").hidden = true;
    await load();
    sayBriefly("privacy-status", t("settings.saved"));
  } catch (err) {
    say("privacy-status", String(err), true);
  }
}

function selectTab(manual) {
  $("tab-running").setAttribute("aria-selected", String(!manual));
  $("tab-manual").setAttribute("aria-selected", String(manual));
  $("picker-running").hidden = manual;
  $("picker-manual").hidden = !manual;
  (manual ? $("app-id") : $("app-search")).focus();
}

$("add-app").addEventListener("click", async () => {
  $("picker").hidden = false;
  selectTab(false);
  runningApps = null;
  renderRunning();
  runningApps = await invoke("running_apps").catch(() => []);
  renderRunning();
});
$("tab-running").addEventListener("click", () => selectTab(false));
$("tab-manual").addEventListener("click", () => selectTab(true));
$("app-search").addEventListener("input", renderRunning);
$("picker-cancel").addEventListener("click", () => ($("picker").hidden = true));
$("picker-add").addEventListener("click", () => addApp($("app-id").value));
$("app-id").addEventListener("keydown", (ev) => ev.key === "Enter" && addApp($("app-id").value));

// --- updates ---------------------------------------------------------------------

const UPDATE_TEXT = {
  idle: () => t("update.idle"),
  checking: () => t("update.checking"),
  upToDate: () => t("update.upToDate", { version: settings?.version ?? "" }),
  available: (s) => t("update.available", { version: s.version }),
  downloading: (s) =>
    t("update.downloading", { version: s.version, percent: s.percent == null ? "" : ` ${s.percent}%` }),
  downloaded: (s) => t("update.downloaded", { version: s.version }),
  installing: (s) => t("update.installing", { version: s.version }),
  installed: (s) => t("update.installed", { version: s.version }),
  failed: (s) => t("update.failed", { message: s.message }),
  unsupported: () => t("update.unsupported"),
};
// Dictionary keys of the button for each state; no entry means no button.
const UPDATE_BUTTON = {
  idle: "update.button.checkNow",
  upToDate: "update.button.checkNow",
  failed: "update.button.tryAgain",
  available: "update.button.install",
  downloaded: "update.button.install",
  installed: "update.button.restart",
};

function renderUpdate(status) {
  const general = document.querySelector('.settings-nav button[data-pane="general"]');
  const attention = status.state === "available" || status.state === "downloaded";
  general.classList.toggle("attention", attention);
  if (attention) general.setAttribute("aria-description", t("settings.nav.attention"));
  else general.removeAttribute("aria-description");
  $("update-text").textContent = (UPDATE_TEXT[status.state] ?? UPDATE_TEXT.idle)(status);
  $("update-text").classList.toggle("error", status.state === "failed");
  const label = UPDATE_BUTTON[status.state] && t(UPDATE_BUTTON[status.state]);
  $("update-action").hidden = !label;
  if (label) $("update-action").textContent = label;
  const unsupported = status.state === "unsupported";
  $("auto-update-row").hidden = unsupported;
  $("update-mac-note").hidden = unsupported || settings?.platform !== "macos";
}

async function loadUpdate() {
  renderUpdate(await invoke("update_status"));
}

$("update-action").addEventListener("click", () =>
  invoke("update_action").catch((err) => renderUpdate({ state: "failed", message: String(err) })),
);
$("auto-update").addEventListener("change", async (ev) => {
  const wanted = ev.target.checked;
  say("general-status", t("settings.saving"));
  try {
    ev.target.checked = await invoke("set_auto_update", { enabled: wanted });
    sayBriefly("general-status", t("settings.saved"));
  } catch (err) {
    ev.target.checked = !wanted;
    say("general-status", String(err), true);
  }
});
window.__TAURI__.event.listen("update-status", (ev) => renderUpdate(ev.payload));
window.__TAURI__.event.listen("language-changed", () => location.reload());

// --- about -----------------------------------------------------------------------

$("github").addEventListener("click", () => invoke("open_project_page").catch(() => {}));
$("reveal").addEventListener("click", () =>
  invoke("reveal_config").catch((err) => say("about-status", String(err), true)),
);

// --- start -----------------------------------------------------------------------

// The static markup is translated once, from the first settings; a later change of
// language reloads the window ("language-changed").
let languageApplied = false;
function applyLanguage(language) {
  if (languageApplied) return;
  languageApplied = true;
  window.klippI18n.setLanguage(language);
  window.klippI18n.apply();
}

async function load() {
  settings = await invoke("get_settings");
  applyLanguage(settings.language);
  document.documentElement.dataset.platform = settings.platform;
  $("readonly").hidden = settings.writable;
  $("language").value = settings.languageSetting ?? "auto";
  for (const el of document.querySelectorAll(".settings-pane input, .settings-pane button, .settings-pane select")) {
    if (!settings.writable && !["github", "reveal"].includes(el.id)) el.disabled = true;
  }
  renderShortcuts();
  maxItems.value = settings.maxItems;
  maxItems.max = settings.maxItemsLimit;
  poll.value = settings.pollIntervalMs;
  $("login").checked = settings.launchAtLogin;
  $("auto-update").checked = settings.autoUpdate;
  loadUpdate().catch(() => {});
  renderExcluded();
  $("version").textContent = t("settings.about.version", { version: settings.version });
  $("config-path").textContent = settings.configPath;
  $("reveal").textContent = t(settings.platform === "macos" ? "settings.about.showInFinder" : "settings.about.openFolder");
  const idName = t(settings.platform !== "macos" ? "settings.privacy.appId" : "settings.privacy.bundleId");
  $("tab-manual").textContent = idName;
  $("app-id-label").textContent = idName;
}

// The desktop may change shortcuts while Settings is open (Wayland): follow it.
window.__TAURI__.event.listen("status-changed", () => load().catch(() => {}));
window.addEventListener("focus", () => {
  if (!recording) load().catch(() => {});
});

let initialPane = "shortcuts";
try {
  initialPane = localStorage.getItem(PANE_KEY) || "shortcuts";
} catch {
  // Use the default pane.
}
showPane(initialPane);
load().catch((err) => say("shortcuts-status", String(err), true));
