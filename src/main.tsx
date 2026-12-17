import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./styles.css";
import App from "./App";
import { isMac, showWindow } from "./lib/native";

if (isMac) document.documentElement.classList.add("mac");

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);

// The window starts hidden and opens once the first frame is rendered, so there is never a white flash.
// (requestAnimationFrame does not fire in a hidden window on Linux, so a timer is used.)
setTimeout(() => void showWindow(), 30);
