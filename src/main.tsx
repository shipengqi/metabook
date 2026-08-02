import React from "react";
import ReactDOM from "react-dom/client";
import "./index.css";
import App from "./App";
import DeviceControlWindow from "./windows/DeviceControlWindow";
import { I18nProvider } from "./i18n";

const isDeviceWindow = window.location.pathname === '/device-window';

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <I18nProvider>
      {isDeviceWindow ? <DeviceControlWindow /> : <App />}
    </I18nProvider>
  </React.StrictMode>,
);
