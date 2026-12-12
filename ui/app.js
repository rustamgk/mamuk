// The shell: sidebar, Calendar/Tasks splitter and the settings page. The Google apps are separate
// webviews that the Rust side lays over this page.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const SIDEBAR = 64;
const SPLITTER = 8;
const $ = (s) => document.querySelector(s);

let state = null;

function render(next) {
  state = next;
  document.querySelectorAll(".tab").forEach((b) => {
    const active = b.dataset.tab === state.tab;
    b.classList.toggle("active", active);
    b.setAttribute("aria-current", active ? "page" : "false");
  });

  const badge = $(".badge");
  badge.hidden = !state.unread;
  badge.textContent = state.unread > 99 ? "99+" : String(state.unread);

  $(".settings").hidden = state.tab !== "settings";
  $(".splitter").hidden = state.tab !== "home";
  placeSplitter(state.settings.split);

  $("#autostart").checked = state.autostart;
  $("#closeToTray").checked = state.settings.closeToTray;
  $("#notifications").checked = state.settings.notifications;
  $("#version").textContent = state.version;
  if (!recording) $("#shortcut").value = state.settings.globalShortcut;
  const status = $("#defaultStatus");
  if (state.defaultMailApp) {
    status.innerHTML = '<span class="ok">Mamuk opens your email links.</span> Calendar links and <code>.ics</code> files can be set on the same Settings page.';
  }
}

// Same formula as mamuk_core::layout::compute.
function placeSplitter(split) {
  const top = Math.round((window.innerHeight - SPLITTER) * split);
  $(".splitter").style.top = `${top}px`;
}

async function switchTab(tab) {
  if (state && state.tab === tab) return;
  await invoke("switch_tab", { tab });
}

document.querySelectorAll(".tab").forEach((b) => b.addEventListener("click", () => switchTab(b.dataset.tab)));
$("#reload").addEventListener("click", () => invoke("reload_tab"));

// ---- Splitter -------------------------------------------------------------------------------
const splitter = $(".splitter");
let dragging = false;
let pending = null;

const splitAt = (clientY) => clientY / Math.max(1, window.innerHeight - SPLITTER);

splitter.addEventListener("pointerdown", (e) => {
  dragging = true;
  splitter.setPointerCapture(e.pointerId);
  splitter.classList.add("dragging");
});
splitter.addEventListener("pointermove", (e) => {
  if (!dragging) return;
  const split = splitAt(e.clientY - SPLITTER / 2);
  placeSplitter(Math.min(0.85, Math.max(0.2, split)));
  // One layout per frame is plenty.
  if (pending === null) {
    pending = requestAnimationFrame(() => {
      pending = null;
      invoke("set_split", { split, persist: false });
    });
  }
});
const endDrag = (e) => {
  if (!dragging) return;
  dragging = false;
  splitter.classList.remove("dragging");
  const split = Math.min(0.85, Math.max(0.2, splitAt(e.clientY - SPLITTER / 2)));
  state.settings.split = split;
  invoke("set_split", { split, persist: true });
};
splitter.addEventListener("pointerup", endDrag);
splitter.addEventListener("pointercancel", endDrag);
splitter.addEventListener("dblclick", () => invoke("set_split", { split: 0.55, persist: true }).then(refresh));
window.addEventListener("resize", () => state && placeSplitter(state.settings.split));

// ---- Settings -------------------------------------------------------------------------------
const setting = (id, key) =>
  $(id).addEventListener("change", async (e) => {
    try {
      render(await invoke("update_settings", { [key]: e.target.checked }));
    } catch (err) {
      e.target.checked = !e.target.checked;
      alert(`Could not change the setting: ${err}`);
    }
  });
setting("#autostart", "autostart");
setting("#closeToTray", "closeToTray");
setting("#notifications", "notifications");
$("#registerDefaults").addEventListener("click", () =>
  invoke("register_default_apps").catch((err) => alert(`Could not register Mamuk: ${err}`)),
);

// ---- Global shortcut ------------------------------------------------------------------------
// The box records a combination: modifiers plus the key's KeyboardEvent.code (KeyM, Digit1, F5).
// Rust checks and registers it (mamuk_core::hotkey) and returns the canonical form.
const shortcutBox = $("#shortcut");
const shortcutHint = $("#shortcutHint");
const hintText = shortcutHint.textContent;
let recording = false;

const modifiersOf = (e) =>
  [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Win"].filter(Boolean);
const keyName = (code) => code.replace(/^Key(?=.$)/, "").replace(/^Digit/, "");
const isModifier = (code) => /^(Control|Alt|Shift|Meta|OS)(Left|Right)?$/.test(code);

async function setShortcut(value) {
  try {
    render(await invoke("update_settings", { globalShortcut: value }));
    shortcutHint.textContent = hintText;
    shortcutHint.classList.remove("error");
  } catch (err) {
    shortcutHint.textContent = String(err);
    shortcutHint.classList.add("error");
    shortcutBox.value = state.settings.globalShortcut;
  }
}

shortcutBox.addEventListener("focus", () => {
  recording = true;
  shortcutBox.value = "";
  shortcutBox.placeholder = "Press keys…";
});
shortcutBox.addEventListener("blur", () => {
  recording = false;
  shortcutBox.placeholder = "Off";
  shortcutBox.value = state.settings.globalShortcut;
});
shortcutBox.addEventListener("keydown", (e) => {
  // Keep the keys away from the tab shortcuts below and from the page.
  e.preventDefault();
  e.stopPropagation();
  if (e.key === "Escape") return shortcutBox.blur();
  const mods = modifiersOf(e);
  if (isModifier(e.code)) {
    shortcutBox.value = mods.length ? `${mods.join("+")}+…` : "";
    return;
  }
  const combo = [...mods, keyName(e.code)].join("+");
  shortcutBox.blur();
  setShortcut(combo);
});
$("#shortcutOff").addEventListener("click", () => setShortcut(""));
$("#shortcutDefault").addEventListener("click", () => setShortcut("Alt+Shift+M"));

// ---- Keyboard -------------------------------------------------------------------------------
window.addEventListener("keydown", (e) => {
  if (!e.ctrlKey || e.altKey || e.shiftKey) return;
  const tab = { "1": "home", "2": "mail", "3": "keep", "4": "gemini" }[e.key];
  if (tab) {
    e.preventDefault();
    switchTab(tab);
  }
});

// Settings shown again: Default apps may have changed meanwhile.
window.addEventListener("focus", () => state && state.tab === "settings" && refresh());

async function refresh() {
  render(await invoke("get_state"));
}
listen("mamuk:state", (e) => render(e.payload));
refresh();
