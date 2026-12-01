// WebKitGTK (Linux) can leave the mouse wheel unhandled over scrollable areas
// such as the history list and the Settings pane: dragging the scroll bar works,
// the wheel does nothing. When a wheel turn has not moved the area at all a
// moment later (native scrolling, smooth or on its own thread, has started by
// then), scroll it by hand. Only on Linux: macOS scrolls natively (with
// momentum, which this would double).
(() => {
  if (!/Linux/.test(navigator.userAgent) || /Android/.test(navigator.userAgent)) return;
  const LINE = 16;
  const CHECK_AFTER_MS = 60;

  function scrollableFrom(node) {
    for (let el = node instanceof Element ? node : node?.parentElement; el; el = el.parentElement) {
      const style = getComputedStyle(el);
      if (/(auto|scroll)/.test(style.overflowY) && el.scrollHeight > el.clientHeight) return el;
    }
    return null;
  }

  addEventListener(
    "wheel",
    (ev) => {
      if (ev.ctrlKey || ev.deltaY === 0) return;
      const el = scrollableFrom(ev.target);
      if (!el) return;
      const before = el.scrollTop;
      const dy =
        ev.deltaMode === WheelEvent.DOM_DELTA_LINE
          ? ev.deltaY * LINE
          : ev.deltaMode === WheelEvent.DOM_DELTA_PAGE
            ? ev.deltaY * el.clientHeight
            : ev.deltaY;
      setTimeout(() => {
        if (el.scrollTop === before) el.scrollTop = before + dy;
      }, CHECK_AFTER_MS);
    },
    { passive: true },
  );
})();
