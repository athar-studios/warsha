import { invoke } from '@tauri-apps/api/core';
import type { WarshaClient } from '@warsha/client';
import { I18nProvider, useT } from '@warsha/i18n/v3';
import { useRadioGeometryFallback } from '@warsha/ui/v3';
import '@warsha/ui/v3/fonts.css';
import React, { useEffect, useState } from 'react';

import { PointerTracePanel } from '../components/PointerTracePanel';
import { Frame } from '../pages/frame/Frame';
import { RouteOutlet, RouterProvider } from '../router';
import { WebMcpBridge } from '../webmcp/WebMcpBridge';

import { CapabilitiesProvider } from './CapabilitiesContext';
import { ClientProvider, useClient, useClientResolved } from './ClientContext';
import { DataReadyProvider } from './DataReadyContext';
import { DensityProvider } from './DensityContext';
import { ThemeProvider } from './ThemeContext';
import { decideStartupRoute, type StartupErrorKey } from './startup';

export interface V3AppProps {
  client?: WarshaClient | null;
  initialRoute?: string;
}

interface StartupFailure {
  key: StartupErrorKey;
  detail: string | null;
}

function V3AppInner({ initialRoute }: { initialRoute?: string }): React.ReactElement {
  const client = useClient();
  const clientResolved = useClientResolved();
  const t = useT();
  // CLEAN-17: one document-level geometric radio fallback + the opt-in pointer trace, installed once for the app.
  useRadioGeometryFallback();
  const [startupRoute, setStartupRoute] = useState<string | null>(initialRoute ?? null);
  const [startupError, setStartupError] = useState<StartupFailure | null>(null);

  useEffect(() => {
    if (initialRoute) {
      setStartupRoute(initialRoute);
      return;
    }
    if (!clientResolved) {
      return;
    }

    const readConfig = async (key: string): Promise<string> => {
      try {
        return await invoke<string>('get_config', { key });
      } catch {
        return '';
      }
    };

    decideStartupRoute({ readConfig, client })
      .then((decision) => {
        setStartupRoute(decision.route);
        setStartupError(
          decision.error === undefined
            ? null
            : { key: decision.error, detail: decision.errorDetail ?? null }
        );
      })
      .catch((err) => {
        setStartupRoute('/');
        setStartupError({
          key: 'startup.errors.unexpected',
          detail: err instanceof Error ? err.message : String(err),
        });
      });
  }, [initialRoute, client, clientResolved]);

  return (
    <RouterProvider initialPath={startupRoute ?? '/'}>
      <WebMcpBridge />
      <PointerTracePanel />
      <Frame>
        {startupError !== null && (
          <div className="v3-danger-banner" role="alert">
            {t(startupError.key)}
            {startupError.detail !== null && (
              <span className="v3-danger-detail" dir="auto">
                {' '}
                {startupError.detail}
              </span>
            )}
          </div>
        )}
        <RouteOutlet />
      </Frame>
    </RouterProvider>
  );
}

export function V3App({ client, initialRoute }: V3AppProps): React.ReactElement {
  return (
    <ClientProvider client={client}>
      <CapabilitiesProvider client={client ?? undefined}>
        <I18nProvider>
          <ThemeProvider>
            <DensityProvider>
              <DataReadyProvider>
                <V3AppInner initialRoute={initialRoute} />
              </DataReadyProvider>
            </DensityProvider>
          </ThemeProvider>
        </I18nProvider>
      </CapabilitiesProvider>
    </ClientProvider>
  );
}

export default V3App;
