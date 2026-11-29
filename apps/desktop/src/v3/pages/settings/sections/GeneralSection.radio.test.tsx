// CLEAN-16: the language / theme radiogroups activate on primary-button pointerdown AND on click, once per gesture.
// Owner hands-on report: real mouse clicks did nothing on Windows WebView2 while the keyboard worked.
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import type { WarshaClient } from '@warsha/client';
import { I18nProvider, type Locale, useLocale } from '@warsha/i18n/v3';
import React from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { ClientProvider } from '../../../app/ClientContext';
import { DataReadyProvider } from '../../../app/DataReadyContext';
import { DensityProvider } from '../../../app/DensityContext';
import { ThemeProvider } from '../../../app/ThemeContext';

import { GeneralSection } from './GeneralSection';

function createClient(): WarshaClient {
  return {
    listPreferences: vi.fn().mockResolvedValue([]),
    recordPreference: vi.fn().mockResolvedValue([]),
  } as unknown as WarshaClient;
}

function LocaleProbe(): React.ReactElement {
  const { locale } = useLocale();
  return <output data-testid="locale-probe">{locale}</output>;
}

function Tree({ locale, epoch = 0 }: { locale: Locale; epoch?: number }): React.ReactElement {
  return (
    <I18nProvider initialLocale={locale}>
      <ThemeProvider>
        <DensityProvider>
          <ClientProvider client={createClientOnce}>
            <DataReadyProvider>
              <LocaleProbe />
              {/* A new key per epoch replaces the whole section DOM: simulates a down/up-target mismatch (hypothesis; WebView2 cause unconfirmed). */}
              <GeneralSection key={epoch} />
            </DataReadyProvider>
          </ClientProvider>
        </DensityProvider>
      </ThemeProvider>
    </I18nProvider>
  );
}

const createClientOnce = createClient();

async function languageGroup(): Promise<HTMLElement> {
  return waitFor(() => screen.getByRole('radiogroup', { name: /^(اللغة|Language)$/ }));
}

function langButton(group: HTMLElement, value: 'ar' | 'en'): HTMLElement {
  const button = group.querySelector<HTMLElement>(
    `[data-action="settings.language.set"][data-value="${value}"]`
  );
  if (!button) throw new Error(`no ${value} language button`);
  return button;
}

describe('GeneralSection language / theme radios (CLEAN-16)', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  it('flips the real locale ar -> en on a bare pointerDown and back on a click alone', async () => {
    render(<Tree locale="ar" />);
    const group = await languageGroup();
    expect(screen.getByTestId('locale-probe')).toHaveTextContent('ar');

    fireEvent.pointerDown(langButton(group, 'en'), { button: 0, pointerType: 'mouse' });
    await waitFor(() => expect(screen.getByTestId('locale-probe')).toHaveTextContent('en'));
    expect(document.documentElement.lang).toBe('en');
    expect(document.documentElement.dir).toBe('ltr');
    expect(
      within(screen.getByRole('radiogroup', { name: 'Language' })).getByRole('radio', {
        name: 'English',
      })
    ).toHaveAttribute('aria-checked', 'true');

    // Click alone (keyboard-synthesised / assistive tech): no pointerdown precedes it.
    fireEvent.click(langButton(screen.getByRole('radiogroup', { name: 'Language' }), 'ar'), {
      detail: 0,
    });
    await waitFor(() => expect(screen.getByTestId('locale-probe')).toHaveTextContent('ar'));
  });

  it('a pointerDown followed by its click activates once (no double-fire)', async () => {
    const seen: string[] = [];
    function Spy(): React.ReactElement {
      const { locale } = useLocale();
      seen.push(locale);
      return <></>;
    }
    render(
      <I18nProvider initialLocale="ar">
        <ThemeProvider>
          <DensityProvider>
            <ClientProvider client={createClientOnce}>
              <DataReadyProvider>
                <Spy />
                <GeneralSection />
              </DataReadyProvider>
            </ClientProvider>
          </DensityProvider>
        </ThemeProvider>
      </I18nProvider>
    );
    const group = await languageGroup();
    const en = langButton(group, 'en');
    fireEvent.pointerDown(en, { button: 0 });
    fireEvent.pointerUp(en, { button: 0 });
    fireEvent.click(en, { detail: 1 });
    await waitFor(() => expect(seen[seen.length - 1]).toBe('en'));
    // ar -> en is a single transition: the swallowed click did not run a second activation.
    expect(seen.filter((l, i) => i > 0 && l !== seen[i - 1])).toEqual(['en']);
  });

  it('does not activate on right/middle pointerDown', async () => {
    render(<Tree locale="ar" />);
    const group = await languageGroup();
    fireEvent.pointerDown(langButton(group, 'en'), { button: 2 });
    fireEvent.pointerDown(langButton(group, 'en'), { button: 1 });
    expect(screen.getByTestId('locale-probe')).toHaveTextContent('ar');
  });

  it('keeps data-action / data-value / role on the language buttons', async () => {
    render(<Tree locale="en" />);
    const group = await languageGroup();
    for (const value of ['ar', 'en'] as const) {
      const button = langButton(group, value);
      expect(button).toHaveAttribute('role', 'radio');
      expect(button).toHaveAttribute('aria-checked', String(value === 'en'));
    }
  });

  it('still selects when the pressed button is replaced before any click is dispatched', async () => {
    const view = render(<Tree locale="ar" epoch={0} />);
    const group = await languageGroup();
    const pressed = langButton(group, 'en');
    fireEvent.pointerDown(pressed, { button: 0 });
    // The locale change re-renders the tree; additionally force a full remount of the section, to simulate a
    // hypothesised WebView2 failure (cause unconfirmed), and never dispatch the click.
    view.rerender(<Tree locale="ar" epoch={1} />);
    await act(async () => {});
    expect(pressed.isConnected).toBe(false);
    expect(screen.getByTestId('locale-probe')).toHaveTextContent('en');
  });

  it('theme radios activate on pointerDown too', async () => {
    render(<Tree locale="en" />);
    const group = await waitFor(() => screen.getByRole('radiogroup', { name: 'Theme' }));
    const dark = group.querySelector<HTMLElement>(
      '[data-action="settings.theme.set"][data-value="dark"]'
    );
    if (!dark) throw new Error('no dark theme button');
    expect(dark).toHaveAttribute('aria-checked', 'false');
    fireEvent.pointerDown(dark, { button: 0 });
    await waitFor(() =>
      expect(
        screen.getByRole('radiogroup', { name: 'Theme' }).querySelector('[data-value="dark"]')
      ).toHaveAttribute('aria-checked', 'true')
    );
  });

  it('keyboard Enter on a language button still works (native click, detail 0)', async () => {
    render(<Tree locale="ar" />);
    const group = await languageGroup();
    const en = langButton(group, 'en');
    en.focus();
    fireEvent.keyDown(en, { key: 'Enter' });
    fireEvent.click(en, { detail: 0 });
    await waitFor(() => expect(screen.getByTestId('locale-probe')).toHaveTextContent('en'));
  });
});
