import { defineConfig } from '@playwright/test';

// Runs the UI against the in-memory mock backend (plain browser, no Tauri) in the installed
// Google Chrome, so no Playwright browser download is needed.
const port = 5188;

export default defineConfig({
  testDir: 'e2e',
  testMatch: '*.e2e.ts', // not *.spec/*.test: keeps vitest from collecting these
  fullyParallel: true,
  retries: process.env.CI ? 1 : 0,
  reporter: process.env.CI ? 'github' : 'list',
  use: {
    baseURL: `http://localhost:${port}`,
    channel: 'chrome',
    viewport: { width: 1280, height: 800 },
    trace: 'retain-on-failure',
  },
  webServer: {
    command: `npx vite --port ${port} --strictPort`,
    url: `http://localhost:${port}`,
    reuseExistingServer: !process.env.CI,
  },
});
