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

  /* __T3DECK_INTERCEPTOR__ */
  const interceptor = createInterceptor();
  let configured = false;

  /* __T3DECK_OBSERVER__ */
  // T3 Code opens its database and its sockets after this script, so it meets the hooks.
  const observer = createHostObserver(window, post);

  let reportedModifiers = "";
  const reportModifiers = (next) => {
    if (next === reportedModifiers) return;
    reportedModifiers = next;
    post({ type: "t3deck:modifiers", modifiers: next });
  };

  window.addEventListener(
    "keydown",
    (event) => {
      reportModifiers(interceptor.trackKey(event));
      const taken = interceptor.handle(event);
      if (!taken) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      if (taken.key) post({ type: "t3deck:key", stage: taken.stage, key: taken.key });
    },
    { capture: true },
  );
  window.addEventListener(
    "keyup",
    (event) => {
      reportModifiers(interceptor.trackKey(event));
    },
    { capture: true },
  );
  window.addEventListener(
    "paste",
    () => {
      reportModifiers(interceptor.clearModifiers());
    },
    { capture: true },
  );
  // Focus can also move into a preview inside T3 Code, whose keys never arrive here.
  window.addEventListener("blur", () => {
    reportModifiers(interceptor.clearModifiers());
    if (interceptor.reset()) post({ type: "t3deck:prefix-cancel" });
  });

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
    const { type, path, shortcuts, prefix, columnNav, captureMode, threads } =
      event.data ?? {};
    if (type === "t3deck:navigate" && typeof path === "string") navigate(path);
    if (type === "t3deck:settle") observer.settleThreads(threads);
    if (type === "t3deck:config") {
      // From now on the deck listens.
      if (!configured) observer.start();
      configured = true;
      interceptor.configure({ shortcuts, prefix, columnNav, captureMode });
    }
  });

  // The deck answers with the shortcuts. It can load later than this page, so the question repeats.
  const ready = () => {
    if (configured) return;
    post({ type: "t3deck:ready" });
    setTimeout(ready, 500);
  };
  ready();
  report();
  void checkSession();
})();
