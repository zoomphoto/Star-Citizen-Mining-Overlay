import React from "react";
import ReactDOM from "react-dom/client";
import "./index.css";
import { SettingsApp } from "./SettingsApp";
import { InteractiveApp } from "./InteractiveApp";

const isInteractive = window.location.hash.includes("interactive");

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    {isInteractive ? <InteractiveApp /> : <SettingsApp />}
  </React.StrictMode>
);
