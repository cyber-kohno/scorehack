export type TimeExtent = { start: number; end: number }
export type ScrollDirection = -1 | 1

// Coordinates are measured in timeline pixels, excluding the pitch ruler.
export function followExtent(
  offset: number, extent: TimeExtent, width: number, margin: number, direction: ScrollDirection,
): number {
  if (width <= 0) return offset
  const padding = Math.min(Math.max(0, margin), width / 4)
  const { start, end } = extent
  const available = width - 2 * padding
  if (end - start > available) {
    // A long object cannot fit. Keep its moving edge visible.
    return Math.max(0, direction > 0 ? end - width + padding : start - padding)
  }
  const minOffset = Math.max(0, end - width + padding)
  const maxOffset = Math.max(0, start - padding)
  if (offset >= minOffset && offset <= maxOffset) return offset
  const preferred = direction > 0 ? end - width * 0.65 : start - width * 0.35
  return Math.max(minOffset, Math.min(maxOffset, preferred))
}

export function extentDirection(
  previous: TimeExtent, next: TimeExtent, direction: ScrollDirection,
): ScrollDirection {
  if (next.start !== previous.start) return next.start > previous.start ? 1 : -1
  if (next.end !== previous.end) return next.end > previous.end ? 1 : -1
  return direction
}
