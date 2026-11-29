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

import { useEffect } from 'react';

import { activateRadioViaGeometry, forgetRadioGesture } from './radioActivation';

/** A top element inside one of these is a legitimate cover (dialog, menu, popover, listbox, toast, opt-out). */
const LEGITIMATE_COVER =
  '[role="dialog"],[role="alertdialog"],[role="menu"],[role="listbox"],[role="tooltip"],[aria-modal="true"],' +
  '[popover],.w-toast-container,[data-radio-geometry="ignore"]';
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

/** The single usable radio whose rect holds the point; `null` when there is none or the match is ambiguous. */
function radioUnderPoint(x: number, y: number): HTMLButtonElement | null {
  let found: HTMLButtonElement | null = null;
  for (const radio of document.querySelectorAll<HTMLButtonElement>(RADIO_SELECTOR)) {
    if (!containsPoint(radio.getBoundingClientRect(), x, y)) continue;
    if (!isUsable(radio)) continue;
    if (getComputedStyle(radio).visibility === 'hidden') continue;
    if (found !== null) return null;
    found = radio;
  }
  return found;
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

  const radio = radioUnderPoint(event.clientX, event.clientY);
  if (radio === null) return;
  // Target is an ancestor/descendant of the radio: nothing is covering it, the browser's own hit test decided.
  if (target.contains(radio) || radio.contains(target)) return;

  // An open modal covers everything outside itself on purpose (its scrim is not inside role="dialog").
  const modal = document.querySelector('[aria-modal="true"]');
  if (modal !== null && !modal.contains(radio)) return;

  const stack =
    typeof document.elementsFromPoint === 'function'
      ? document.elementsFromPoint(event.clientX, event.clientY)
      : [];
  const top = stack[0] ?? target;
  const cover = top.closest(LEGITIMATE_COVER);
  // A cover that holds the radio itself (a radio inside a dialog) is not a cover over it.
  if (cover !== null && !cover.contains(radio)) return;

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
