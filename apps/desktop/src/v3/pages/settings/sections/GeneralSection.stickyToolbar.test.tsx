// CLEAN-19: clicking a sticky toolbar must never flip the app language through the geometric radio fallback.
// Defect: a hidden Settings radio scrolled under the sticky `.w-app-frame__header` was activated because its client rect
// held the click point. jsdom has no layout, so `elementsFromPoint`, rects and `position: sticky` are stubbed here; the
// language radios, `radioActivation` and the locale state are the real ones.
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { WarshaClient } from '@warsha/client';
import { I18nProvider, useLocale } from '@warsha/i18n/v3';
import { __setRadioGeometryAllowUntrustedForTests, useRadioGeometryFallback } from '@warsha/ui/v3';
import React from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { ClientProvider } from '../../../app/ClientContext';
import { DataReadyProvider } from '../../../app/DataReadyContext';
import { DensityProvider } from '../../../app/DensityContext';
import { ThemeProvider } from '../../../app/ThemeContext';

import { GeneralSection } from './GeneralSection';

const client = {
  listPreferences: vi.fn().mockResolvedValue([]),
  recordPreference: vi.fn().mockResolvedValue([]),
} as unknown as WarshaClient;

const originalRect = Element.prototype.getBoundingClientRect;
const originalEfp = document.elementsFromPoint;
const POINT = { clientX: 150, clientY: 20 };

function LocaleProbe(): React.ReactElement {
  const { locale } = useLocale();
  return <output data-testid="locale-probe">{locale}</output>;
}

function Page(): React.ReactElement {
  useRadioGeometryFallback();
  return (
    <>
      <header
        className="w-app-frame__header"
        data-testid="frame-header"
        style={{ position: 'sticky' }}
      >
        <button type="button" data-testid="inbox">
          Inbox
        </button>
        <div data-testid="header-gap" />
      </header>
      <LocaleProbe />
      <GeneralSection />
    </>
  );
}

function renderPage(): void {
  render(
    <I18nProvider initialLocale="en">
      <ThemeProvider>
        <DensityProvider>
          <ClientProvider client={client}>
            <DataReadyProvider>
              <Page />
            </DataReadyProvider>
          </ClientProvider>
        </DensityProvider>
      </ThemeProvider>
    </I18nProvider>
  );
}

async function arabicRadio(): Promise<HTMLElement> {
  const group = await waitFor(() => screen.getByRole('radiogroup', { name: 'Language' }));
  const radio = group.querySelector<HTMLElement>(
    '[data-action="settings.language.set"][data-value="ar"]'
  );
  if (!radio) throw new Error('no ar language radio');
  return radio;
}

/** The Arabic radio's rect contains POINT (scrolled under the toolbar); everything else has no layout. */
function stageRect(radio: HTMLElement): void {
  Element.prototype.getBoundingClientRect = function rect(this: Element): DOMRect {
    return this === radio ? new DOMRect(100, 0, 100, 40) : new DOMRect(0, 0, 0, 0);
  };
}

describe('Settings language radios vs the sticky frame toolbar (CLEAN-19)', () => {
  beforeEach(() => {
    window.localStorage.clear();
    __setRadioGeometryAllowUntrustedForTests(true);
  });
  afterEach(() => {
    __setRadioGeometryAllowUntrustedForTests(false);
    Element.prototype.getBoundingClientRect = originalRect;
    if (originalEfp) document.elementsFromPoint = originalEfp;
    else Reflect.deleteProperty(document, 'elementsFromPoint');
  });

  it('clicking the Inbox button in the sticky toolbar does not change the locale', async () => {
    renderPage();
    const ar = await arabicRadio();
    stageRect(ar);
    const inbox = screen.getByTestId('inbox');
    // The hidden radio is scrolled away: not in the hit-test stack. A variant with it in the stack follows.
    document.elementsFromPoint = () => [inbox, screen.getByTestId('frame-header'), document.body];
    fireEvent.pointerDown(inbox, { button: 0, ...POINT });
    fireEvent.click(inbox, { detail: 1 });
    expect(screen.getByTestId('locale-probe')).toHaveTextContent('en');

    document.elementsFromPoint = () => [inbox, screen.getByTestId('frame-header'), ar];
    fireEvent.pointerDown(inbox, { button: 0, ...POINT });
    expect(screen.getByTestId('locale-probe')).toHaveTextContent('en');
  });

  it('clicking empty toolbar space does not change the locale', async () => {
    renderPage();
    const ar = await arabicRadio();
    stageRect(ar);
    const gap = screen.getByTestId('header-gap');
    const header = screen.getByTestId('frame-header');

    document.elementsFromPoint = () => [gap, header, document.body];
    fireEvent.pointerDown(gap, { button: 0, ...POINT });
    document.elementsFromPoint = () => [gap, header, ar];
    fireEvent.pointerDown(gap, { button: 0, ...POINT });
    expect(screen.getByTestId('locale-probe')).toHaveTextContent('en');
  });

  it('still flips the locale for a plain transparent layer above the visible radio', async () => {
    renderPage();
    const ar = await arabicRadio();
    stageRect(ar);
    const layer = document.createElement('div');
    document.body.appendChild(layer);
    try {
      document.elementsFromPoint = () => [layer, ar];
      fireEvent.pointerDown(layer, { button: 0, ...POINT });
      await waitFor(() => expect(screen.getByTestId('locale-probe')).toHaveTextContent('ar'));
    } finally {
      layer.remove();
    }
  });
});
