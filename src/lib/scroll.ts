import { useLayoutEffect, useRef, type RefObject } from "react";

/** The element that scrolls a screen: the nearest ancestor whose own overflow scrolls (main.pane on most screens). */
export function scrollOwner(el: Element | null): HTMLElement | null {
  let p = el?.parentElement ?? null;
  while (p && p !== document.body) {
    const oy = getComputedStyle(p).overflowY;
    if (oy === "auto" || oy === "scroll") return p;
    p = p.parentElement;
  }
  return null;
}

/**
 * Starts a section at the top when `key` changes (a settings section, a profile tab), or, with `remember`, goes back to
 * where that section was left. Before this, switching sections kept the previous section's scroll position, so a new
 * section could open hundreds of pixels down.
 */
export function useSectionScroll<T extends HTMLElement>(key: string, opts: { remember?: boolean } = {}): RefObject<T | null> {
  const ref = useRef<T | null>(null);
  const saved = useRef(new Map<string, number>());
  const last = useRef<string | null>(null);
  const pos = useRef(0);
  // Keeps the latest position of the section being left (by the time the key changes, its content is already gone).
  // Attached once the section is on screen, which can be a render or two after mount while data loads.
  const watched = useRef<HTMLElement | null>(null);
  const onScroll = useRef(() => { pos.current = watched.current?.scrollTop ?? 0; });
  useLayoutEffect(() => {
    const owner = scrollOwner(ref.current);
    if (owner === watched.current) return;
    watched.current?.removeEventListener("scroll", onScroll.current);
    watched.current = owner;
    owner?.addEventListener("scroll", onScroll.current, { passive: true });
  });
  useLayoutEffect(() => () => watched.current?.removeEventListener("scroll", onScroll.current), []);
  useLayoutEffect(() => {
    const owner = scrollOwner(ref.current);
    if (last.current !== null && last.current !== key) {
      if (opts.remember) saved.current.set(last.current, pos.current);
      if (owner) owner.scrollTop = (opts.remember && saved.current.get(key)) || 0;
      pos.current = owner?.scrollTop ?? 0;
    }
    last.current = key;
  }, [key]); // eslint-disable-line react-hooks/exhaustive-deps
  return ref;
}
