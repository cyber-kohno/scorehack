import type { Note } from './preview'

export type VocalNote = Note & { id: number; pron?: string }
export type InputUnit = 1 | 2 | 3
export type MelodyHold = 'c' | 'd' | 'e' | 'f' | 'x'
type Meter = { at: number; value: number }
const majorPitchClasses = [0, 2, 4, 5, 7, 9, 11]
const minorPitchClasses = [0, 2, 3, 5, 7, 8, 10]

export function nextPitchInScale(pitch: number, key: number, direction: -1 | 1) {
  const pitchClasses = key < 12 ? majorPitchClasses : minorPitchClasses
  const root = key % 12
  return nextMatchingPitch(pitch, direction, next => pitchClasses.includes((next - root + 12) % 12))
}

export function isChordPitch(pitch: number, pitchClasses: number) {
  return (pitchClasses & (1 << (pitch % 12))) !== 0
}

export function nextPitchInChord(pitch: number, pitchClasses: number, direction: -1 | 1) {
  if (pitchClasses === 0) return pitch
  return nextMatchingPitch(pitch, direction, next => isChordPitch(next, pitchClasses))
}

function nextMatchingPitch(pitch: number, direction: -1 | 1, matches: (pitch: number) => boolean) {
  let next = pitch
  while (next + direction >= 0 && next + direction <= 127) {
    next += direction
    if (matches(next)) return next
  }
  return pitch
}

const pronunciationMap = new Map(Object.entries({
  a: 'あ', i: 'い', u: 'う', e: 'え', o: 'お',
  ka: 'か', ki: 'き', ku: 'く', ke: 'け', ko: 'こ',
  sa: 'さ', si: 'し', shi: 'し', su: 'す', se: 'せ', so: 'そ',
  ta: 'た', ti: 'ち', chi: 'ち', tu: 'つ', tsu: 'つ', te: 'て', to: 'と',
  na: 'な', ni: 'に', nu: 'ぬ', ne: 'ね', no: 'の',
  ha: 'は', hi: 'ひ', hu: 'ふ', fu: 'ふ', he: 'へ', ho: 'ほ',
  ma: 'ま', mi: 'み', mu: 'む', me: 'め', mo: 'も',
  ya: 'や', yu: 'ゆ', yo: 'よ', ra: 'ら', ri: 'り', ru: 'る', re: 'れ', ro: 'ろ', wa: 'わ', wo: 'を', n: 'ん', nn: 'ん',
  ga: 'が', gi: 'ぎ', gu: 'ぐ', ge: 'げ', go: 'ご', za: 'ざ', zi: 'じ', ji: 'じ', zu: 'ず', ze: 'ぜ', zo: 'ぞ',
  da: 'だ', di: 'ぢ', du: 'づ', de: 'で', do: 'ど', ba: 'ば', bi: 'び', bu: 'ぶ', be: 'べ', bo: 'ぼ',
  pa: 'ぱ', pi: 'ぴ', pu: 'ぷ', pe: 'ぺ', po: 'ぽ',
  kya: 'きゃ', kyu: 'きゅ', kyo: 'きょ', sha: 'しゃ', sya: 'しゃ', shu: 'しゅ', syu: 'しゅ', sho: 'しょ', syo: 'しょ',
  cha: 'ちゃ', tya: 'ちゃ', chu: 'ちゅ', tyu: 'ちゅ', cho: 'ちょ', tyo: 'ちょ',
  nya: 'にゃ', nyu: 'にゅ', nyo: 'にょ', hya: 'ひゃ', hyu: 'ひゅ', hyo: 'ひょ',
  mya: 'みゃ', myu: 'みゅ', myo: 'みょ', rya: 'りゃ', ryu: 'りゅ', ryo: 'りょ',
  gya: 'ぎゃ', gyu: 'ぎゅ', gyo: 'ぎょ', ja: 'じゃ', zya: 'じゃ', ju: 'じゅ', zyu: 'じゅ', jo: 'じょ', zyo: 'じょ',
  bya: 'びゃ', byu: 'びゅ', byo: 'びょ', pya: 'ぴゃ', pyu: 'ぴゅ', pyo: 'ぴょ',
  xtu: 'っ', ltu: 'っ', xtsu: 'っ', ltsu: 'っ',
}))
const smallKana = new Set(['ゃ', 'ゅ', 'ょ', 'ぁ', 'ぃ', 'ぅ', 'ぇ', 'ぉ'])

export function pronunciationToKana(value: string): string | undefined {
  const trimmed = value.trim().toLowerCase()
  const romaji = pronunciationMap.get(trimmed)
  if (romaji) return romaji
  const kana = Array.from(value, character => {
    const code = character.charCodeAt(0)
    return code >= 0x30a1 && code <= 0x30f6 ? String.fromCharCode(code - 0x60) : character
  }).join('')
  const chars = Array.from(kana)
  const validKana = (character: string) => character >= 'ぁ' && character <= 'ゖ'
  if (chars.length === 1 && validKana(chars[0])) return kana
  if (chars.length === 2 && validKana(chars[0]) && smallKana.has(chars[1])) return kana
  return undefined
}

export function unitTicks(unit: InputUnit, meter: Meter) {
  if (unit === 3) return meter.value >= 3 ? 6 : 4
  return unit
}

export function unitForNote(note: VocalNote, meter: Meter, limit: InputUnit = 3): InputUnit {
  const fits = (unit: InputUnit) => {
    const length = unitTicks(unit, meter)
    return (note.start - meter.at) % length === 0 && (note.end - note.start) % length === 0
  }
  if (limit === 3 && fits(3)) return 3
  if (limit >= 2 && fits(2)) return 2
  return 1
}

export function gridStart(at: number, unit: InputUnit, meter: Meter) {
  const length = unitTicks(unit, meter)
  return at - (at - meter.at) % length
}

export function cursorFitsOutline(at: number, unit: InputUnit, meter: Meter, outlineEnd: number) {
  return at >= 0 && at + unitTicks(unit, meter) <= outlineEnd
}

export function canInsertMelodyNote(
  at: number, unit: InputUnit, meter: Meter, outlineEnd: number,
  nearby: { note_here: VocalNote | null; note_next: VocalNote | null },
) {
  return cursorFitsOutline(at, unit, meter, outlineEnd)
    && !nearby.note_here
    && (!nearby.note_next || nearby.note_next.start >= at + unitTicks(unit, meter))
}

export function unitForCursorAt(at: number, unit: InputUnit, meter: Meter, outlineEnd: number): InputUnit {
  while (unit > 1 && (gridStart(at, unit, meter) !== at || !cursorFitsOutline(at, unit, meter, outlineEnd))) {
    unit = unit === 3 ? 2 : 1
  }
  return unit
}

export function lastCursorStart(unit: InputUnit, endMeter: Meter, outlineEnd: number) {
  return gridStart(outlineEnd - unitTicks(unit, endMeter), unit, endMeter)
}

export function stepCursor(
  at: number, direction: -1 | 1, unit: InputUnit, meter: Meter, nextBoundary: number,
) {
  const next = at + direction * unitTicks(unit, meter)
  return Math.max(meter.at, Math.min(next, nextBoundary))
}

export function noteInStep(
  at: number, to: number, nearby: { note_previous: VocalNote | null; note_here: VocalNote | null; note_next: VocalNote | null },
) {
  if (to === at) return undefined
  const note = to < at ? nearby.note_previous : nearby.note_here ?? nearby.note_next
  return note && note.start < Math.max(at, to) && note.end > Math.min(at, to) ? note : undefined
}
