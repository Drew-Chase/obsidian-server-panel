import { MutationCache, QueryCache, QueryClient } from "@tanstack/react-query";
import { ApiError, onUnauthorized } from "./client";
import { currentUserKey, TWO_FACTOR_SETUP_REQUIRED } from "./session";

function recheckEnrolment(error: Error) {
  if (error instanceof ApiError && error.code === TWO_FACTOR_SETUP_REQUIRED) {
    void queryClient.invalidateQueries({ queryKey: currentUserKey });
  }
}

export const queryClient = new QueryClient({
  queryCache: new QueryCache({ onError: recheckEnrolment }),
  mutationCache: new MutationCache({ onError: recheckEnrolment }),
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
