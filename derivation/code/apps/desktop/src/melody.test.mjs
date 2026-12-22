import test from 'node:test'
import assert from 'node:assert/strict'
import { canInsertMelodyNote, cursorFitsOutline, gridStart, isChordPitch, lastCursorStart, nextPitchInChord, nextPitchInScale, noteInStep, pronunciationToKana, stepCursor, unitForCursorAt, unitForNote, unitTicks } from './melody.ts'

const simple = { at: 0, value: 2 }
const compound = { at: 12, value: 3 }

test('input units and note alignment use the local meter', () => {
  assert.deepEqual([1, 2, 3].map(unit => unitTicks(unit, simple)), [1, 2, 4])
  assert.deepEqual([1, 2, 3].map(unit => unitTicks(unit, compound)), [1, 2, 6])
  assert.equal(gridStart(21, 3, compound), 18)
  assert.equal(unitForNote({ start: 18, end: 24 }, compound), 3)
  assert.equal(unitForNote({ start: 18, end: 24 }, compound, 2), 2)
  assert.equal(unitForNote({ start: 13, end: 19 }, compound), 1)
  assert.equal(unitForNote({ start: 14, end: 18 }, compound), 2)
})

test('cursor steps stop at meter boundaries in both directions', () => {
  assert.equal(stepCursor(10, 1, 3, simple, 12), 12)
  assert.equal(stepCursor(12, 1, 3, compound, 64), 18)
  assert.equal(stepCursor(12, -1, 3, simple, 64), 8)
  assert.equal(stepCursor(14, -1, 3, compound, 64), 12)
  assert.equal(stepCursor(0, -1, 3, simple, 64), 0)
})

test('arrows select notes only within the directional cursor step', () => {
  const previous = { id: 11, start: 3, end: 7, pitch: 68 }
  const next = { id: 12, start: 9, end: 13, pitch: 71 }
  const context = { note_previous: previous, note_here: null, note_next: next }
  assert.equal(noteInStep(8, 6, context), previous)
  assert.equal(noteInStep(8, 7, context), undefined)
  assert.equal(noteInStep(8, 10, context), next)
  assert.equal(noteInStep(8, 9, context), undefined)
  assert.equal(noteInStep(10, 12, { ...context, note_here: next }), next)
})

test('vocal pronunciation accepts a single romaji or kana mora', () => {
  assert.equal(pronunciationToKana('kya'), 'きゃ')
  assert.equal(pronunciationToKana('N'), 'ん')
  assert.equal(pronunciationToKana('カ'), 'か')
  assert.equal(pronunciationToKana('kana'), undefined)
  assert.equal(pronunciationToKana('abc'), undefined)
})

test('scale movement follows the active major or minor key and pitch limits', () => {
  assert.equal(nextPitchInScale(60, 0, 1), 62)
  assert.equal(nextPitchInScale(60, 0, -1), 59)
  assert.equal(nextPitchInScale(64, 12, -1), 63)
  assert.equal(nextPitchInScale(127, 0, 1), 127)
  assert.equal(nextPitchInScale(0, 0, -1), 0)
})

test('chord movement and guides use the same pitch classes across octaves', () => {
  const fMinor = (1 << 0) | (1 << 5) | (1 << 8)
  assert.equal(isChordPitch(68, fMinor), true)
  assert.equal(isChordPitch(67, fMinor), false)
  assert.equal(nextPitchInChord(67, fMinor, 1), 68)
  assert.equal(nextPitchInChord(68, fMinor, -1), 65)
  assert.equal(nextPitchInChord(127, fMinor, 1), 127)
  assert.equal(nextPitchInChord(67, 0, 1), 67)
})

test('the full cursor duration must fit, including after the outline is shortened', () => {
  const simple = { at: 0, value: 2 }
  const compound = { at: 12, value: 3 }
  assert.equal(cursorFitsOutline(14, 2, simple, 16), true)
  assert.equal(cursorFitsOutline(15, 2, simple, 16), false)
  assert.equal(cursorFitsOutline(15, 1, simple, 16), true)
  assert.equal(cursorFitsOutline(16, 1, simple, 16), false)
  assert.equal(cursorFitsOutline(12, 3, compound, 18), true)
  assert.equal(cursorFitsOutline(13, 3, compound, 18), false)
  assert.equal(lastCursorStart(3, compound, 24), 18)
})

test('landing at a chord start keeps the input unit whenever the grid and outline permit it', () => {
  assert.equal(unitForCursorAt(16, 3, simple, 32), 3)
  assert.equal(unitForCursorAt(16, 1, simple, 32), 1)
  assert.equal(unitForCursorAt(14, 3, simple, 32), 2)
  assert.equal(unitForCursorAt(15, 2, simple, 32), 1)
  assert.equal(unitForCursorAt(24, 3, compound, 28), 2)
  assert.equal(unitForCursorAt(24, 3, compound, 25), 1)
})

test('the melody cursor can insert only within the outline and without overlapping a note', () => {
  const held = { id: 1, start: 6, end: 10, pitch: 60 }
  const next = { id: 2, start: 12, end: 14, pitch: 72 }
  assert.equal(canInsertMelodyNote(8, 2, simple, 16, { note_here: held, note_next: next }), false)
  assert.equal(canInsertMelodyNote(10, 3, simple, 16, { note_here: null, note_next: next }), false)
  assert.equal(canInsertMelodyNote(10, 2, simple, 16, { note_here: null, note_next: next }), true)
  assert.equal(canInsertMelodyNote(15, 2, simple, 16, { note_here: null, note_next: null }), false)
})
