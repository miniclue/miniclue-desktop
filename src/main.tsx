import './polyfills';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createRouter, RouterProvider } from '@tanstack/react-router';
import React from 'react';
import ReactDOM from 'react-dom/client';
import { DownloadProvider } from './components/providers/download-provider';
import { ThemeProvider } from './components/providers/theme-provider';
import { UpdateProvider } from './components/providers/update-provider';
import { Toaster } from './components/ui/sonner';
import { ModelProvider } from './lib/model-context';
import { routeTree } from './routeTree.gen';
import './index.css';

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: 1000 * 60, // 1 minute
      retry: 1,
    },
  },
});

const router = createRouter({
  routeTree,
  context: { queryClient },
  defaultPreload: 'intent',
});

declare module '@tanstack/react-router' {
  interface Register {
    router: typeof router;
  }
}

const rootElement = document.getElementById('root');
if (!rootElement) {
  throw new Error('Root element #root not found');
}

ReactDOM.createRoot(rootElement).render(
  <React.StrictMode>
    <QueryClientProvider client={queryClient}>
      <ModelProvider>
        <ThemeProvider>
          <DownloadProvider>
            <UpdateProvider>
              <Toaster />
              <RouterProvider router={router} />
            </UpdateProvider>
          </DownloadProvider>
        </ThemeProvider>
      </ModelProvider>
    </QueryClientProvider>
  </React.StrictMode>
);
