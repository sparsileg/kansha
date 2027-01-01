// Where the tour's box goes: beside what it points at, never over it if
// there is room, always inside the window.

export interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

const GAP = 12;
const EDGE = 8;

/** The box's top left corner. With no target: the middle of the window. */
export function place(
  target: Box | null,
  box: { width: number; height: number },
  win: { width: number; height: number },
): { left: number; top: number } {
  const clamp = (v: number, size: number, max: number) => Math.max(EDGE, Math.min(v, max - size - EDGE));
  const at = (left: number, top: number) => ({
    left: clamp(left, box.width, win.width),
    top: clamp(top, box.height, win.height),
  });
  const middle = at((win.width - box.width) / 2, (win.height - box.height) / 2);
  if (!target) return middle;
  const right = target.left + target.width;
  const bottom = target.top + target.height;
  if (bottom + GAP + box.height + EDGE <= win.height) return at(target.left, bottom + GAP);
  if (right + GAP + box.width + EDGE <= win.width) return at(right + GAP, target.top);
  if (target.left - GAP - box.width >= EDGE) return at(target.left - GAP - box.width, target.top);
  if (target.top - GAP - box.height >= EDGE) return at(target.left, target.top - GAP - box.height);
  // It fills the window: in the middle of it.
  return at(target.left + (target.width - box.width) / 2, target.top + (target.height - box.height) / 2);
}
