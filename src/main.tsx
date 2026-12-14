import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./styles.css";
import { initTheme } from "./lib/useTheme";

// Apply the saved theme before the first paint to avoid a flash of the wrong
// colour scheme. The CSP forbids inline boot scripts, so this runs here.
initTheme();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
