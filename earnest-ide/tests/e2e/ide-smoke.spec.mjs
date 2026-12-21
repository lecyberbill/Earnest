import { test, expect } from '@playwright/test';

test.describe('Earnest IDE UI Smoke E2E', () => {
  test('loads without uncaught app errors and core panels are visible', async ({ page }) => {
    const pageErrors = [];
    page.on('pageerror', (err) => {
      if (!err.message.includes('anonymous define call')) {
        pageErrors.push(err.message);
      }
    });

    await page.goto('/');
    await expect(page.locator('#btn-doctor-run')).toBeVisible();
    await expect(page.locator('#btn-open-settings')).toBeVisible();
    await expect(page.locator('#act-btn-stats')).toBeVisible();
    expect(pageErrors).toEqual([]);
  });

  test('opens Stats panel and fetches deliveries', async ({ page }) => {
    await page.goto('/');
    await page.click('#act-btn-stats');
    await expect(page.locator('#view-stats')).toBeVisible();
  });

  test('Doctor endpoint returns valid JSON status', async ({ page }) => {
    const resp = await page.request.get('/api/ide/doctor');
    expect(resp.status()).toBe(200);
    const data = await resp.json();
    expect(data).toHaveProperty('status');
  });
});
