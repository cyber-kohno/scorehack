import Soundfont from 'soundfont-player'

export type SoundfontInstrument = { source: 'soundfont'; name: string }
export type Instrument = Awaited<ReturnType<typeof Soundfont.instrument>>

export const accompanimentSoundfonts = {
  keys: 'acoustic_grand_piano',
  bass: 'acoustic_bass',
} as const

let context: AudioContext | undefined
const instruments = new Map<string, Instrument | Promise<Instrument>>()
const previewStops = new Map<string, () => void>()

function audioContext() {
  return context ??= new AudioContext()
}

export async function resumeAudio() {
  const audio = audioContext()
  await audio.resume()
  return audio
}

export function loadedSoundfont(name: string): Instrument | undefined {
  const cached = instruments.get(name)
  return cached instanceof Promise ? undefined : cached
}

export function previewSoundfont(name: string, pitch: number, gain: number) {
  const instrument = loadedSoundfont(name)
  if (!instrument || context?.state !== 'running') return
  previewStops.get(name)?.()
  const stop = instrument.play(pitch, context.currentTime, { duration: 0.5, gain }) as { stop?: () => void } | undefined
  if (stop?.stop) previewStops.set(name, stop.stop.bind(stop))
}

export async function loadSoundfont(name: string): Promise<Instrument> {
  const cached = instruments.get(name)
  if (cached) return cached

  const pending = new Promise<Instrument>((resolve, reject) => {
    const timer = window.setTimeout(() => reject(new Error('Request timed out.')), 30_000)
    void Promise.resolve()
      .then(() => Soundfont.instrument(audioContext(), name))
      .then(resolve, reject)
      .finally(() => window.clearTimeout(timer))
  })
  instruments.set(name, pending)
  try {
    const instrument = await pending
    instruments.set(name, instrument)
    return instrument
  } catch (error) {
    instruments.delete(name)
    throw new Error(`Could not load SoundFont "${name}". ${String(error)}`)
  }
}
