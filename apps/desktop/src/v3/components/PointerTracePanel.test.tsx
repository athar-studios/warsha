import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { I18nProvider } from '@warsha/i18n/v3';
import {
  POINTER_TRACE_STORAGE_KEY,
  __resetPointerTraceForTests,
  getPointerTraceEntries,
} from '@warsha/ui/v3';
import React from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { PointerTracePanel } from './PointerTracePanel';

function mount(locale: 'ar' | 'en') {
  return render(
    <I18nProvider initialLocale={locale}>
      <button type="button" data-testid="app-button">
        app
      </button>
      <PointerTracePanel />
    </I18nProvider>
  );
}

function hotkey(): void {
  act(() => {
    fireEvent.keyDown(document, {
      key: 'P',
      code: 'KeyP',
      ctrlKey: true,
      shiftKey: true,
      altKey: true,
    });
  });
}

describe('PointerTracePanel (CLEAN-17)', () => {
  beforeEach(() => {
    window.localStorage.clear();
    __resetPointerTraceForTests();
  });
  afterEach(() => {
    __resetPointerTraceForTests();
    window.localStorage.clear();
  });

  it('renders nothing and installs no recorder while off', () => {
    mount('en');
    expect(screen.queryByRole('status')).toBeNull();
    fireEvent.pointerDown(screen.getByTestId('app-button'), { button: 0 });
    expect(getPointerTraceEntries()).toHaveLength(0);
  });

  it('shows English strings after the hotkey, with a live event count', () => {
    mount('en');
    hotkey();
    expect(screen.getByText('Pointer trace')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Copy' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Clear' })).toBeInTheDocument();
    act(() => {
      fireEvent.pointerDown(screen.getByTestId('app-button'), { button: 0 });
    });
    expect(screen.getByTestId('pointer-trace-count')).toHaveTextContent('1 events');
    expect(window.localStorage.getItem(POINTER_TRACE_STORAGE_KEY)).toBe('1');
  });

  it('shows Arabic strings', () => {
    mount('ar');
    hotkey();
    expect(screen.getByText('تتبّع المؤشّر')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'نسخ' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'مسح' })).toBeInTheDocument();
    expect(screen.getByTestId('pointer-trace-count')).toHaveTextContent('0 حدثًا');
  });

  it('the panel body ignores the pointer; only its buttons take it; its own clicks are not traced', () => {
    mount('en');
    hotkey();
    const panel = document.querySelector<HTMLElement>('[data-pointer-trace-panel]');
    expect(panel?.style.pointerEvents).toBe('none');
    expect(screen.getByRole('button', { name: 'Copy' }).style.pointerEvents).toBe('auto');
    expect(screen.getByRole('button', { name: 'Clear' }).style.pointerEvents).toBe('auto');
    fireEvent.pointerDown(screen.getByRole('button', { name: 'Clear' }), { button: 0 });
    expect(getPointerTraceEntries()).toHaveLength(0);
  });

  it('Copy writes the JSON to the clipboard; Clear empties the buffer', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    mount('en');
    hotkey();
    act(() => {
      fireEvent.pointerDown(screen.getByTestId('app-button'), { button: 0 });
    });
    fireEvent.click(screen.getByRole('button', { name: 'Copy' }));
    await waitFor(() => expect(writeText).toHaveBeenCalledTimes(1));
    const parsed = JSON.parse(writeText.mock.calls[0][0] as string) as {
      entries: { type: string }[];
    };
    expect(parsed.entries.some((e) => e.type === 'pointerdown')).toBe(true);
    expect(await screen.findByText('Copied')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Clear' }));
    expect(getPointerTraceEntries()).toHaveLength(0);
  });

  it('falls back to a readonly textarea when the clipboard is blocked', async () => {
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText: vi.fn().mockRejectedValue(new Error('denied')) },
      configurable: true,
    });
    mount('en');
    hotkey();
    fireEvent.click(screen.getByRole('button', { name: 'Copy' }));
    const area = await screen.findByRole('textbox');
    expect(area).toHaveAttribute('readonly');
    expect((area as HTMLTextAreaElement).value).toContain('"entries"');
  });
});
