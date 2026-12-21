import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: '.',
  timeout: 30_000,
  retries: 0,
  use: {
    baseURL: 'http://127.0.0.1:4199',
    channel: 'msedge',
    headless: true,
  },
  webServer: {
    command: 'cargo run --manifest-path ../../core/Cargo.toml --bin earnest-ide-core -- --port 4199',
    url: 'http://127.0.0.1:4199',
    reuseExistingServer: !process.env.CI,
    timeout: 120_000,
  },
});
