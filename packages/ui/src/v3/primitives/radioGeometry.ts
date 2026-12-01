// packages/ui/src/v3/primitives/radioGeometry.ts — CLEAN-17: cause-agnostic geometric fallback for radio buttons.
//
// Owner hands-on reports on Windows WebView2: real dead-centre mouse clicks on some `role="radio"` buttons
// (home source picker, Settings language EN->AR) do nothing, while the keyboard works and the same code passes in
// Chromium and native WebKitGTK. The cause is UNCONFIRMED. Either the pointer events never reach the button
// (something else is the hit target) or they reach it and the state is reverted. This module covers the first
// family without claiming it is the cause: a capture-phase `pointerdown` whose target is NOT a radio, but whose
// point lies inside the client rect of exactly one enabled, visible radio that nothing legitimate covers, activates
// that radio through its own `.click()` — React's `onClick` then runs `radioActivation`, so exactly one `onChange`
// per physical gesture. The radio is recorded in the `radioActivation` handled flow so a real click that still
// reaches it afterwards is swallowed. Evidence for the owner's retest comes from ./pointerTrace, not from here.
//
// CLEAN-19: the radio must itself be in `document.elementsFromPoint(x, y)` (a rect that merely contains the point is
// not enough: a radio scrolled away under a sticky toolbar or clipped by a scroll container is not hittable there),
// and nothing ABOVE it in that stack may be a legitimate cover (interactive element, sticky/fixed layer, toolbar,
// dialog, ...). Only a transparent, non-interactive, non-sticky layer above a truly visible radio is bypassed.

import { useEffect } from 'react';

import { activateRadioViaGeometry, forgetRadioGesture } from './radioActivation';

/** A top element inside one of these is a legitimate cover (dialog, menu, popover, listbox, toast, opt-out). */
const LEGITIMATE_COVER =
  '[role="dialog"],[role="alertdialog"],[role="menu"],[role="listbox"],[role="tooltip"],[aria-modal="true"],' +
  '[popover],.w-toast-container,[data-radio-geometry="ignore"]';
/** Chrome that is always a deliberate cover: a toolbar/header/nav is never a transparent pointer-swallowing layer. */
const CHROME_COVER = 'header,nav,[role="banner"],[role="toolbar"]';
/** An interactive element above the radio owns the click; the fallback must never steal it. */
const INTERACTIVE_COVER =
  'button,a[href],input,select,textarea,summary,' +
  '[role="button"],[role="link"],[role="menuitem"],[role="tab"],[role="checkbox"],[role="switch"],' +
  '[role="radio"],[role="option"],[tabindex]:not([tabindex^="-"])';
const TEXT_ENTRY = 'input,textarea,select,[contenteditable=""],[contenteditable="true"]';
const UNAVAILABLE = '[inert],[aria-hidden="true"]';
const RADIO_SELECTOR = 'button[role="radio"]';

let allowUntrusted = false;

/** Test-only: synthetic (`isTrusted === false`) pointer events are ignored unless a test opts in. */
export function __setRadioGeometryAllowUntrustedForTests(allow: boolean): void {
  allowUntrusted = allow;
}

function isUsable(radio: HTMLButtonElement): boolean {
  if (radio.disabled || radio.getAttribute('aria-disabled') === 'true') return false;
  if (radio.closest(UNAVAILABLE) !== null) return false;
  return true;
}

function containsPoint(rect: DOMRect, x: number, y: number): boolean {
  return (
    rect.width > 0 &&
    rect.height > 0 &&
    x >= rect.left &&
    x <= rect.right &&
    y >= rect.top &&
    y <= rect.bottom
  );
}

/**
 * The single usable radio that is in the hit-test `stack` and whose rect holds the point, with its stack index;
 * `null` when there is none or the match is ambiguous. A radio missing from the stack (scrolled away, clipped,
 * covered by `pointer-events`) is never a candidate, whatever its rect says.
 */
function radioInStack(
  x: number,
  y: number,
  stack: readonly Element[]
): { radio: HTMLButtonElement; index: number } | null {
  const matches: { radio: HTMLButtonElement; index: number }[] = [];
  for (const [index, el] of stack.entries()) {
    if (!(el instanceof HTMLButtonElement) || !el.matches(RADIO_SELECTOR)) continue;
    if (!containsPoint(el.getBoundingClientRect(), x, y)) continue;
    if (!isUsable(el)) continue;
    if (getComputedStyle(el).visibility === 'hidden') continue;
    matches.push({ radio: el, index });
  }
  return matches.length === 1 ? (matches[0] ?? null) : null;
}

/**
 * Whether `el`, painted above `radio`, legitimately covers it. `el` and its ancestors up to (excluding) the first one
 * that holds the radio are checked: a dialog/menu/toast/opt-out, a header/nav/toolbar, an interactive element, or a
 * `sticky`/`fixed` layer. An ancestor that also contains the radio is the radio's own container, never a cover.
 */
function isLegitimateCover(el: Element, radio: HTMLElement): boolean {
  for (
    let node: Element | null = el;
    node !== null && !node.contains(radio);
    node = node.parentElement
  ) {
    if (
      node.matches(LEGITIMATE_COVER) ||
      node.matches(CHROME_COVER) ||
      node.matches(INTERACTIVE_COVER)
    ) {
      return true;
    }
    const position = getComputedStyle(node).position;
    if (position === 'sticky' || position === 'fixed') return true;
  }
  return false;
}

let lastGeometryRadio: HTMLElement | null = null;

function onPointerDown(event: PointerEvent): void {
  // A new gesture starts: the previous fallback activation can no longer have a follow-up click.
  if (lastGeometryRadio !== null) {
    forgetRadioGesture(lastGeometryRadio);
    lastGeometryRadio = null;
  }
  if (event.button !== 0) return;
  if (!event.isTrusted && !allowUntrusted) return;
  const target = event.target;
  if (!(target instanceof Element)) return;
  // Cheap exit: the pointer is already on a radio (or inside one) — `radioActivation` owns that case.
  if (target.closest('[role="radio"]') !== null) return;
  if (target.closest(TEXT_ENTRY) !== null) return;

  // Without a hit-test stack there is no proof the radio is visible at the point: do nothing.
  if (typeof document.elementsFromPoint !== 'function') return;
  const stack = document.elementsFromPoint(event.clientX, event.clientY);
  const hit = radioInStack(event.clientX, event.clientY, stack);
  if (hit === null) return;
  const { radio, index } = hit;
  // Target is an ancestor/descendant of the radio: nothing is covering it, the browser's own hit test decided.
  if (target.contains(radio) || radio.contains(target)) return;

  // An open modal covers everything outside itself on purpose (its scrim is not inside role="dialog").
  const modal = document.querySelector('[aria-modal="true"]');
  if (modal !== null && !modal.contains(radio)) return;

  // Everything painted above the radio (and the event target, whatever the stack says) must be a bypassable layer.
  const above = stack.slice(0, index);
  if (!above.includes(target)) above.push(target);
  if (above.some((el) => isLegitimateCover(el, radio))) return;

  lastGeometryRadio = radio;
  activateRadioViaGeometry(radio);
}

/** Installs the document-level capture listener; returns its cleanup. Install it once per app. */
export function installRadioGeometryFallback(): () => void {
  document.addEventListener('pointerdown', onPointerDown, true);
  return () => {
    document.removeEventListener('pointerdown', onPointerDown, true);
    lastGeometryRadio = null;
  };
}

/** Mount once at the top of an app (apps/desktop: `V3App`). */
export function useRadioGeometryFallback(): void {
  useEffect(() => installRadioGeometryFallback(), []);
}
