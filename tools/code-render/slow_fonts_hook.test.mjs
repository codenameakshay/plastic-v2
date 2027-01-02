// Not a test: the font tests load this with --import to answer every page request late, as a slow disk
// would. The name keeps it out of the packaged app.
import { chromium } from "playwright-core";

const launch = chromium.launch.bind(chromium);
chromium.launch = async (options) => {
  const browser = await launch(options);
  const newPage = browser.newPage.bind(browser);
  browser.newPage = async (pageOptions) => {
    const page = await newPage(pageOptions);
    const route = page.route.bind(page);
    page.route = (url, handler) => route(url, async (r) => {
      await new Promise((resolve) => setTimeout(resolve, 1000));
      return handler(r);
    });
    return page;
  };
  return browser;
};
