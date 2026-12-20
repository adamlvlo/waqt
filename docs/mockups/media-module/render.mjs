// Renders index.html to one PNG per design plus an overview.
// node docs/mockups/media-module/render.mjs
import { createRequire } from 'node:module';
const { chromium } = createRequire(import.meta.url)('playwright');
import { fileURLToPath, pathToFileURL } from 'node:url';
import path from 'node:path';

const dir = path.dirname(fileURLToPath(import.meta.url));
const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1872, height: 900 }, deviceScaleFactor: 2 });
await page.goto(pathToFileURL(path.join(dir, 'index.html')).href);
await page.evaluate(() => document.fonts.ready);
const names = ['classic', 'long-timeline', 'cover-colour', 'edge-slider', 'diamond-thumb'];
for (let i = 0; i < names.length; i++) {
  await page.locator(`#design-${i + 1}`).screenshot({ path: path.join(dir, `${i + 1}-${names[i]}.png`) });
}
await page.screenshot({ path: path.join(dir, 'all-five.png'), fullPage: true });
await browser.close();

// The combined design on its own page.
const b2 = await chromium.launch();
const p2 = await b2.newPage({ viewport: { width: 1872, height: 600 }, deviceScaleFactor: 2 });
await p2.goto(pathToFileURL(path.join(dir, 'index.html')).href + '#combined');
await p2.evaluate(() => document.fonts.ready);
await p2.screenshot({ path: path.join(dir, 'combined.png'), fullPage: true });
await b2.close();
