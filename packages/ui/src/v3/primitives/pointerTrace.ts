// packages/ui/src/v3/primitives/pointerTrace.ts — CLEAN-17: opt-in pointer/keyboard trace for hit-target debugging.
//
// Why it exists: on Windows WebView2 some radio/segmented controls ignored real mouse clicks while the keyboard
// worked, and the cause is unconfirmed (it does not reproduce on Chromium/Playwright or native webkitgtk). This
// module records what the page actually received — the event target, what `elementsFromPoint` says is on top, and
// whether the radio state survived — so the owner's Windows retest produces hard evidence instead of a verdict.
//
// OFF BY DEFAULT and zero-overhead while off: the only listener installed is the single `keydown` hotkey
// (Ctrl+Shift+Alt+P); the recording listeners, the buffer and the settle timers exist only while enabled.
// Enabled by the hotkey (persisted in localStorage `warsha.debug.pointerTrace` = '1'), by a stored '1', or by
// `debug=pointer` in `location.hash` / `location.search`.
//
// Privacy: no input values, no printable keystrokes (a printable `key` is stored as '[char]'), no URL.

import { useEffect, useSyncExternalStore } from 'react';

export const POINTER_TRACE_STORAGE_KEY = 'warsha.debug.pointerTrace';
export const POINTER_TRACE_CAPACITY = 60;
export const POINTER_TRACE_SETTLE_MS = 150;
const URL_FLAG = 'debug=pointer';
const CLASS_MAX = 60;
const TRACED_EVENTS = [
  'pointerdown',
  'pointerup',
  'click',
  'keydown',
  'contextmenu',
  'pointercancel',
] as const;

export type RadioActivationSource = 'pointerdown' | 'click' | 'geometry';

export interface TraceElementDescriptor {
  tag: string;
  role: string | null;
  action: string | null;
  testid: string | null;
  id: string | null;
  cls: string;
}

export interface TraceRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface PointerTraceEntry {
  /** `performance.now()` rounded to whole milliseconds. */
  t: number;
  /** DOM event type, or `radio-activate` / `settled`. */
  type: string;
  pointerType?: string;
  button?: number;
  buttons?: number;
  detail?: number;
  isTrusted?: boolean;
  clientX?: number;
  clientY?: number;
  devicePixelRatio?: number;
  /** keydown only: named keys verbatim (`Enter`, `ArrowLeft`), printable keys as `[char]`. */
  key?: string;
  target?: TraceElementDescriptor | null;
  topFive?: TraceElementDescriptor[];
  targetRect?: TraceRect | null;
  activeElement?: TraceElementDescriptor | null;
  /** radio-activate / settled only. */
  source?: RadioActivationSource;
  ariaChecked?: string | null;
  htmlLang?: string;
  /** settled only: whether the activated element is still in the document. */
  connected?: boolean;
}

export interface PointerTraceSnapshot {
  enabled: boolean;
  count: number;
}

let enabled = false;
let entries: PointerTraceEntry[] = [];
let snapshot: PointerTraceSnapshot = { enabled: false, count: 0 };
let recordingInstalled = false;
const subscribers = new Set<() => void>();
const settleTimers = new Set<ReturnType<typeof setTimeout>>();

function publish(): void {
  snapshot = { enabled, count: entries.length };
  subscribers.forEach((notify) => notify());
}

function nowMs(): number {
  return Math.round(performance.now());
}

export function describeTraceElement(
  el: Element | null | undefined
): TraceElementDescriptor | null {
  if (!el) return null;
  return {
    tag: el.tagName.toLowerCase(),
    role: el.getAttribute('role'),
    action: el.getAttribute('data-action'),
    testid: el.getAttribute('data-testid'),
    id: el.id === '' ? null : el.id,
    cls: (el.getAttribute('class') ?? '').slice(0, CLASS_MAX),
  };
}

function rectOf(el: Element | null): TraceRect | null {
  if (!el) return null;
  const r = el.getBoundingClientRect();
  return {
    x: Math.round(r.left),
    y: Math.round(r.top),
    width: Math.round(r.width),
    height: Math.round(r.height),
  };
}

function push(entry: PointerTraceEntry): void {
  entries.push(entry);
  if (entries.length > POINTER_TRACE_CAPACITY) {
    entries = entries.slice(entries.length - POINTER_TRACE_CAPACITY);
  }
  publish();
}

function topFiveAt(x: number, y: number): TraceElementDescriptor[] {
  if (typeof document.elementsFromPoint !== 'function') return [];
  const out: TraceElementDescriptor[] = [];
  for (const el of document.elementsFromPoint(x, y).slice(0, 5)) {
    const d = describeTraceElement(el);
    if (d) out.push(d);
  }
  return out;
}

function recordEvent(event: Event): void {
  // The trace hotkey is control input, not evidence about the app.
  if (event instanceof KeyboardEvent && isHotkey(event)) return;
  const target = event.target instanceof Element ? event.target : null;
  // The panel's own Copy/Clear presses are not evidence about the app.
  if (target?.closest('[data-pointer-trace-panel]')) return;
  const entry: PointerTraceEntry = {
    t: nowMs(),
    type: event.type,
    isTrusted: event.isTrusted,
    devicePixelRatio: window.devicePixelRatio,
    target: describeTraceElement(target),
    targetRect: rectOf(target),
    activeElement: describeTraceElement(document.activeElement),
  };
  if (event instanceof MouseEvent) {
    entry.button = event.button;
    entry.buttons = event.buttons;
    entry.detail = event.detail;
    entry.clientX = event.clientX;
    entry.clientY = event.clientY;
    entry.topFive = topFiveAt(event.clientX, event.clientY);
    if ('pointerType' in event && typeof event.pointerType === 'string') {
      entry.pointerType = event.pointerType;
    }
  } else if (event instanceof KeyboardEvent) {
    entry.key = event.key.length > 1 ? event.key : '[char]';
  }
  push(entry);
}

function installRecording(): void {
  if (recordingInstalled) return;
  recordingInstalled = true;
  for (const type of TRACED_EVENTS) document.addEventListener(type, recordEvent, true);
}

function removeRecording(): void {
  if (!recordingInstalled) return;
  recordingInstalled = false;
  for (const type of TRACED_EVENTS) document.removeEventListener(type, recordEvent, true);
  settleTimers.forEach((timer) => clearTimeout(timer));
  settleTimers.clear();
}

function readStorage(): string | null {
  try {
    return window.localStorage.getItem(POINTER_TRACE_STORAGE_KEY);
  } catch {
    return null;
  }
}

function writeStorage(on: boolean): void {
  try {
    if (on) window.localStorage.setItem(POINTER_TRACE_STORAGE_KEY, '1');
    else window.localStorage.removeItem(POINTER_TRACE_STORAGE_KEY);
  } catch {
    // Storage may be unavailable; the trace still works for this session.
  }
}

export function isPointerTraceEnabled(): boolean {
  return enabled;
}

export function setPointerTraceEnabled(on: boolean, options: { persist?: boolean } = {}): void {
  const { persist = true } = options;
  if (on === enabled) return;
  enabled = on;
  if (on) installRecording();
  else removeRecording();
  if (persist) writeStorage(on);
  publish();
}

export function getPointerTraceEntries(): readonly PointerTraceEntry[] {
  return entries;
}

export function clearPointerTrace(): void {
  entries = [];
  publish();
}

/** Called by `radioActivation` on every activation; a no-op unless the trace is on. */
export function traceRadioActivation(source: RadioActivationSource, radio: HTMLElement): void {
  if (!enabled) return;
  push({
    t: nowMs(),
    type: 'radio-activate',
    source,
    target: describeTraceElement(radio),
    ariaChecked: radio.getAttribute('aria-checked'),
    htmlLang: document.documentElement.lang,
  });
  const timer = setTimeout(() => {
    settleTimers.delete(timer);
    if (!enabled) return;
    push({
      t: nowMs(),
      type: 'settled',
      source,
      target: describeTraceElement(radio),
      ariaChecked: radio.getAttribute('aria-checked'),
      htmlLang: document.documentElement.lang,
      connected: radio.isConnected,
    });
  }, POINTER_TRACE_SETTLE_MS);
  settleTimers.add(timer);
}

export interface PointerTraceExport {
  generatedAt: string;
  userAgent: string;
  devicePixelRatio: number;
  htmlLang: string;
  entries: PointerTraceEntry[];
}

export function exportPointerTrace(): PointerTraceExport {
  return {
    generatedAt: new Date().toISOString(),
    userAgent: navigator.userAgent,
    devicePixelRatio: window.devicePixelRatio,
    htmlLang: document.documentElement.lang,
    entries: [...entries],
  };
}

export function serializePointerTrace(): string {
  return JSON.stringify(exportPointerTrace(), null, 2);
}

/** Resolves true when the clipboard accepted the JSON; false means the caller should show a manual-copy fallback. */
export async function copyPointerTrace(): Promise<boolean> {
  try {
    if (typeof navigator.clipboard?.writeText !== 'function') return false;
    await navigator.clipboard.writeText(serializePointerTrace());
    return true;
  } catch {
    return false;
  }
}

function isHotkey(event: KeyboardEvent): boolean {
  return (
    event.ctrlKey &&
    event.shiftKey &&
    event.altKey &&
    !event.metaKey &&
    (event.code === 'KeyP' || event.key.toLowerCase() === 'p')
  );
}

function onHotkey(event: KeyboardEvent): void {
  if (!isHotkey(event)) return;
  event.preventDefault();
  setPointerTraceEnabled(!enabled);
}

function urlRequestsTrace(): boolean {
  return window.location.hash.includes(URL_FLAG) || window.location.search.includes(URL_FLAG);
}

/**
 * Installs the hotkey (the only listener while the trace is off) and applies the stored / URL opt-in.
 * Returns the cleanup. Safe to call more than once; each call must be paired with its cleanup.
 */
export function initPointerTrace(): () => void {
  document.addEventListener('keydown', onHotkey);
  if (readStorage() === '1' || urlRequestsTrace()) setPointerTraceEnabled(true, { persist: false });
  return () => document.removeEventListener('keydown', onHotkey);
}

function subscribe(listener: () => void): () => void {
  subscribers.add(listener);
  return () => {
    subscribers.delete(listener);
  };
}

function getSnapshot(): PointerTraceSnapshot {
  return snapshot;
}

/** Initialises the trace for the lifetime of the calling component and returns its live state. */
export function usePointerTrace(): PointerTraceSnapshot {
  useEffect(() => initPointerTrace(), []);
  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
}

/** Test-only: returns the module to its pristine, off state. */
export function __resetPointerTraceForTests(): void {
  removeRecording();
  enabled = false;
  entries = [];
  snapshot = { enabled: false, count: 0 };
}
