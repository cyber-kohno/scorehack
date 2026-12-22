import Soundfont from 'soundfont-player'

export type Note = { start: number; end: number; pitch: number }
export type SoundfontInstrument = { source: 'soundfont'; name: string }
export type Preview = {
  tracks: { instrument: SoundfontInstrument; notes: Note[]; volume: number }[]
  accompaniment_volume: number
  keys: Note[]; bass: Note[]; tempos: [number, number][]; start: number; end: number
}
type Instrument = Awaited<ReturnType<typeof Soundfont.instrument>>
type Part = { player: Instrument; notes: Note[]; gain: number; next: number }
let context: AudioContext | undefined
const instruments = new Map<string, Promise<Instrument>>()

export function prepare() {
  context ??= new AudioContext()
  const audio = context
  return audio.resume().then(() => audio)
}

function loadInstrument(audio: AudioContext, name: string) {
  const cached = instruments.get(name)
  if (cached) return cached
  const player = Soundfont.instrument(audio, name).catch(error => {
    instruments.delete(name)
    throw new Error(`Could not load ${name}. ${String(error)}`)
  })
  instruments.set(name, player)
  return player
}

export function loadPreview(audio: AudioContext, preview: Preview): Promise<Part[]> {
  // Preserve the previous preview balance at the default volume of 80%.
  const parts = preview.tracks.map(({ instrument, notes, volume }) => ({
    name: instrument.name, notes, gain: 0.95 * (volume / 100),
  }))
  const accompaniment = preview.accompaniment_volume / 100
  parts.push(
    { name: 'acoustic_grand_piano', notes: preview.keys, gain: 0.35 * accompaniment },
    { name: 'acoustic_bass', notes: preview.bass, gain: 0.675 * accompaniment },
  )
  return Promise.all(parts.filter(part => part.gain > 0 && part.notes.length).map(async ({ name, notes, gain }) => ({
    player: await loadInstrument(audio, name), notes, gain, next: 0,
  })))
}

export function play(
  audio: AudioContext,
  preview: Preview,
  parts: Part[],
  update: (position: number | undefined) => void,
) {
  let elapsed = 0
  const segments = preview.tempos.map(([tick, bpm], i) => {
    const rate = 15 / bpm
    const segment = { tick, seconds: elapsed, rate }
    const next = preview.tempos[i + 1]
    if (next) elapsed += (next[0] - tick) * rate
    return segment
  })
  function locate(by: 'tick' | 'seconds', value: number) {
    let low = 0
    let high = segments.length
    while (high - low > 1) {
      const middle = (low + high) >>> 1
      if (segments[middle][by] <= value) low = middle
      else high = middle
    }
    return segments[low]
  }
  function secondsAt(tick: number) {
    const segment = locate('tick', tick)
    return segment.seconds + (tick - segment.tick) * segment.rate
  }
  const origin = audio.currentTime + 0.05
  let frame = 0
  let stopped = false

  function stop() {
    if (stopped) return
    stopped = true
    clearInterval(timer)
    cancelAnimationFrame(frame)
    for (const player of new Set(parts.map(part => part.player))) player.stop()
    update(undefined)
  }

  function schedule() {
    for (const part of parts) {
      while (part.next < part.notes.length) {
        const note = part.notes[part.next]
        const start = origin + secondsAt(note.start)
        if (start > audio.currentTime + 0.2) break
        part.next++
        const when = Math.max(start, audio.currentTime)
        const duration = origin + secondsAt(note.end) - when
        if (duration > 0) part.player.play(note.pitch, when, { duration, gain: part.gain })
      }
    }
  }

  function draw() {
    const elapsed = Math.max(0, audio.currentTime - origin)
    const segment = locate('seconds', elapsed)
    const position = segment.tick + (elapsed - segment.seconds) / segment.rate
    if (position >= preview.end) { stop(); return }
    update(position)
    frame = requestAnimationFrame(draw)
  }

  const timer = window.setInterval(schedule, 40)
  schedule()
  draw()
  return stop
}
