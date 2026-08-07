import React from "react";
import ReactDOM from "react-dom/client";
import "./index.css";
import App from "./App";
import DeviceControlWindow from "./windows/DeviceControlWindow";
import { I18nProvider } from "./i18n";

const isDeviceWindow = window.location.pathname === '/device-window';

// StrictMode double-invokes mount effects, which is problematic here because
// device mount effects open ADB / start scrcpy-server. Keep StrictMode in dev
// so we still catch effect-cleanup bugs, but disable it in production.
const Root: React.ComponentType<{ children: React.ReactNode }> = import.meta.env.PROD
  ? ({ children }) => <>{children}</>
  : ({ children }) => <React.StrictMode>{children}</React.StrictMode>;

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <Root>
    <I18nProvider>
      {isDeviceWindow ? <DeviceControlWindow /> : <App />}
    </I18nProvider>
  </Root>,
);
