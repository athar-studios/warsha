// packages/ui/src/v3/primitives/radioActivation.ts — CLEAN-16: activate a radio-like button once per gesture.
//
// Owner hands-on reports on Windows WebView2 showed segmented/radio buttons ignoring real mouse clicks while the
// keyboard worked; the cause is unconfirmed. Different down/up targets do not necessarily suppress `click`:
// their nearest common inclusive ancestor may receive it. No event trace here establishes a dropped click,
// element replacement, focus movement or overlay as the cause. This is a cause-agnostic mitigation, not a diagnosis.
// The choice is made on the primary-button `pointerdown` — the moment the owner commits to the press — and ALSO
// on `click`, which still covers keyboard-synthesised clicks, assistive tech and any environment that does not
// deliver pointer events. The click that directly follows an already-handled pointerdown is swallowed, so the
// handler runs exactly once per physical gesture.

import type React from 'react';

import { traceRadioActivation } from './pointerTrace';

/** A mouse click always carries `detail >= 1`; keyboard/AT-synthesised clicks carry 0 and need a time window. */
const SYNTHETIC_CLICK_WINDOW_MS = 1500;

export interface RadioActivationOptions<E extends HTMLElement = HTMLElement> {
  /** Disabled options never activate (belt and braces: a disabled `<button>` already gets no events). */
  disabled?: boolean;
  /** The control's own key handling (arrows/Home/End); runs after the pointer flag is cleared. */
  onKeyDown?: (event: React.KeyboardEvent<E>) => void;
}

export interface RadioActivationProps<E extends HTMLElement = HTMLElement> {
  onPointerDown: (event: React.PointerEvent<E>) => void;
  onClick: (event: React.MouseEvent<E>) => void;
  /** Clears the pointer-handled flag so a keyboard press after a click-less pointerdown is never swallowed, then
   *  forwards to `options.onKeyDown`. */
  onKeyDown: (event: React.KeyboardEvent<E>) => void;
}

/**
 * Props for ONE radio-like `<button>`. Spread them on the element: `{...radioActivation(() => pick(v))}`.
 * Pure (no hooks), so it is safe inside `.map()`; the per-element "pointerdown already handled" flag lives in a
 * closure created per render and is stored on a module-level WeakMap keyed by the DOM element, so a re-render
 * that creates a new closure still recognises the follow-up click on the same element.
 */
const handledAt = new WeakMap<EventTarget, number>();

/** The radio a geometric fallback (./radioGeometry) is clicking right now; lets the trace label that activation. */
let geometryTarget: EventTarget | null = null;

/**
 * CLEAN-17 hook for the geometric fallback: activate `radio` once through its own React `onClick` (so exactly one
 * `onChange` runs, through the same path as a normal click), then record it in the `handledAt` flow so a real
 * click that later reaches the radio for the same physical gesture is swallowed like any other follow-up click.
 */
export function activateRadioViaGeometry(radio: HTMLElement): void {
  // A stale flag from an earlier click-less pointerdown must not swallow this activation.
  handledAt.delete(radio);
  geometryTarget = radio;
  try {
    radio.click();
  } finally {
    geometryTarget = null;
  }
  handledAt.set(radio, Date.now());
}

/** Drops the "gesture already handled" flag of `radio` (the fallback calls this when the next gesture starts). */
export function forgetRadioGesture(radio: EventTarget): void {
  handledAt.delete(radio);
}

export function radioActivation<E extends HTMLElement = HTMLElement>(
  onActivate: () => void,
  options: RadioActivationOptions<E> = {}
): RadioActivationProps<E> {
  const { disabled = false, onKeyDown } = options;

  return {
    onPointerDown: (event) => {
      if (disabled) return;
      // Primary button only: right/middle presses (and the 0 of touch/pen contact) — `button === 0`.
      if (event.button !== 0) return;
      handledAt.set(event.currentTarget, Date.now());
      traceRadioActivation('pointerdown', event.currentTarget);
      onActivate();
    },
    onClick: (event) => {
      if (disabled) return;
      const at = handledAt.get(event.currentTarget);
      if (at !== undefined) {
        handledAt.delete(event.currentTarget);
        // The click that completes an already-handled pointer press: swallow it. A held mouse press can be
        // arbitrarily long, so a real mouse click (`detail > 0`) is always the follow-up; a synthetic one
        // (`detail === 0`) is only the follow-up inside a short window.
        if (event.detail > 0 || Date.now() - at <= SYNTHETIC_CLICK_WINDOW_MS) return;
      }
      traceRadioActivation(
        geometryTarget === event.currentTarget ? 'geometry' : 'click',
        event.currentTarget
      );
      onActivate();
    },
    onKeyDown: (event) => {
      handledAt.delete(event.currentTarget);
      onKeyDown?.(event);
    },
  };
}
