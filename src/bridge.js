(() => {
  "use strict";
  const deckOrigin = "__T3DECK_ORIGIN__";
  // Runs only as the direct child of the deck, not in a plain tab or in the previews inside T3 Code.
  if (window.parent === window || window.parent !== window.top) return;

  const post = (message) => window.parent.postMessage(message, deckOrigin);

  // T3 Code reads the open state from local storage. Versions before 0.1.8 used the cookie.
  try {
    localStorage.setItem("chat_thread_sidebar_open", "false");
    document.cookie = "sidebar_state=false; path=/; max-age=604800; samesite=lax";
  } catch {}

  // Only the thread sidebar has data-side="left" and these controls. The diff and file panels on
  // the right use other elements, and the mobile sheet stays closed without its trigger.
  const style = document.createElement("style");
  style.textContent = `
    [data-slot="sidebar"][data-side="left"]:not([data-mobile="true"]),
    [data-slot="sidebar-restore-edge"],
    [data-sidebar-control] [data-slot="sidebar-trigger"] { display: none !important; }
    [data-slot="sidebar-wrapper"] {
      --workspace-titlebar-content-left: var(--workspace-controls-left) !important;
    }`;
  document.head.append(style);

  const isShortcut = (event) =>
    /^Digit[1-9]$/.test(event.code) &&
    (event.ctrlKey || event.altKey) &&
    !event.shiftKey &&
    !event.metaKey &&
    !event.getModifierState("AltGraph");

  window.addEventListener(
    "keydown",
    (event) => {
      if (!isShortcut(event)) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      if (event.repeat) return;
      const { code, ctrlKey, altKey, shiftKey, metaKey } = event;
      post({ type: "t3deck:shortcut", code, ctrlKey, altKey, shiftKey, metaKey });
    },
    { capture: true },
  );

  let checking = false;
  const checkSession = async () => {
    if (checking) return;
    checking = true;
    let authenticated = false;
    try {
      const response = await fetch("/api/auth/session", { cache: "no-store" });
      authenticated = response.ok && (await response.json()).authenticated === true;
      if (response.ok) post({ type: "t3deck:session", authenticated });
    } catch {}
    checking = false;
    // Pairing finishes without a page load, so an open pairing page is asked again.
    if (!authenticated) setTimeout(checkSession, 2000);
  };

  let pathname = null;
  const report = () => {
    if (location.pathname === pathname) return;
    pathname = location.pathname;
    post({ type: "t3deck:location", pathname });
    if (pathname === "/pair") void checkSession();
  };

  // The router replaces the methods of `history` itself, so these wrappers stay below its own.
  for (const name of ["pushState", "replaceState"]) {
    const original = History.prototype[name];
    History.prototype[name] = function (...args) {
      const result = original.apply(this, args);
      report();
      return result;
    };
  }
  window.addEventListener("popstate", report);

  const navigate = (path) => {
    const target = new URL(path, location.origin);
    if (target.origin !== location.origin) return;
    if (target.pathname === location.pathname && target.search === location.search) return;
    // TanStack Router patches `history` once it runs. Before that, only a page load works.
    if (!Object.hasOwn(history, "pushState")) {
      location.assign(target);
      return;
    }
    const key = Math.random().toString(36).slice(2, 10);
    const index = (history.state?.__TSR_index ?? 0) + 1;
    history.pushState(
      { key, __TSR_key: key, __TSR_index: index },
      "",
      target.pathname + target.search,
    );
  };

  window.addEventListener("message", (event) => {
    if (event.source !== window.parent || event.origin !== deckOrigin) return;
    const { type, path } = event.data ?? {};
    if (type === "t3deck:navigate" && typeof path === "string") navigate(path);
  });

  report();
  void checkSession();
})();
