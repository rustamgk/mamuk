// Injected into every Google page Mamuk hosts, before the page's own scripts run.
//
// 1. Replaces the Web Notifications API so Gmail's new-mail alerts and Calendar's event reminders
//    become native Windows toasts. Clicking a toast calls the page's own onclick handler, which
//    opens the message or event, exactly as in a browser.
// 2. On Gmail, reports the inbox unread count for the taskbar badge and the tray tooltip.
// 3. Links that leave Google (in a message, a note or an event) are handed to the app, which opens
//    them in the default browser. Gmail opens them through script windows that WebView2 does not
//    always report, so the click itself is taken.
(() => {
  if (window.top !== window || window.__mamuk) return;

  const invoke = (cmd, args) => {
    const ipc = window.__TAURI_INTERNALS__;
    if (ipc) ipc.invoke(cmd, args).catch(() => {});
  };

  // ---- Notifications --------------------------------------------------------------------------
  const live = new Map();
  let seq = 0;

  class MamukNotification extends EventTarget {
    constructor(title, options = {}) {
      super();
      this.title = String(title ?? "");
      this.body = String(options.body ?? "");
      this.tag = String(options.tag ?? "");
      this.icon = String(options.icon ?? "");
      this.data = options.data ?? null;
      this.silent = Boolean(options.silent);
      this.onclick = this.onshow = this.onclose = this.onerror = null;
      this._id = `${Date.now().toString(36)}-${++seq}`;
      live.set(this._id, this);
      if (live.size > 100) live.delete(live.keys().next().value);
      invoke("web_notification", { id: this._id, title: this.title, body: this.body, tag: this.tag });
      queueMicrotask(() => this._fire("show"));
    }
    static get permission() { return "granted"; }
    static requestPermission(callback) {
      if (typeof callback === "function") callback("granted");
      return Promise.resolve("granted");
    }
    static get maxActions() { return 0; }
    close() {
      if (live.delete(this._id)) this._fire("close");
    }
    _fire(type) {
      const event = new Event(type, { cancelable: true });
      const handler = this["on" + type];
      if (typeof handler === "function") handler.call(this, event);
      this.dispatchEvent(event);
    }
  }
  Object.defineProperty(window, "Notification", { value: MamukNotification, writable: true, configurable: true });

  if (window.ServiceWorkerRegistration) {
    ServiceWorkerRegistration.prototype.showNotification = function (title, options) {
      new MamukNotification(title, options);
      return Promise.resolve();
    };
  }

  if (navigator.permissions && navigator.permissions.query) {
    const query = navigator.permissions.query.bind(navigator.permissions);
    navigator.permissions.query = (descriptor) =>
      descriptor && descriptor.name === "notifications"
        ? Promise.resolve(Object.assign(new EventTarget(), { name: "notifications", state: "granted", onchange: null }))
        : query(descriptor);
  }

  window.__mamuk = {
    // Called by the app when the user clicks the toast.
    click(id) {
      const n = live.get(id);
      if (n) n._fire("click");
    },
  };

  // ---- Ctrl+1 to Ctrl+5 switch tabs from inside any app ---------------------------------------
  window.addEventListener(
    "keydown",
    (e) => {
      if (!e.ctrlKey || e.altKey || e.shiftKey || e.metaKey) return;
      const tab = { "1": "home", "2": "mail", "3": "keep", "4": "gemini", "5": "drive" }[e.key];
      if (!tab) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      invoke("switch_tab", { tab });
    },
    true,
  );

  // ---- Links that leave Google ----------------------------------------------------------------
  // Google's own apps keep their links; Mamuk routes those through its tabs already.
  const google = /(^|\.)(mail|calendar|tasks|keep|gemini|drive|docs|accounts|myaccount|support)\.google\.com$/;
  const linkOf = (e) => {
    const a = e.target instanceof Element ? e.target.closest("a[href]") : null;
    if (!a) return null;
    let url;
    try {
      url = new URL(a.href, location.href);
    } catch {
      return null;
    }
    if (!/^https?:$/.test(url.protocol) || google.test(url.hostname)) return null;
    return url;
  };
  const takeLink = (e) => {
    if (e.type === "click" && e.button !== 0) return;
    if (e.type === "auxclick" && e.button !== 1) return;
    const url = linkOf(e);
    if (!url) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    invoke("open_link", { url: url.href });
  };
  window.addEventListener("click", takeLink, true);
  window.addEventListener("auxclick", takeLink, true);

  // ---- One message window -------------------------------------------------------------------
  // Gmail opens the message a notification points to (and "Open in new window") as a pop-out.
  // Keep a single one: a new pop-out closes the last.
  if (location.host === "mail.google.com") {
    const open = window.open;
    let popout = null;
    window.open = function (url, ...rest) {
      if (!/\/popout(\?|$)/.test(String(url ?? ""))) return open.call(window, url, ...rest);
      try {
        if (popout && !popout.closed) popout.close();
      } catch {}
      popout = open.call(window, url, ...rest);
      return popout;
    };
  }

  // ---- Gmail unread count ---------------------------------------------------------------------
  if (location.host !== "mail.google.com") return;

  const toCount = (text) => {
    const digits = (text || "").replace(/[^\d]/g, "");
    return digits ? Math.min(parseInt(digits, 10), 999999) : 0;
  };

  // The inbox row of the left navigation: "Inbox" followed by its count, in any UI language.
  const fromNavigation = () => {
    const link = document.querySelector('a[href$="#inbox"]');
    if (!link) return null;
    // Walk up to the row that holds the link and its counter, stopping before the whole list.
    let el = link;
    for (let i = 0; i < 6 && el.parentElement; i++) {
      el = el.parentElement;
      if (el.querySelectorAll("a[href]").length > 1) break;
      const match = el.textContent.match(/(\d[\d.,\s  ]*)\s*$/);
      if (match) return toCount(match[1]);
    }
    return 0;
  };

  // "Inbox (12) - me@example.com - Gmail" while the inbox is open.
  const fromTitle = () => {
    if (!location.hash.startsWith("#inbox")) return null;
    const first = document.title.split(" - ")[0] || "";
    const match = first.match(/\(([\d.,\s  ]+)\)/);
    return match ? toCount(match[1]) : document.title.includes(" - ") ? 0 : null;
  };

  let last = -1;
  const report = () => {
    const count = fromNavigation() ?? fromTitle();
    if (count === null || count === last) return;
    last = count;
    invoke("unread_changed", { count });
  };

  const watchTitle = () => {
    const title = document.querySelector("title");
    if (title) new MutationObserver(report).observe(title, { childList: true, characterData: true, subtree: true });
  };
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", watchTitle, { once: true });
  else watchTitle();
  window.addEventListener("hashchange", report);
  setInterval(report, 15000);
})();
