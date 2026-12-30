import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./styles.css";
import App from "./App";
import Bubble from "./screens/Bubble";
import { isMac, showWindow } from "./lib/native";

if (isMac) document.documentElement.classList.add("mac");

// The floating quick-apply button is its own small window running the same app code.
const isBubble = new URLSearchParams(location.search).has("bubble");

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {isBubble ? <Bubble /> : <App />}
  </StrictMode>,
);

// The window starts hidden and opens once the first frame is rendered, so there is never a white flash.
// (requestAnimationFrame does not fire in a hidden window on Linux, so a timer is used.)
if (!isBubble) setTimeout(() => void showWindow(), 30);
