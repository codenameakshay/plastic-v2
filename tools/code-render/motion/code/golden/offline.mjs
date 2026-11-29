import { appendFileSync } from "node:fs";
import { chromium } from "playwright-core";

const report = entry => appendFileSync(process.env.PLASTIC_OFFLINE_TRACE, JSON.stringify(entry) + "\n");
const launch = chromium.launch.bind(chromium);
chromium.launch = async options => {
  const browser = await launch(options);
  const openPage = browser.newPage.bind(browser);
  browser.newPage = async options => {
    const page = await openPage({ ...options, offline: true, serviceWorkers: "block" });
    page.on("request", request => {
      if (!request.url().startsWith("data:")) report({ request: request.url() });
    });
    page.on("websocket", socket => report({ request: socket.url() }));
    const watchFont = () => {
      window.__fontAtCreation = {};
      window.FontFace = new Proxy(FontFace, {
        construct(target, args) {
          const font = Reflect.construct(target, args);
          window.__fontAtCreation[font.family] = font.status;
          return font;
        },
      });
    };
    const setContent = page.setContent.bind(page);
    page.setContent = (html, options) => setContent(
      html.replace("<body>", `<body><script>(${watchFont})()</script>`), options);
    const screenshot = page.screenshot.bind(page);
    page.screenshot = async options => {
      report(await page.evaluate(() => ({
        created: window.__fontAtCreation,
        registered: Object.fromEntries(Array.from(document.fonts, font => [font.family, font.status])),
      })));
      return screenshot(options);
    };
    return page;
  };
  return browser;
};
