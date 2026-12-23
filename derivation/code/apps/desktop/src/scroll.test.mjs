import test from 'node:test'
import assert from 'node:assert/strict'
import { extentDirection, followExtent } from './scroll.ts'

test('keeps a fully visible object stable and reveals both edges when needed', () => {
  assert.equal(followExtent(0, { start: 20, end: 90 }, 100, 10, 1), 0)
  const right = followExtent(0, { start: 80, end: 130 }, 100, 10, 1)
  assert.ok(right + 90 >= 130 && right + 10 <= 80)
  const left = followExtent(70, { start: 20, end: 60 }, 100, 10, -1)
  assert.ok(left + 10 <= 20 && left + 90 >= 60)
})

test('long objects follow the moving edge', () => {
  const extent = { start: 20, end: 200 }
  assert.equal(followExtent(0, extent, 100, 10, 1), 110)
  assert.equal(followExtent(110, extent, 100, 10, -1), 10)
})

test('resizing changes direction even when the start stays fixed', () => {
  const previous = { start: 20, end: 60 }
  assert.equal(extentDirection(previous, { start: 20, end: 80 }, -1), 1)
  assert.equal(extentDirection(previous, { start: 20, end: 40 }, 1), -1)
  assert.equal(extentDirection(previous, previous, -1), -1)
})
