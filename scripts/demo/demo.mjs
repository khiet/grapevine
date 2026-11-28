// Capture the real popover on the fake backend and render the README GIF.
//
// Setup (Playwright is deliberately not a project dependency):
//     npm ci && npm i --no-save playwright && npx playwright install chromium
// Run from the repo (needs ffmpeg on PATH):
//     node scripts/demo/demo.mjs [--output docs/assets/grapevine.gif]
//
// Every PR in fixture.ts is fictional; the people and repo owners are real GitHub
// accounts whose avatars are fetched at capture time, so capturing needs
// network. Nothing else touches GitHub, and nothing touches the Keychain or
// the Rust backend: popover.tsx runs the real App on the fake backend from
// src/backend, so the demo shows exactly what the frontend renders for the
// Snapshot in fixture.ts.

import { execFileSync } from "node:child_process";
import { mkdtempSync, mkdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { createServer } from "vite";

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const outputArg = process.argv.indexOf("--output");
const OUTPUT = resolve(
  REPO,
  outputArg > -1 ? process.argv[outputArg + 1] : "docs/assets/grapevine.gif",
);
const TZ = "Europe/London";
const NOW = "2026-09-30T15:42:00+01:00";

// Avatars for every author and repo owner in fixture.ts, keyed by login and
// inlined as data URIs so every frame renders them without waiting on a load.
const AVATARS = {};
const ACCOUNT_IDS = {
  khiet: 310614,
  doutatsu: 4270980,
  maxliddiard: 161249553,
  dependabot: 49699333,
  teampave: 40337291,
  fuseinsight: 176946223,
};
for (const [login, id] of Object.entries(ACCOUNT_IDS)) {
  const url = `https://avatars.githubusercontent.com/u/${id}?v=4`;
  const avatar = await fetch(url);
  if (!avatar.ok) throw new Error(`fetching ${url}: ${avatar.status}`);
  AVATARS[login] = `data:${avatar.headers.get("content-type")};base64,${Buffer.from(await avatar.arrayBuffer()).toString("base64")}`;
}

async function capture(baseUrl, dir) {
  const browser = await chromium.launch();
  const context = await browser.newContext({
    viewport: { width: 1120, height: 760 },
    // Drawn at 2x so text stays sharp where the README shows it downscaled.
    deviceScaleFactor: 2,
    timezoneId: TZ,
    locale: "en-GB",
    colorScheme: "light",
  });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  page.on("console", (msg) => msg.type() === "error" && errors.push(msg.text()));
  await page.clock.setFixedTime(new Date(NOW));
  // Read by popover.tsx, which builds the fixture Snapshot around them.
  await page.addInitScript((avatars) => {
    window.DEMO_AVATARS = avatars;
  }, AVATARS);
  await page.goto(`${baseUrl}/scripts/demo/demo.html`);
  const app = page.frameLocator("#popover");
  await app.locator(".pr-row").first().waitFor({ state: "attached" });

  const frames = [];
  async function pointAt(locator) {
    const box = await locator.boundingBox();
    await page.evaluate(
      ([x, y]) => {
        const cursor = document.getElementById("cursor");
        cursor.style.left = `${x - 3.7}px`;
        cursor.style.top = `${y - 1.8}px`;
        cursor.removeAttribute("hidden");
      },
      [box.x + box.width / 2, box.y + box.height / 2],
    );
  }
  const hideCursor = () =>
    page.evaluate(() => document.getElementById("cursor").setAttribute("hidden", ""));
  const trayCount = () => page.locator("#tray-count").textContent();
  async function snap(duration) {
    const file = join(dir, `frame-${String(frames.length).padStart(3, "0")}.png`);
    await page.screenshot({ path: file });
    frames.push({ file, duration });
  }
  const setOpen = (open) =>
    page.evaluate((open) => {
      document.getElementById("popover").hidden = !open;
      document.getElementById("tray").classList.toggle("is-open", open);
    }, open);
  // Each label stays once it has landed, so the last frame carries them all.
  // The fixture is sized so every target fits the popover without scrolling;
  // a target that slipped under the footer or off an edge would be ringed
  // where nothing shows.
  // `target` is one locator, or several that one ring takes in together.
  async function label(target, side, text, chipY) {
    const boxes = [];
    for (const part of [target].flat()) {
      const inView = await part.evaluate((el) => {
        // Not a hit test: it would miss a target another element lies over.
        const { left, top, right, bottom } = el.getBoundingClientRect();
        const footer = document.querySelector(".sync-status");
        const floor =
          footer && !footer.contains(el) ? footer.getBoundingClientRect().top : window.innerHeight;
        return left >= 0 && right <= window.innerWidth && top >= 0 && bottom <= floor;
      });
      if (!inView) throw new Error(`"${text}" has no visible target`);
      boxes.push(await part.boundingBox());
    }
    const x = Math.min(...boxes.map((box) => box.x));
    const y = Math.min(...boxes.map((box) => box.y));
    const union = {
      x,
      y,
      width: Math.max(...boxes.map((box) => box.x + box.width)) - x,
      height: Math.max(...boxes.map((box) => box.y + box.height)) - y,
    };
    await page.evaluate((args) => window.callout(...args), [union, side, text, chipY ?? null]);
  }
  const row = (number) => app.locator("li", { hasText: number });
  // The state the row shows. Its end bar holds an unseen copy of the words,
  // which keeps the action bar from opening over them.
  const state = (number) => row(number).locator(".pr-row .pr-state");
  const action = (number, name) => row(number).locator(".pr-action", { hasText: name });

  // Mine starts folded; it is opened off-camera so every labelled row is in
  // view without scrolling. #1295 is merged off-camera too, in its two
  // clicks, so its row already says what was done. The first row is then
  // selected from the filter, which adds Enter to the keys the footer shows.
  await setOpen(true);
  await app.locator(".pr-section-toggle", { hasText: "Mine" }).click();
  await row("#2320").waitFor();
  await action("#1295", "Merge").click();
  await row("#1295").locator(".pr-action.is-armed").click();
  await state("#1295").filter({ hasText: "Merged" }).waitFor();
  // The clicks left the selection on #1295. Escape hands the keys back to
  // the filter, and Up from there walks the selection to the first row.
  await page.keyboard.press("Escape");
  const first = app.locator("li.is-selected", { hasText: "#1284" });
  for (let presses = 0; presses < 5 && !(await first.count()); presses++) {
    await app.locator(".header-search-input").press("ArrowUp");
  }
  await first.waitFor();
  await app.locator(".key-hint", { hasText: "Open" }).waitFor();
  await page.mouse.move(2, 400);
  // Let the chevron finish its rotation before any frame is taken.
  await page.waitForTimeout(400);
  await setOpen(false);

  const tray = page.locator("#tray");
  await pointAt(tray);
  await snap(900);
  await setOpen(true);
  await hideCursor();
  if ((await trayCount()) !== "5") throw new Error("tray should show 5");
  // The targets on the right down to the second row sit close together, so
  // their chips are spread by hand, in the targets' own top-to-bottom order
  // so no two lines cross. The second slot (90) is left for Light or dark,
  // which lands last, and the third (135) for the snooze pick.
  const BEAT = 1700;
  await label(tray, "right", "5 PRs waiting on you", 50);
  await snap(BEAT);
  await label(app.locator(".pr-section-pinned .pr-section-label"), "left", "Todo is the tray number");
  await snap(BEAT);
  await label(row("#415").locator(".pr-updated"), "right", "Your turn first, and for how long", 175);
  await snap(BEAT);
  await label(state("#415"), "right", "Only required checks count", 215);
  await snap(BEAT);
  await label(state("#2320"), "right", "Merge queue position and ETA");
  await snap(BEAT);
  await label(state("#2317"), "right", "Your team was asked to review");
  await snap(BEAT);
  await label(app.locator(".pr-deploy"), "right", "Deploy status after merge");
  await snap(BEAT);
  await label(app.locator(".header-search"), "left", "Filter every repo");
  await snap(BEAT);
  await label(row("#1284").locator(".pr-unread"), "left", "Unread from people, never bots", 150);
  await snap(BEAT);
  await label(state("#1301"), "right", "Copilot stopped to ask you");
  await snap(BEAT);
  await label(state("#1295"), "right", "Merge it from the row");
  await snap(BEAT);
  // A row's action bar shows while the row is hovered or holds keyboard
  // focus, so two rows can have theirs open at once: #2322 under the
  // pointer, #1284 by focus. The bar opens beside the row's state, and a
  // bar's ring takes in both, so its line never crosses the state.
  await row("#2322").hover();
  await label(
    [action("#2322", "Fix with Copilot"), state("#2322")],
    "right",
    "Ask Copilot to fix a conflict",
  );
  await snap(BEAT);
  // S on a row opens its pick of durations, which stands down by itself
  // after a few seconds: it is opened last, and every frame from here to the
  // end is taken before it goes.
  await row("#1284").locator(".pr-row").focus();
  await page.keyboard.press("s");
  const pick = row("#1284").getByRole("group", { name: "Snooze for" });
  await label([pick, state("#1284")], "right", "Snooze, and pick how long", 135);
  await snap(BEAT);
  // Focus in a row changes the keys the footer offers, so the footer is
  // ringed only now, around the hints it rests on.
  await label(app.locator(".key-hints"), "left", "Drive it from the keyboard");
  await snap(BEAT);
  await page.evaluate(() => document.getElementById("os").removeAttribute("hidden"));
  // The loop rests on the summary, then shows it again in the dark palette.
  await snap(2700);
  await app.locator("html").evaluate((root) => {
    root.dataset.theme = "dark";
  });
  await label(app.getByRole("button", { name: "Settings" }), "right", "Light or dark", 90);
  await snap(3500);

  if (!(await pick.isVisible())) throw new Error("the snooze pick closed mid-capture");
  // No PR was opened or snoozed, so the count must not have moved.
  if ((await trayCount()) !== "5") throw new Error("tray should still show 5");
  const chips = await page.locator(".chip").evaluateAll((nodes) =>
    nodes.map((node) => {
      const { left, top, right, bottom } = node.getBoundingClientRect();
      return { text: node.textContent, left, top, right, bottom };
    }),
  );
  if (chips.length !== 15) throw new Error(`want 15 labels, got ${chips.length}`);
  const popoverBox = await page.locator("#popover").boundingBox();
  for (const [i, a] of chips.entries()) {
    if (a.left < 0 || a.right > 1120) throw new Error(`"${a.text}" runs off the stage`);
    if (a.right > popoverBox.x && a.left < popoverBox.x + popoverBox.width) {
      throw new Error(`"${a.text}" covers the popover`);
    }
    for (const b of chips.slice(i + 1)) {
      if (a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom) {
        throw new Error(`"${a.text}" overlaps "${b.text}"`);
      }
    }
  }
  const total = frames.reduce((sum, frame) => sum + frame.duration, 0);
  if (total !== 30900) throw new Error(`loop is ${total}ms, want 30900`);

  await browser.close();
  if (errors.length) throw new Error(`page errors:\n${errors.join("\n")}`);
  return frames;
}

function encode(frames, dir) {
  // The concat demuxer takes per-frame durations; the last entry is repeated
  // because the demuxer ignores the final duration.
  const list = frames
    .map(({ file, duration }) => `file '${file}'\nduration ${duration / 1000}`)
    .concat(`file '${frames.at(-1).file}'`)
    .join("\n");
  const listFile = join(dir, "frames.txt");
  writeFileSync(listFile, list);
  mkdirSync(dirname(OUTPUT), { recursive: true });
  // One palette across all frames avoids colour flicker between frames.
  execFileSync("ffmpeg", [
    "-v", "error", "-y",
    "-f", "concat", "-safe", "0", "-i", listFile,
    "-filter_complex",
    "[0:v]split[a][b];[a]palettegen=max_colors=192:stats_mode=full[p];[b][p]paletteuse=dither=none:diff_mode=rectangle",
    "-fps_mode", "vfr", "-loop", "0",
    OUTPUT,
  ]);
}

const server = await createServer({
  root: REPO,
  configFile: join(REPO, "vite.config.ts"),
  server: { port: 1430, strictPort: false },
  logLevel: "error",
});
await server.listen();
const dir = mkdtempSync(join(tmpdir(), "grapevine-demo-"));
try {
  const frames = await capture(server.resolvedUrls.local[0].replace(/\/$/, ""), dir);
  encode(frames, dir);
  const seconds = frames.reduce((sum, f) => sum + f.duration, 0) / 1000;
  console.log(
    `${OUTPUT}: ${seconds.toFixed(1)}s, ${frames.length} frames, ${Math.round(statSync(OUTPUT).size / 1024)} KiB`,
  );
} finally {
  rmSync(dir, { recursive: true, force: true });
  await server.close();
}
