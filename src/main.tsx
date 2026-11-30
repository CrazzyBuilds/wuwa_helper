import { StrictMode, Suspense, lazy, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import "./styles.css";

const App = lazy(() => import("./app/App").then((module) => ({ default: module.App })));
const OverlayHud = lazy(() =>
  import("./features/overlay/OverlayHud").then((module) => ({ default: module.OverlayHud })),
);

type WindowKind = "overlay" | "dashboard";

function getWindowKind(): WindowKind {
  return window.location.hash === "#/overlay" ? "overlay" : "dashboard";
}

function RootWindowRouter() {
  const [windowKind, setWindowKind] = useState<WindowKind>(getWindowKind);

  useEffect(() => {
    const handleHashChange = () => {
      setWindowKind(getWindowKind());
    };
    window.addEventListener("hashchange", handleHashChange);
    return () => {
      window.removeEventListener("hashchange", handleHashChange);
    };
  }, []);

  return <Suspense fallback={null}>{windowKind === "overlay" ? <OverlayHud /> : <App />}</Suspense>;
}

const rootElement = document.getElementById("root");
if (rootElement) {
  createRoot(rootElement).render(
    <StrictMode>
      <RootWindowRouter />
    </StrictMode>,
  );
}
