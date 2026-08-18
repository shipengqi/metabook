import React from "react";
import ReactDOM from "react-dom/client";
import "./index.css";
import App from "./App";
import DeviceControlWindow from "./windows/DeviceControlWindow";
import { I18nProvider } from "./i18n";
import { TauriClientProvider } from "./services/TauriClientContext";

const isDeviceWindow = window.location.pathname === '/device-window';

// StrictMode double-invokes mount effects, which is problematic here because
// device mount effects open ADB / start scrcpy-server. Keep StrictMode in dev
// so we still catch effect-cleanup bugs, but disable it in production.
const Root: React.ComponentType<{ children: React.ReactNode }> = import.meta.env.PROD
  ? ({ children }) => <>{children}</>
  : ({ children }) => <React.StrictMode>{children}</React.StrictMode>;

// `TauriClientProvider` (no `value` prop) supplies the production
// `defaultTauriClient` singleton to every descendant via `useTauriClient()`.
// Tests inject a `FakeTauriClient` by mounting their own provider inside.
ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <Root>
    <TauriClientProvider>
      <I18nProvider>
        {isDeviceWindow ? <DeviceControlWindow /> : <App />}
      </I18nProvider>
    </TauriClientProvider>
  </Root>,
);
