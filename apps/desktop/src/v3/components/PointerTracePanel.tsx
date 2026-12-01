// apps/desktop/src/v3/components/PointerTracePanel.tsx — CLEAN-17: panel for the opt-in pointer trace.
//
// Always mounted once (V3App) because mounting installs the Ctrl+Shift+Alt+P hotkey; it renders nothing while the
// trace is off. When on it is a small fixed panel that never blocks the app: the body ignores the pointer, only
// the Copy and Clear buttons (and the manual-copy textarea, when the clipboard is blocked) take it.

import { useT } from '@warsha/i18n/v3';
import {
  clearPointerTrace,
  copyPointerTrace,
  serializePointerTrace,
  usePointerTrace,
} from '@warsha/ui/v3';
import React, { useEffect, useRef, useState } from 'react';

type CopyState = 'idle' | 'copied' | 'failed';

const PANEL_STYLE: React.CSSProperties = {
  position: 'fixed',
  insetBlockEnd: 'var(--w-space-3)',
  insetInlineStart: 'var(--w-space-3)',
  zIndex: 'calc(var(--w-layer-toast) - 1)',
  display: 'flex',
  flexDirection: 'column',
  gap: 'var(--w-space-2)',
  maxInlineSize: 'calc(var(--w-space-10) * 5)',
  padding: 'var(--w-space-2) var(--w-space-3)',
  backgroundColor: 'var(--w-surface)',
  color: 'var(--w-text)',
  border: 'var(--w-border-width) solid var(--w-line-strong)',
  borderRadius: 'var(--w-radius-md)',
  boxShadow: 'var(--w-shadow-2)',
  fontFamily: 'var(--w-font-sans)',
  fontSize: 'var(--w-font-size-xs)',
  pointerEvents: 'none',
};

const BUTTON_STYLE: React.CSSProperties = {
  pointerEvents: 'auto',
  paddingBlock: 'var(--w-space-1)',
  paddingInline: 'var(--w-space-2)',
  border: 'var(--w-border-width) solid var(--w-line-strong)',
  borderRadius: 'var(--w-radius-sm)',
  backgroundColor: 'var(--w-surface)',
  color: 'var(--w-text)',
  cursor: 'pointer',
  font: 'inherit',
};

export function PointerTracePanel(): React.ReactElement | null {
  const t = useT();
  const { enabled, count } = usePointerTrace();
  const [copyState, setCopyState] = useState<CopyState>('idle');
  const [manualJson, setManualJson] = useState<string | null>(null);
  const manualRef = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    if (manualJson !== null) manualRef.current?.select();
  }, [manualJson]);

  if (!enabled) return null;

  const onCopy = (): void => {
    void copyPointerTrace().then((ok) => {
      setCopyState(ok ? 'copied' : 'failed');
      setManualJson(ok ? null : serializePointerTrace());
    });
  };

  const onClear = (): void => {
    clearPointerTrace();
    setCopyState('idle');
    setManualJson(null);
  };

  return (
    <div data-pointer-trace-panel="" role="status" style={PANEL_STYLE}>
      <strong>{t('debug.pointer_trace.title')}</strong>
      <span>{t('debug.pointer_trace.hint')}</span>
      <span data-testid="pointer-trace-count">{t('debug.pointer_trace.events', { count })}</span>
      <div style={{ display: 'flex', gap: 'var(--w-space-2)', alignItems: 'center' }}>
        <button
          type="button"
          data-action="pointer-trace-copy"
          style={BUTTON_STYLE}
          onClick={onCopy}
        >
          {t('debug.pointer_trace.copy')}
        </button>
        <button
          type="button"
          data-action="pointer-trace-clear"
          style={BUTTON_STYLE}
          onClick={onClear}
        >
          {t('debug.pointer_trace.clear')}
        </button>
        {copyState === 'copied' && <span>{t('debug.pointer_trace.copied')}</span>}
      </div>
      {copyState === 'failed' && <span>{t('debug.pointer_trace.copy_failed')}</span>}
      {manualJson !== null && (
        <textarea
          ref={manualRef}
          readOnly
          dir="ltr"
          rows={6}
          value={manualJson}
          aria-label={t('debug.pointer_trace.title')}
          style={{
            pointerEvents: 'auto',
            fontFamily: 'var(--w-font-mono)',
            fontSize: 'var(--w-font-size-xs)',
          }}
        />
      )}
    </div>
  );
}
