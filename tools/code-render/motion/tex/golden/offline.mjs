import { appendFileSync } from "node:fs";
import { chromium } from "playwright-core";

const report = event => appendFileSync(process.env.PLASTIC_TEX_OFFLINE_TRACE, JSON.stringify(event) + "\n");
const launch = chromium.launch.bind(chromium);
chromium.launch = async options => {
  const browser = await launch(options);
  const open = browser.newPage.bind(browser);
  browser.newPage = async options => {
    const page = await open({ ...options, offline: true, serviceWorkers: "block" });
    page.on("request", request => {
      if (!request.url().startsWith("data:")) report({ request: request.url() });
    });
    page.on("websocket", socket => report({ request: socket.url() }));
    const screenshot = page.screenshot.bind(page);
    page.screenshot = async options => {
      const frame = await page.evaluate(() => ({
        offline: !navigator.onLine,
        outlines: document.querySelectorAll("#stage svg path").length,
        drawn: document.querySelectorAll("#stage svg path[stroke-dasharray]").length,
        fallbacks: document.querySelectorAll("#stage svg text, #stage svg use, #stage svg image").length,
      }));
      const png = await screenshot(options);
      report(frame);
      return png;
    };
    return page;
  };
  return browser;
};
