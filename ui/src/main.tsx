import React from "react";
import ReactDOM from "react-dom/client";
import "@fontsource-variable/inter";
import "@fontsource-variable/jetbrains-mono";
import { SettingsApp } from "./SettingsApp";
import { InteractiveApp } from "./InteractiveApp";
import "./index.css";

const isInteractive = window.location.hash.startsWith("#interactive");

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    {isInteractive ? <InteractiveApp /> : <SettingsApp />}
  </React.StrictMode>
);
