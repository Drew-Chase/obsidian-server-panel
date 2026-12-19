import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "react-router";
import "./css/index.css";
import "./i18n";
import "virtual:bundled-icons";
import { queryClient } from "./api/queryClient";
import { router } from "./routes";
import { installStaleChunkReload } from "./components/errors/staleChunk";
import { installScrollbars } from "./scrollbars";

installScrollbars();
installStaleChunkReload();

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>
  </StrictMode>,
);
