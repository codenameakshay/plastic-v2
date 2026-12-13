// Chromium's software raster caches each downscaled image at a mip level, and builds a missing
// level by scaling the smallest cached level that is larger (SoftwareImageDecodeCache::
// FindCachedCandidate). Earlier frames would decide which level that is, so a frame's pixels would
// depend on the frames drawn before it. Build every level once, largest first, one raster each:
// all later draws then find their exact level, and a level rebuilt after a purge comes from the
// same parent. ponytail: covers full-image draws; a subrect src (object-fit, sprites) keys its own levels.
export async function warmImageMips(page, assets) {
  const images = Object.values(assets ?? {}).filter((a) => a.kind === "image");
  if (!images.length) return;
  await page.evaluate((urls) => {
    const box = document.createElement("div");
    box.id = "__plastic_warm";
    box.style.cssText = "position:fixed;left:0;top:0";
    box.append(...urls.map((src) => Object.assign(new Image(), { src })));
    document.body.append(box);
    return Promise.all([...box.children].map((img) => img.decode()));
  }, images.map((a) => a.url));
  // cc::MipMapUtil level sizes: each axis rounds up, down to 1x1.
  for (let level = 1; images.some((a) => Math.max(a.width, a.height) > 1 << (level - 1)); level++) {
    const sizes = images.map((a) => [a.width, a.height].map((n) => Math.max(1, (n + (1 << level) - 1) >> level)));
    await page.evaluate((sizes) => [...document.getElementById("__plastic_warm").children].forEach((img, i) => {
      img.style.cssText = `position:absolute;left:0;top:0;width:${sizes[i][0]}px;height:${sizes[i][1]}px`;
    }), sizes);
    // A screenshot waits for the raster, so this level is cached before the next one asks for a parent.
    await page.screenshot({ clip: { x: 0, y: 0, width: 1, height: 1 } });
  }
  await page.evaluate(() => document.getElementById("__plastic_warm").remove());
}
