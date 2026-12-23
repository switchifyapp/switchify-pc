import { createContext, useContext, useId, useLayoutEffect, useRef, type ComponentProps, type RefObject } from "react";
import { createPortal } from "react-dom";
import { Button } from "./controls";
import { FeedbackMessage } from "./patterns";

type Entry = { backdrop: HTMLDivElement; dialog: HTMLElement; previous: HTMLElement | null; fallback: HTMLElement | null; id: symbol; parent: symbol | null };
const ParentDialog = createContext<{ id: symbol; suspended: boolean } | null>(null);
const dialogs: Entry[] = [];
const originalInert = new Map<Element, boolean>();

function updateBackground() {
  for (const [element, inert] of originalInert) element.toggleAttribute("inert", inert);
  const top = dialogs.at(-1);
  for (const element of document.body.children) {
    if (element.hasAttribute("data-dialog-backdrop")) {
      // These are ours: a previously suspended backdrop must become usable
      // again when it is top, regardless of its earlier inert state.
      element.toggleAttribute("inert", element.hasAttribute("hidden") || !!top && element !== top.backdrop);
    } else if (top) {
      if (!originalInert.has(element)) originalInert.set(element, element.hasAttribute("inert"));
      element.setAttribute("inert", "");
    }
  }
  if (!top) originalInert.clear();
  // Portal insertion order can differ from logical nesting on first mount.
  // Keep every owner above inactive backdrops and its parents.
  dialogs.forEach((entry, index) => { entry.backdrop.style.zIndex = String(21 + index); });
}

function controls(dialog: HTMLElement) {
  return [...dialog.querySelectorAll<HTMLElement>('button, a[href], input, select, textarea, summary, [tabindex]')]
    .filter((element) => {
      if (element.tabIndex < 0 || element.matches(":disabled") || element.closest('[hidden], [inert]')) return false;
      for (let ancestor: HTMLElement | null = element; ancestor && ancestor !== dialog; ancestor = ancestor.parentElement) {
        const style = getComputedStyle(ancestor);
        if (style.display === "none" || style.visibility === "hidden") return false;
      }
      return true;
    });
}

type DialogProps = Omit<ComponentProps<"section">, "ref" | "aria-label" | "aria-labelledby"> & ({ "aria-label": string; "aria-labelledby"?: string } | { "aria-labelledby": string; "aria-label"?: string }) & {
  dialogRef?: RefObject<HTMLElement | null>;
  initialFocus?: RefObject<HTMLElement | null>;
  /** Record in the opening event when the opener will be disabled or inert. */
  returnFocus?: HTMLElement | null;
  /** Where focus returns when the opener has gone, such as the row of a deleted item. */
  fallbackFocus?: HTMLElement | null;
  onEscape?: () => void;
  /** A press on the dimmed page around the dialog, such as on the sidebar behind it. Without it, the press does nothing. */
  onBackdropPress?: () => void;
  active?: boolean;
  suspended?: boolean;
  backdropClassName?: string;
  /** Native learning owns Escape and all keyboard edges. */
  captureKeyboard?: boolean;
};

/** One modal owner, including dialogs opened over setup or another editor. */
export function Dialog({ dialogRef, initialFocus, returnFocus, fallbackFocus = null, onEscape, onBackdropPress, active = true, suspended = false, backdropClassName = "", captureKeyboard = false, className = "", role = "dialog", onKeyDown, children, ...props }: DialogProps) {
  const ownRef = useRef<HTMLElement>(null);
  const context = useContext(ParentDialog);
  const parent = context?.id ?? null;
  const paused = suspended || !!context?.suspended;
  const id = useRef(Symbol("dialog")).current;
  const ref = dialogRef ?? ownRef;
  const backdrop = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (!active || paused || !ref.current || !backdrop.current) return;
    const entry: Entry = { backdrop: backdrop.current, dialog: ref.current, previous: returnFocus ?? (document.activeElement instanceof HTMLElement ? document.activeElement : null), fallback: fallbackFocus, id, parent };
    const child = dialogs.findIndex((candidate) => {
      let ancestor = candidate.parent;
      while (ancestor) {
        if (ancestor === id) return true;
        ancestor = dialogs.find((dialog) => dialog.id === ancestor)?.parent ?? null;
      }
      return false;
    });
    dialogs.splice(child < 0 ? dialogs.length : child, 0, entry);
    updateBackground();
    if (dialogs.at(-1) === entry) {
      (initialFocus?.current ?? entry.dialog).focus();
      if (!entry.dialog.contains(document.activeElement)) entry.dialog.focus();
    }
    const retainFocus = (event: FocusEvent) => {
      if (dialogs.at(-1) === entry && !entry.dialog.contains(event.target as Node)) entry.dialog.focus();
    };
    const swallow = (event: KeyboardEvent) => {
      if (captureKeyboard && dialogs.at(-1) === entry) { event.preventDefault(); event.stopImmediatePropagation(); }
    };
    document.addEventListener("focusin", retainFocus);
    for (const type of ["keydown", "keyup", "keypress"] as const) document.addEventListener(type, swallow, true);
    return () => {
      document.removeEventListener("focusin", retainFocus);
      for (const type of ["keydown", "keyup", "keypress"] as const) document.removeEventListener(type, swallow, true);
      const wasTop = dialogs.at(-1) === entry;
      dialogs.splice(dialogs.indexOf(entry), 1);
      entry.backdrop.style.zIndex = "";
      updateBackground();
      if (wasTop) {
        const restoreFocus = () => {
          const top = dialogs.at(-1);
          const focused = document.activeElement;
          // Leave deliberate focus changes alone, including a new switch's
          // name field or the initial action of a newly opened dialog.
          if (focused?.isConnected && focused !== document.body && !entry.dialog.contains(focused) && focused !== top?.dialog) return;
          const returnable = (element: HTMLElement | null): element is HTMLElement => !!element?.isConnected && !element.closest("[inert], [hidden]") && !element.matches(":disabled") && (!top || top.dialog.contains(element));
          const target = [entry.previous, entry.fallback].find(returnable);
          if (target) target.focus();
          else if (top && !top.dialog.contains(focused)) top.dialog.focus();
        };
        restoreFocus();
        // Layout cleanup precedes React clearing disabled/inert on the
        // opener. Retry after the commit, when a resumed parent is ready.
        requestAnimationFrame(restoreFocus);
      }
    };
  }, [active, paused, captureKeyboard, ref, initialFocus, returnFocus, fallbackFocus, id, parent]);

  useLayoutEffect(() => {
    const shell = document.querySelector<HTMLElement>(".app-shell");
    if (backdrop.current && shell) {
      backdrop.current.dataset.scan = shell.dataset.scan;
      backdrop.current.dataset.thickness = shell.dataset.thickness;
    }
    // Disabling the focused action during a save must not leave focus outside.
    if (dialogs.at(-1)?.dialog === ref.current && (!ref.current?.contains(document.activeElement) || document.activeElement?.matches(":disabled"))) ref.current?.focus();
  });

  // Only a press on the backdrop itself counts, and only while this dialog is on top.
  const pressBackdrop = (event: React.MouseEvent<HTMLDivElement>) => {
    if (event.target === event.currentTarget && active && !paused && dialogs.at(-1)?.dialog === ref.current) onBackdropPress?.();
  };
  return createPortal(<div ref={backdrop} data-dialog-backdrop className={`modal-backdrop ${backdropClassName}`.trim()} hidden={paused} inert={paused} onClick={pressBackdrop}>
    <section {...props} ref={ref} className={`dialog ${className}`.trim()} role={active ? role : undefined} aria-modal={active ? true : undefined} tabIndex={-1} onKeyDown={(event) => {
      onKeyDown?.(event);
      if (!active || paused || dialogs.at(-1)?.dialog !== ref.current) return;
      event.stopPropagation();
      // A key recorder may prevent the key's default action. Escape still
      // provides a way out; native learning swallows it in capture phase.
      if (event.key === "Escape") { event.preventDefault(); onEscape?.(); return; }
      if (event.defaultPrevented) return;
      if (event.key !== "Tab") return;
      const items = controls(event.currentTarget);
      const first = items[0], last = items.at(-1);
      if (!first) { event.preventDefault(); event.currentTarget.focus(); }
      else if (!items.includes(document.activeElement as HTMLElement)) {
        // Focus is on the dialog or on a part of it that is not a Tab stop, such as a group that was
        // just opened. Carry on from there in document order rather than from the dialog's edge.
        const from = document.activeElement ?? event.currentTarget;
        const next = items.find((item) => from.compareDocumentPosition(item) & Node.DOCUMENT_POSITION_FOLLOWING) ?? first;
        const previous = [...items].reverse().find((item) => from.compareDocumentPosition(item) & Node.DOCUMENT_POSITION_PRECEDING) ?? last!;
        event.preventDefault();
        (event.shiftKey ? previous : next).focus();
      }
      else if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last!.focus(); }
      else if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first.focus(); }
    }}><ParentDialog.Provider value={{ id, suspended: paused }}>{children}</ParentDialog.Provider></section>
  </div>, document.body);
}

export function ConfirmDialog({ title, description, action, cancelLabel = "Keep editing", alternative, busy = false, destructive = true, error, returnFocus, fallbackFocus, onCancel, onConfirm }: {
  title: string; description?: string; action: string; cancelLabel?: string;
  /** A third choice, between cancelling and the action, such as loading a newer copy instead of saving over it. */
  alternative?: { label: string; onChoose: () => void };
  busy?: boolean; destructive?: boolean; error?: string | null; returnFocus?: HTMLElement | null; fallbackFocus?: HTMLElement | null; onCancel: () => void; onConfirm: () => void;
}) {
  const cancel = useRef<HTMLButtonElement>(null);
  // IDs are local to the dialog rather than tied to a particular editor.
  const titleId = useId();
  const descriptionId = `${titleId}-description`;
  return <Dialog className="standard-dialog confirm-dialog" role="alertdialog" aria-labelledby={titleId} aria-describedby={description ? descriptionId : undefined} initialFocus={cancel} returnFocus={returnFocus} fallbackFocus={fallbackFocus} onEscape={() => { if (!busy) onCancel(); }}>
    <header><div><h2 id={titleId}>{title}</h2>{description && <p id={descriptionId}>{description}</p>}</div></header>
    {error && <FeedbackMessage>{error}</FeedbackMessage>}
    <footer><span /><Button ref={cancel} className="secondary" disabled={busy} onClick={onCancel}>{cancelLabel}</Button>{alternative && <Button className="secondary" disabled={busy} onClick={alternative.onChoose}>{alternative.label}</Button>}<Button className={destructive ? "primary danger" : "primary"} disabled={busy} onClick={onConfirm}>{busy ? "Saving…" : action}</Button></footer>
  </Dialog>;
}
