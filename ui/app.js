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

// ---- Keyboard -------------------------------------------------------------------------------
window.addEventListener("keydown", (e) => {
  if (!e.ctrlKey || e.altKey || e.shiftKey) return;
  const tab = { "1": "home", "2": "mail", "3": "keep" }[e.key];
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
