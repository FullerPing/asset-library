import { currentMonitor, getCurrentWindow, LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize } from "@tauri-apps/api/window";

const FULL_MIN = new LogicalSize(900, 560);
let before: { size: PhysicalSize; at: PhysicalPosition; max: boolean } | null = null;

/** Shrinks the window to a slim panel at the right edge of the screen that stays above other apps. */
export async function openSidekick() {
  const w = getCurrentWindow();
  const max = await w.isMaximized();
  if (max) await w.unmaximize();
  before = { size: await w.innerSize(), at: await w.outerPosition(), max };
  const m = await currentMonitor();
  await w.setMinSize(new LogicalSize(320, 420));
  if (m) {
    const s = m.scaleFactor;
    const [x, y, width, height] = [m.position.x / s, m.position.y / s, m.size.width / s, m.size.height / s];
    const h = Math.min(860, height - 120);
    await w.setSize(new LogicalSize(372, h));
    await w.setPosition(new LogicalPosition(x + width - 372 - 16, y + (height - 48 - h) / 2));
  }
  await w.setAlwaysOnTop(true);
}
export async function closeSidekick() {
  const w = getCurrentWindow();
  await w.setAlwaysOnTop(false);
  if (before) {
    await w.setSize(before.size);
    await w.setPosition(before.at);
    if (before.max) await w.maximize();
  }
  await w.setMinSize(FULL_MIN);
}
