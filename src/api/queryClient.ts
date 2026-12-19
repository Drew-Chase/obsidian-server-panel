import { QueryClient } from "@tanstack/react-query";
import { ApiError, onUnauthorized } from "./client";
import { currentUserKey } from "./session";

export const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: 15_000,
      gcTime: 30 * 60_000,
      refetchOnWindowFocus: false,
      retry: (failures, error) => !(error instanceof ApiError && error.status < 500) && failures < 2,
    },
  },
});

onUnauthorized(() => void queryClient.invalidateQueries({ queryKey: currentUserKey }));
