import { useEffect, useRef, type ReactNode } from "react";

/**
 * A focused edit sheet: Cancel on the left, title in the middle, Save on the right.
 * Escape cancels; Cmd/Ctrl+Enter saves.
 */
export function Sheet({ title, onCancel, onSave, saveLabel = "Save", cancelLabel = "Cancel", canSave = true, children, footer, width = 560 }: {
  title: string; onCancel: () => void; onSave?: () => void; saveLabel?: string; cancelLabel?: string; canSave?: boolean; children: ReactNode; footer?: ReactNode; width?: number;
}) {
  const box = useRef<HTMLDivElement>(null);
  // The latest handlers, so the key listener never has to be re-attached while typing.
  const h = useRef({ onCancel, onSave, canSave });
  h.current = { onCancel, onSave, canSave };
  // Focus the first field once, when the sheet opens (never again, or typing would jump back to it), and give focus
  // back to whatever opened the sheet when it closes.
  useEffect(() => {
    const opener = document.activeElement as HTMLElement | null;
    (box.current?.querySelector<HTMLElement>("input, textarea, select") ?? box.current)?.focus();
    return () => { if (opener && opener.isConnected) opener.focus({ preventScroll: true }); };
  }, []);
  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      // A field that used Escape itself (closing suggestions) keeps the sheet open.
      if (e.key === "Escape" && !e.defaultPrevented) { e.preventDefault(); h.current.onCancel(); }
      if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && h.current.onSave && h.current.canSave) { e.preventDefault(); h.current.onSave(); }
      // Tab stays inside the sheet while it is open.
      if (e.key === "Tab" && box.current) trapTab(e, box.current);
    };
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, []);
  return (
    <div className="modal-back" onMouseDown={(e) => e.target === e.currentTarget && onCancel()}>
      <div ref={box} tabIndex={-1} className="sheet" role="dialog" aria-modal="true" aria-label={title} style={{ width: `min(${width}px, calc(100vw - 48px))` }}>
        <header className="sheet-head">
          <button className="btn btn-quiet" style={{ minWidth: 72, color: "var(--accent-text)", justifyContent: "flex-start" }} onClick={onCancel}>{cancelLabel}</button>
          <h2 className="sheet-title">{title}</h2>
          {onSave ? <button className="btn btn-quiet" style={{ minWidth: 72, color: "var(--accent-text)", fontWeight: 700, justifyContent: "flex-end" }} disabled={!canSave} onClick={onSave}>{saveLabel}</button> : <span style={{ minWidth: 72 }} />}
        </header>
        <div className="pane grow" style={{ padding: "6px 20px 20px" }}>{children}</div>
        {footer && <footer style={{ padding: "0 20px 18px" }}>{footer}</footer>}
      </div>
    </div>
  );
}

/** Inset grouped fields, like iOS and macOS settings. */
export function FormGroup({ label, foot, children }: { label?: string; foot?: ReactNode; children: ReactNode }) {
  return (
    <div style={{ marginBottom: 18 }}>
      {label && <div className="group-label">{label}</div>}
      <div className="fgroup">{children}</div>
      {foot && <div className="small sub" style={{ padding: "6px 14px 0" }}>{foot}</div>}
    </div>
  );
}

export function FormRow({ label, children, top }: { label: string; children: ReactNode; top?: boolean }) {
  return (
    <label className="frow" style={{ alignItems: top ? "flex-start" : "center" }}>
      <span className="frow-label" style={{ paddingTop: top ? 9 : 0 }}>{label}</span>
      <span className="frow-field">{children}</span>
    </label>
  );
}

/** Keeps Tab and Shift+Tab cycling through the controls of an open dialog. */
export function trapTab(e: KeyboardEvent, root: HTMLElement) {
  const els = [...root.querySelectorAll<HTMLElement>('button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])')].filter((x) => !x.hasAttribute("disabled") && x.offsetParent !== null);
  if (!els.length) return;
  const first = els[0], last = els[els.length - 1];
  if (!root.contains(document.activeElement)) { e.preventDefault(); first.focus(); return; }
  if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
  else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
}
