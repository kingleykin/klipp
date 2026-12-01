// Klipp Settings window. Every change goes through a Rust command that applies and
// saves it; the page only shows what the app confirmed.
const { invoke } = window.__TAURI__.core;

const IS_MAC = /Mac OS X|Macintosh/.test(navigator.userAgent);
document.documentElement.dataset.platform = IS_MAC ? "macos" : "linux";
const PANE_KEY = "klipp.settingsPane";
const $ = (id) => document.getElementById(id);

let settings = null;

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

const HELP = {
  toggle_history: "Open or close the history popup.",
  paste_plain_last: "Paste the newest entry as plain text without opening history.",
  pause_recording: "Stop or resume saving new copies.",
  clear_history: "Ask before clearing. Pinned items stay.",
};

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
    r.button.textContent = r.previous ?? "Record shortcut";
    r.button.classList.toggle("unassigned", !r.previous);
    r.helper.textContent = HELP[r.action];
    r.helper.classList.remove("error");
  }
  invoke("suspend_shortcuts", { suspended: false }).catch(() => {});
}

async function startRecording(action, button, helper) {
  if (recording) stopRecording(true);
  recording = { action, button, helper, previous: button.classList.contains("unassigned") ? null : button.textContent };
  button.classList.add("recording");
  button.classList.remove("conflict", "saved", "unassigned");
  button.textContent = "Press shortcut…";
  helper.textContent = "Esc cancels · Klipp shortcuts are temporarily off.";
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
      r.button.textContent = mods ? mods + (IS_MAC ? "…" : "+…") : "Press shortcut…";
      return;
    }
    recording = null;
    r.button.classList.remove("recording");
    r.button.textContent = modifierSymbols(ev) + (IS_MAC ? "" : "+") + key;
    r.helper.textContent = "Checking shortcut…";
    r.button.disabled = true;
    try {
      const shown = await invoke("set_shortcut", { action: r.action, keys: spec(ev, key) });
      r.button.textContent = shown ?? "Record shortcut";
      r.button.classList.add("saved");
      r.helper.textContent = "Saved";
      setTimeout(() => {
        r.button.classList.remove("saved");
        r.helper.textContent = HELP[r.action];
      }, 2000);
    } catch (err) {
      r.button.classList.add("conflict");
      r.button.setAttribute("aria-invalid", "true");
      r.helper.textContent = String(err);
      r.helper.classList.add("error");
      setTimeout(() => {
        r.button.classList.remove("conflict");
        r.button.removeAttribute("aria-invalid");
        r.button.textContent = r.previous ?? "Record shortcut";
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
      label.textContent = s.label;
      const keys = document.createElement("span");
      keys.className = "helper";
      keys.textContent = bound.get(s.action) ?? (s.keys ? "Not set up yet" : "Not set");
      row.append(label, keys);
      return row;
    });
  const note = document.createElement("p");
  note.className = "helper";
  note.style.padding = "12px";
  note.textContent =
    "On Wayland your desktop manages global shortcuts. It asked you to confirm Klipp's the first time; change them there.";
  const button = document.createElement("button");
  button.type = "button";
  button.className = "secondary";
  button.style.margin = "0 12px 12px";
  button.textContent = bound.size ? "Change in System Settings…" : "Set Up in System Settings…";
  button.addEventListener("click", async () => {
    say("shortcuts-status", "Opening…");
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
    warning.textContent =
      `Your input method (${settings.inputMethod}) may catch ${keys} while you type in a text field. ` +
      "Some input methods, Vietnamese ones for example, then type a letter and the history does not open. " +
      "Switch to your plain keyboard layout (Super+Space) first, or set a shortcut with Alt or Ctrl, such as Super+Alt+V, in System Settings.";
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
    label.textContent = s.label;
    const button = document.createElement("button");
    button.type = "button";
    button.className = "recorder" + (s.keys ? "" : " unassigned");
    button.textContent = s.keys ?? "Record shortcut";
    button.setAttribute("aria-label", `Change shortcut for ${s.label}`);
    const remove = document.createElement("button");
    remove.type = "button";
    remove.className = "remove";
    remove.textContent = "Remove";
    remove.disabled = !s.keys;
    const helper = document.createElement("p");
    helper.className = "helper";
    helper.textContent = HELP[s.action] ?? "";
    button.addEventListener("click", () => startRecording(s.action, button, helper));
    remove.addEventListener("click", async () => {
      try {
        await invoke("set_shortcut", { action: s.action, keys: null });
        helper.textContent = "Shortcut removed.";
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
    sayBriefly("shortcuts-status", "Default shortcuts restored.");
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
    say("history-status", "Enter a whole number from 1 to 10,000.", true);
    return;
  }
  maxItems.removeAttribute("aria-invalid");
  if (n === settings.maxItems) return;
  const removes = await invoke("count_over_limit", { maxItems: n }).catch(() => 0);
  if (removes > 0) {
    pendingLimit = n;
    $("limit-confirm-title").textContent = `Keep ${n.toLocaleString()} unpinned items?`;
    $("limit-confirm-text").textContent =
      `This removes ${removes.toLocaleString()} older ${removes === 1 ? "item" : "items"}. Pinned items stay.`;
    $("limit-ok").textContent = `Keep ${n.toLocaleString()}`;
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
    sayBriefly("history-status", "Saved");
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
    say("history-status", "Enter a whole number from 50 to 5,000.", true);
    return;
  }
  poll.removeAttribute("aria-invalid");
  if (n === settings.pollIntervalMs) return;
  try {
    await invoke("set_poll_interval", { ms: n });
    settings.pollIntervalMs = n;
    sayBriefly("history-status", "Saved. Applies after Klipp restarts.");
  } catch (err) {
    say("history-status", String(err), true);
  }
}
poll.addEventListener("keydown", (ev) => ev.key === "Enter" && commitPoll());
poll.addEventListener("blur", commitPoll);

// --- general ---------------------------------------------------------------------

$("login").addEventListener("change", async (ev) => {
  const wanted = ev.target.checked;
  say("general-status", "Saving…");
  try {
    const actual = await invoke("set_launch_at_login", { enabled: wanted });
    ev.target.checked = actual;
    sayBriefly("general-status", "Saved");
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
    const t = document.createElement("div");
    t.className = "title";
    t.textContent = "No excluded apps";
    const s = document.createElement("div");
    s.className = "helper";
    s.textContent = "Add an app to keep its copies out of history.";
    empty.append(t, s);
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
      remove.textContent = "Remove";
      remove.addEventListener("click", async () => {
        try {
          await invoke("remove_excluded_app", { id: app.id });
          await load();
          sayBriefly("privacy-status", `${app.name} can now be recorded.`);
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
        ? "Finding running apps…"
        : runningApps.length
          ? "No matching apps"
          : "Running apps can't be listed here. Use the App ID tab.";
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
    sayBriefly("privacy-status", "Saved");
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
  idle: () => "Klipp checks for updates every few hours.",
  checking: () => "Checking for updates…",
  upToDate: () => `Klipp ${settings?.version ?? ""} is up to date.`,
  available: (s) => `Klipp ${s.version} is available.`,
  downloading: (s) => `Downloading Klipp ${s.version}…${s.percent == null ? "" : ` ${s.percent}%`}`,
  downloaded: (s) => `Klipp ${s.version} is ready to install. Installing asks for your password.`,
  installing: (s) => `Installing Klipp ${s.version}…`,
  installed: (s) => `Klipp ${s.version} is installed. Klipp restarts into it when you are not using it.`,
  failed: (s) => `The last update did not work: ${s.message}`,
  unsupported: () => "This copy of Klipp was not installed from a release, so it cannot update itself.",
};
const UPDATE_BUTTON = {
  idle: "Check Now",
  upToDate: "Check Now",
  failed: "Try Again",
  available: "Install and Restart",
  downloaded: "Install and Restart",
  installed: "Restart Now",
};

function renderUpdate(status) {
  $("update-text").textContent = (UPDATE_TEXT[status.state] ?? UPDATE_TEXT.idle)(status);
  $("update-text").classList.toggle("error", status.state === "failed");
  const label = UPDATE_BUTTON[status.state];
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
  say("general-status", "Saving…");
  try {
    ev.target.checked = await invoke("set_auto_update", { enabled: wanted });
    sayBriefly("general-status", "Saved");
  } catch (err) {
    ev.target.checked = !wanted;
    say("general-status", String(err), true);
  }
});
window.__TAURI__.event.listen("update-status", (ev) => renderUpdate(ev.payload));

// --- about -----------------------------------------------------------------------

$("github").addEventListener("click", () => invoke("open_project_page").catch(() => {}));
$("reveal").addEventListener("click", () =>
  invoke("reveal_config").catch((err) => say("about-status", String(err), true)),
);

// --- start -----------------------------------------------------------------------

async function load() {
  settings = await invoke("get_settings");
  document.documentElement.dataset.platform = settings.platform;
  $("readonly").hidden = settings.writable;
  for (const el of document.querySelectorAll(".settings-pane input, .settings-pane button")) {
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
  $("version").textContent = `Version ${settings.version}`;
  $("config-path").textContent = settings.configPath;
  $("reveal").textContent = settings.platform === "macos" ? "Show in Finder" : "Open folder";
  const linux = settings.platform !== "macos";
  $("tab-manual").textContent = linux ? "App ID" : "Bundle ID";
  $("app-id-label").textContent = linux ? "App ID" : "Bundle ID";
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
