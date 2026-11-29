import { act, fireEvent, render, screen } from '@testing-library/react';
import React from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
  POINTER_TRACE_CAPACITY,
  POINTER_TRACE_SETTLE_MS,
  POINTER_TRACE_STORAGE_KEY,
  __resetPointerTraceForTests,
  clearPointerTrace,
  copyPointerTrace,
  getPointerTraceEntries,
  initPointerTrace,
  isPointerTraceEnabled,
  serializePointerTrace,
  setPointerTraceEnabled,
} from './pointerTrace';
import { radioActivation } from './radioActivation';

function Radio({ onActivate }: { onActivate: () => void }): React.ReactElement {
  return (
    <button
      type="button"
      role="radio"
      aria-checked="false"
      data-testid="r"
      {...radioActivation(onActivate)}
    >
      x
    </button>
  );
}

function hotkey(): void {
  fireEvent.keyDown(document, {
    key: 'P',
    code: 'KeyP',
    ctrlKey: true,
    shiftKey: true,
    altKey: true,
  });
}

describe('pointerTrace (CLEAN-17)', () => {
  let cleanup: () => void = () => {};

  beforeEach(() => {
    window.localStorage.clear();
    window.history.replaceState(null, '', '/');
    __resetPointerTraceForTests();
  });

  afterEach(() => {
    cleanup();
    cleanup = () => {};
    __resetPointerTraceForTests();
    window.localStorage.clear();
    window.history.replaceState(null, '', '/');
    vi.useRealTimers();
  });

  it('is off by default: no recording listeners, no buffer growth', () => {
    const add = vi.spyOn(document, 'addEventListener');
    cleanup = initPointerTrace();
    // only the hotkey listener is installed
    expect(add.mock.calls.map((c) => c[0])).toEqual(['keydown']);
    expect(isPointerTraceEnabled()).toBe(false);

    render(<Radio onActivate={() => {}} />);
    fireEvent.pointerDown(screen.getByTestId('r'), { button: 0 });
    fireEvent.click(screen.getByTestId('r'));
    expect(getPointerTraceEntries()).toHaveLength(0);
    add.mockRestore();
  });

  it('the hotkey toggles it on and off and persists the choice', () => {
    cleanup = initPointerTrace();
    hotkey();
    expect(isPointerTraceEnabled()).toBe(true);
    expect(window.localStorage.getItem(POINTER_TRACE_STORAGE_KEY)).toBe('1');
    hotkey();
    expect(isPointerTraceEnabled()).toBe(false);
    expect(window.localStorage.getItem(POINTER_TRACE_STORAGE_KEY)).toBeNull();
  });

  it('turning it off removes the recording listeners', () => {
    cleanup = initPointerTrace();
    hotkey();
    hotkey();
    render(<Radio onActivate={() => {}} />);
    fireEvent.pointerDown(screen.getByTestId('r'), { button: 0 });
    expect(getPointerTraceEntries()).toHaveLength(0);
  });

  it('is enabled by the stored flag and by debug=pointer in hash or search', () => {
    window.localStorage.setItem(POINTER_TRACE_STORAGE_KEY, '1');
    cleanup = initPointerTrace();
    expect(isPointerTraceEnabled()).toBe(true);
    cleanup();
    __resetPointerTraceForTests();
    window.localStorage.clear();

    window.history.replaceState(null, '', '/#/home?debug=pointer');
    cleanup = initPointerTrace();
    expect(isPointerTraceEnabled()).toBe(true);
    cleanup();
    __resetPointerTraceForTests();

    window.history.replaceState(null, '', '/?debug=pointer');
    cleanup = initPointerTrace();
    expect(isPointerTraceEnabled()).toBe(true);
  });

  it('caps the ring buffer at 60 entries, keeping the newest', () => {
    setPointerTraceEnabled(true, { persist: false });
    render(<Radio onActivate={() => {}} />);
    const radio = screen.getByTestId('r');
    for (let i = 0; i < POINTER_TRACE_CAPACITY + 25; i += 1)
      fireEvent.pointerDown(radio, { button: 0, clientX: i });
    const entries = getPointerTraceEntries();
    expect(entries).toHaveLength(POINTER_TRACE_CAPACITY);
    const downs = entries.filter((e) => e.type === 'pointerdown');
    expect(downs[downs.length - 1].clientX).toBe(POINTER_TRACE_CAPACITY + 24);
    expect(downs[0].clientX).toBeGreaterThan(0);
  });

  it('records the documented fields and the radio-activate + settled entries', () => {
    vi.useFakeTimers();
    setPointerTraceEnabled(true, { persist: false });
    const efp = vi.fn(() => [document.body, document.documentElement]);
    document.elementsFromPoint = efp as unknown as typeof document.elementsFromPoint;
    render(<Radio onActivate={() => {}} />);
    const radio = screen.getByTestId('r');
    fireEvent.pointerDown(radio, {
      button: 0,
      buttons: 1,
      clientX: 12,
      clientY: 34,
      pointerType: 'mouse',
    });

    const down = getPointerTraceEntries().find((e) => e.type === 'pointerdown');
    expect(down).toMatchObject({
      type: 'pointerdown',
      pointerType: 'mouse',
      button: 0,
      buttons: 1,
      clientX: 12,
      clientY: 34,
      isTrusted: false,
      devicePixelRatio: window.devicePixelRatio,
    });
    expect(down?.target).toMatchObject({ tag: 'button', role: 'radio', testid: 'r' });
    expect(down?.topFive?.length).toBe(2);
    expect(down?.targetRect).toMatchObject({ width: 0, height: 0 });
    expect(down?.activeElement).not.toBeUndefined();
    expect(typeof down?.t).toBe('number');
    expect(down).toHaveProperty('detail');

    const activate = getPointerTraceEntries().find((e) => e.type === 'radio-activate');
    expect(activate).toMatchObject({ source: 'pointerdown', ariaChecked: 'false' });
    expect(getPointerTraceEntries().some((e) => e.type === 'settled')).toBe(false);

    radio.setAttribute('aria-checked', 'true');
    act(() => {
      vi.advanceTimersByTime(POINTER_TRACE_SETTLE_MS + 1);
    });
    const settled = getPointerTraceEntries().find((e) => e.type === 'settled');
    expect(settled).toMatchObject({ source: 'pointerdown', ariaChecked: 'true', connected: true });
    expect(settled?.htmlLang).toBe(document.documentElement.lang);
    Reflect.deleteProperty(document, 'elementsFromPoint');
  });

  it('records click, keydown (printable keys redacted), contextmenu and pointercancel', () => {
    setPointerTraceEnabled(true, { persist: false });
    render(<Radio onActivate={() => {}} />);
    const radio = screen.getByTestId('r');
    fireEvent.click(radio, { detail: 1 });
    fireEvent.keyDown(radio, { key: 'Enter' });
    fireEvent.keyDown(radio, { key: 'a' });
    fireEvent.contextMenu(radio);
    fireEvent.pointerCancel(radio);
    const types = getPointerTraceEntries().map((e) => e.type);
    expect(types).toEqual(
      expect.arrayContaining(['click', 'keydown', 'contextmenu', 'pointercancel'])
    );
    const keys = getPointerTraceEntries()
      .filter((e) => e.type === 'keydown')
      .map((e) => e.key);
    expect(keys).toEqual(['Enter', '[char]']);
  });

  it('copy writes JSON with the entries; clear empties the buffer', async () => {
    setPointerTraceEnabled(true, { persist: false });
    render(<Radio onActivate={() => {}} />);
    fireEvent.pointerDown(screen.getByTestId('r'), { button: 0 });
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });

    await expect(copyPointerTrace()).resolves.toBe(true);
    const json = JSON.parse(writeText.mock.calls[0][0] as string) as {
      entries: { type: string }[];
      userAgent: string;
    };
    expect(json.entries.map((e) => e.type)).toContain('pointerdown');
    expect(typeof json.userAgent).toBe('string');
    expect(JSON.parse(serializePointerTrace()).entries.length).toBeGreaterThan(0);

    clearPointerTrace();
    expect(getPointerTraceEntries()).toHaveLength(0);
  });
});
