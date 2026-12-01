// WebKitGTK (Linux) can leave the mouse wheel unhandled over scrollable areas
// such as the history list and the Settings pane: dragging the scroll bar works,
// the wheel does nothing (seen with GPU compositing off, which some setups force
// with WEBKIT_DISABLE_COMPOSITING_MODE). Only on Linux: macOS scrolls natively.
//
// Each scrollable area is checked once, the first time the wheel turns over it:
// if WebKit scrolls it (a "scroll" event follows), this stays out of the way
// for good; if nothing moves, it scrolls that area by hand from then on, the
// first turns included. Deciding once avoids scrolling twice.
(() => {
  if (!/Linux/.test(navigator.userAgent) || /Android/.test(navigator.userAgent)) return;
  const LINE = 16;
  const WATCH_MS = 80;
  /** @type {WeakMap<Element, {mode: "unknown"|"native"|"manual", pending: number, timer: number|null, scrolled: boolean}>} */
  const areas = new WeakMap();

  const canMove = (el, dy) =>
    dy < 0 ? el.scrollTop > 0 : el.scrollTop + el.clientHeight < el.scrollHeight - 1;

  // The innermost scrollable area under the pointer that can still move this
  // way; a list at its end hands the wheel to the pane around it.
  function scrollableFrom(node, dy) {
    for (let el = node instanceof Element ? node : node?.parentElement; el; el = el.parentElement) {
      const style = getComputedStyle(el);
      if (/(auto|scroll)/.test(style.overflowY) && el.scrollHeight > el.clientHeight && canMove(el, dy)) {
        return el;
      }
    }
    return null;
  }

  function areaState(el) {
    let s = areas.get(el);
    if (!s) {
      s = { mode: "unknown", pending: 0, timer: null, scrolled: false };
      areas.set(el, s);
    }
    return s;
  }

  addEventListener(
    "scroll",
    (ev) => {
      const s = ev.target instanceof Element ? areas.get(ev.target) : undefined;
      if (s && s.timer !== null) s.scrolled = true;
    },
    { capture: true, passive: true },
  );

  addEventListener(
    "wheel",
    (ev) => {
      if (ev.ctrlKey || ev.deltaY === 0) return;
      const dy =
        ev.deltaMode === WheelEvent.DOM_DELTA_LINE
          ? ev.deltaY * LINE
          : ev.deltaMode === WheelEvent.DOM_DELTA_PAGE
            ? ev.deltaY * innerHeight
            : ev.deltaY;
      const el = scrollableFrom(ev.target, dy);
      if (!el) return;
      const s = areaState(el);
      if (s.mode === "native") return;
      if (s.mode === "manual") {
        el.scrollTop += dy;
        return;
      }
      // Still unknown: gather the turns and watch whether WebKit moves it.
      s.pending += dy;
      if (s.timer === null) {
        s.scrolled = false;
        s.timer = setTimeout(() => {
          s.timer = null;
          if (s.scrolled) {
            s.mode = "native";
          } else {
            s.mode = "manual";
            el.scrollTop += s.pending;
          }
          s.pending = 0;
        }, WATCH_MS);
      }
    },
    { passive: true },
  );
})();
