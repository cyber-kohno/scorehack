<script lang="ts">
  import { onMount } from 'svelte'
  import { invoke } from '@tauri-apps/api/core'
  import ChoiceDialog from './ChoiceDialog.svelte'
  import { moveDialogSelection, openDialog, type Dialog, type DialogChoice } from './dialog'
  import { play, prepareParts, previewParts, type Preview } from './preview'
  import { extentDirection, followExtent, type ScrollDirection, type TimeExtent } from './scroll'
  import { accompanimentSoundfonts, loadedSoundfont, loadSoundfont, previewSoundfont, resumeAudio, type SoundfontInstrument } from './soundfonts'
  import { canInsertMelodyNote, cursorFitsOutline, gridStart, isChordPitch, lastCursorStart, nextPitchInChord, nextPitchInScale, noteInStep, pronunciationToKana, stepCursor, unitForCursorAt, unitForNote, unitTicks, type InputUnit, type MelodyHold, type VocalNote } from './melody'
  import { activeTokenRange, commandCandidates, inputPart, parseCommand, trackCommandDefinitions, type FileResult, type GlobalCommand, type TerminalEntry, type TerminalPrompt, type TerminalScope, type TrackCommand } from './terminal'
  import soundfontNames from '../src-tauri/src/editor/soundfont-names.json'
  import './style.css'

  type Chord = {
    start: number; end: number; sounding: number; sounding_end: number; tail_offset: number
    has_boundary_event: boolean
    pitch_classes: number; borrowed: boolean
    root_pitch_class: number | null
    bass: number | null; label: string; resolved: string; related: (string | null)[]
    bass_choices: { index: number; alternate_index: number | null; label: string; alternate_label: string | null; pitch_name: string; alternate_pitch_name: string | null; is_root: boolean }[]
  }
  type Modulation =
    | { method: 'fifths' | 'semitones'; amount: number }
    | { method: 'parallel' | 'relative' }
  type TempoChange = { method: 'addition'; amount: number } | { method: 'rate'; percent: number }
  type TimelineEvent = { at: number; kind: number; value: number; label: string; modulation?: Modulation; tempo_change?: TempoChange }
  type Track = { id: number; name: string; method: 'vocal'; instrument: SoundfontInstrument | null; volume: number; muted?: boolean }
  type NoteView = VocalNote & {
    scale_degree: string; in_scale: boolean; chromatic_chord_tone: boolean
    duration_factors: { at: number; length: number }[]
  }
  type View = {
    transposition: { semitones: number; tracks: string[] } | null
    meter_move_target: number | null
    chord_start: number; previous_chord: number | null; next_chord: number | null; chord_end: number
    chord_beat_length: number
    previous_section: number | null; next_section: number | null
    block_jumps: {
      previous_section: number; next_section: number; previous_event: number; next_event: number
    }
    outline_end: number; outline_end_meter: [number, number]
    chords: Chord[]; notes: NoteView[]; events: TimelineEvent[]; context: TimelineEvent[]
    key_regions: [number, number][]
    edited_note: VocalNote | null; note_previous: VocalNote | null; note_here: VocalNote | null; note_next: VocalNote | null
    note_end_meter: number | null
    tracks: Track[]; track_id: number
    accompaniment_muted: boolean; accompaniment_volume: number; solo_track: number | null
    marks: { at: number; bar: number | null }[]; end: number; undo: boolean; redo: boolean
  }
  type EventEditor = { kind: number; value: number; modulation?: Modulation; tempoChange?: TempoChange }
  type NoteEdge = { at: number; id: number; end: number }
  type NoteRef = Pick<NoteEdge, 'at' | 'id'>
  type NoteRange = { anchor: NoteEdge; active: NoteEdge }
  type Edit = ({ kind: string } & Record<string, number | boolean | string | null | Modulation | TempoChange | NoteEdge | NoteRef>) | TrackCommand
  type LyricInput = { at: number; id: number; value: string; cursor: number }
  type SectionInput = { at: number; value: string; cursor: number; selectAll: boolean }
  let view = $state.raw<View>()
  let mode = $state<'Block' | 'Section' | 'Melody' | 'Tracks'>('Block')
  let lastOutlineMode = $state<'Block' | 'Section'>('Block')
  const workspace = $derived(mode === 'Block' || mode === 'Section' ? 'Outline' : 'Track')
  const terminalScope = $derived<TerminalScope>(
    mode === 'Block' ? 'outline/block' : mode === 'Section' ? 'outline/section' : mode === 'Tracks' ? 'track/select' : 'track/edit',
  )
  let eventKind = $state(1)
  let menu = $state(false)
  let dialog = $state<Dialog>()
  let eventEditor = $state<EventEditor>()
  let bassMenu = $state<{ at: number; selected: number; remove: boolean }>()
  let splitMenu = $state<{ at: number; beatLength: number; beats: number; left: number }>()
  let eventPopupPosition = $state({ left: 60, top: 114 })
  let editingTrack = $state(1)
  let highlightedTrack = $state(1)
  const accompaniment = 0
  const viewedTrack = $derived(mode === 'Tracks' ? highlightedTrack : editingTrack)
  const tracks = $derived(view?.tracks ?? [])
  let trackList = $state<HTMLElement>()
  $effect(() => {
    if (workspace !== 'Track' || !tracks.length) return
    trackList?.querySelector(`[data-track-id="${viewedTrack}"]`)?.scrollIntoView({ block: 'nearest' })
  })
  let held = $state(false)
  let chordHold = $state<'f' | 'g'>()
  const melodyHolds = new Set<MelodyHold>()
  let shiftHeld = false
  // tick is the time-axis cursor. focusedNoteId selects a note within that timeline.
  let tick = $state(0)
  let pitch = $state(69)
  let inputUnit = $state<InputUnit>(2)
  let focusedNoteId = $state<number>()
  let noteRange = $state<NoteRange>()
  let blockRangeAnchor = $state.raw<Chord>()
  let lyricInput = $state<LyricInput>()
  let sectionInput = $state<SectionInput>()
  let status = $state('Opening editor…')
  let terminal = $state(true)
  let terminalWait = $state<string | undefined>('Initializing application…')
  let commandLine = $state('')
  let commandCursor = $state(0)
  let candidate = $state(-1)
  let helperDismissed = $state(false)
  let helperRequested = $state(false)
  let terminalLog = $state<TerminalEntry[]>([])
  let terminalPrompt = $state<TerminalPrompt>()
  let terminalScroll = $state<HTMLDivElement>()
  let terminalDock = $state<HTMLElement>()
  let terminalInputRow = $state<HTMLDivElement>()
  let terminalCaret = $state<HTMLElement>()
  let terminalHelperList = $state<HTMLDivElement>()
  let helperPosition = $state({ left: 12, bottom: 60, maxHeight: 300 })
  const terminalDefinitions = $derived(trackCommandDefinitions(tracks.map(track => track.name), soundfontNames))
  const inputLocation = $derived(inputPart(commandLine, commandCursor, terminalScope, terminalDefinitions))
  let toast = $state('')
  let toastTimer: number | undefined
  const candidates = $derived(commandCandidates(commandLine, commandCursor, terminalScope, terminalDefinitions))
  const completionToken = $derived(activeTokenRange(commandLine, commandCursor).token)
  const helperVisible = $derived(
    terminal && !terminalWait && !helperDismissed && !terminalPrompt && candidates.length > 0 && (commandLine.length > 0 || helperRequested),
  )
  const helperLabel = $derived(
    inputLocation.label.toLowerCase(),
  )
  let playing = $state(false)
  let loading = $state(false)
  let canvas: HTMLCanvasElement
  let chordPalette = $state<HTMLDivElement>()
  let lyricEditor = $state<HTMLDivElement>()
  let sectionEditor = $state<HTMLDivElement>()
  let sectionTextRow = $state<HTMLDivElement>()
  let sectionCaret = $state<HTMLElement>()
  let frame = 0
  let drawWidth = 0
  let drawHeight = 0
  let scale = 1
  let cameraX = 0
  let cameraY = 0
  let targetX = 0
  let targetY = 0
  let previousFollow: { kind: string; extent: TimeExtent; direction: ScrollDirection } | undefined
  let playingAt: number | undefined
  const previewActive = $derived(playing || playingAt !== undefined)
  let stop: (() => void) | undefined
  let playGeneration = 0
  let queue = Promise.resolve()
  let coverage = { from: -1, through: -1 }
  let followReading = false
  let contextAt = -1
  const unit = 23
  const row = 22
  const chordLaneTop = 44
  const chordLaneHeight = 36
  const barLaneTop = chordLaneTop + chordLaneHeight
  const header = 108
  const gutter = 49
  const pitchNames = ['C', 'C♯', 'D', 'D♯', 'E', 'F', 'F♯', 'G', 'G♯', 'A', 'A♯', 'B']
  const majorScale = [0, 2, 4, 5, 7, 9, 11]
  const minorScale = [0, 2, 3, 5, 7, 8, 10]
  const eventNames = ['Section', 'Key', 'Tempo', 'Meter']
  const sections = ['Intro', 'Verse', 'Pre-Chorus', 'Chorus', 'Bridge', 'Interlude', 'Solo', 'Break', 'Outro', 'Section 1']
  const keys = ['C', 'D♭', 'D', 'E♭', 'E', 'F', 'G♭', 'G', 'A♭', 'A', 'B♭', 'B']
  const meters = ['2/4', '3/4', '4/4', '6/8', '9/8', '12/8']
  const methods = ['fifths', 'parallel', 'relative', 'semitones'] as const
  const maxTick = 16383
  const timelineEnd = maxTick + 1
  const colors = {
    sheet: '#111722', ruler: '#1a2332', line: '#253247', measure: '#43536c',
    label: '#9aacc6', text: '#edf4ff', mint: '#7ce3c6', amber: '#ffc683',
    scaleOutside: '#151e2d', scaleInside: '#192434', scaleTonic: '#292735', chord: '#243953', active: '#315b59', outOfScale: '#d7b947', borrowedChord: '#ffe35a', preview: '#45a8ff',
    cursorAvailable: '#a6e568', cursorBlocked: '#ff6666', chromaticChordTone: '#e9a1e3',
    blockRange: '#593d45', blockRangeFocus: '#78565e',
    dimmedNote: { inScale: '#58a290', chromaticChordTone: '#a473a4', outOfScale: '#988437' },
  }
  const noteColors = { inScale: colors.mint, chromaticChordTone: colors.chromaticChordTone, outOfScale: colors.outOfScale }
  const chord = $derived(view?.chords.find(item => item.start === tick))
  const note = $derived(
    view?.track_id === editingTrack && view.note_here && view.note_here.id === focusedNoteId ? view.note_here : undefined,
  )
  const inputLength = $derived(unitTicks(inputUnit, meterAt(tick)))
  const inputLabel = $derived(inputLength === 6 ? 'Dotted 1/4' : `1/${16 / inputLength}`)
  function hasBlockEvent(kind: number) {
    return tick > 0 && (view?.events.some(item => item.at === tick && item.kind === kind) ?? false)
  }
  const barAt = $derived(view?.marks.filter(mark => mark.bar !== null && mark.at <= tick).at(-1))

  function setMode(next: typeof mode) {
    if (next !== mode) {
      melodyHolds.clear()
      held = false
      chordHold = undefined
      noteRange = undefined
      blockRangeAnchor = undefined
    }
    mode = next
    if (next === 'Block' || next === 'Section') lastOutlineMode = next
  }

  function positionTerminalHelper() {
    if (!terminalDock || !terminalInputRow || !terminalCaret) return
    const dockRect = terminalDock.getBoundingClientRect()
    const rowRect = terminalInputRow.getBoundingClientRect()
    const caretRect = terminalCaret.getBoundingClientRect()
    const headerBottom = document.querySelector('header')?.getBoundingClientRect().bottom ?? 0
    const helperWidth = Math.min(350, Math.max(0, dockRect.width - 24))
    const left = Math.max(12, Math.min(caretRect.left - dockRect.left, dockRect.width - helperWidth - 12))
    const bottom = dockRect.bottom - rowRect.top
    const maxHeight = Math.max(48, Math.min(300, rowRect.top - headerBottom - 12))
    helperPosition = { left, bottom, maxHeight }
  }

  $effect(() => {
    const count = candidates.length
    if (!helperVisible || !count) {
      if (candidate !== -1) candidate = -1
      return
    }
    if (candidate < 0 || candidate >= count) candidate = 0
    const selected = candidate
    requestAnimationFrame(() => {
      terminalHelperList?.querySelector(`[data-candidate-index="${selected}"]`)?.scrollIntoView({ block: 'nearest' })
      if (helperVisible) positionTerminalHelper()
    })
  })

  function eventLabel(kind: number, value: number) {
    if (kind === 0) return sections[value]
    if (kind === 1) return keys[value % 12] + (value < 12 ? ' major' : ' minor')
    if (kind === 2) return `${value} BPM`
    return meters[value]
  }

  function modulationLabel(change: Modulation) {
    if (change.method === 'parallel') return 'Parallel key'
    if (change.method === 'relative') return 'Relative key'
    if (!('amount' in change)) return ''
    return (change.method === 'fifths' ? 'Fifths' : 'Semitones') + ' ' + (change.amount >= 0 ? '+' : '') + change.amount
  }

  function openEventEditor(kind: number) {
    eventPopupPosition = { left: 8, top: 114 }
    const current = view?.events.find(item => item.at === tick && item.kind === kind)
    const rawValue = current?.value ?? view?.context[kind].value ?? 0
    const value = kind === 0 && rawValue >= sections.length ? sections.length - 1 : rawValue
    const modulation = kind === 1 && tick > 0
      ? current?.modulation ?? { method: 'fifths', amount: 0 } as const
      : undefined
    const tempoChange = kind === 2 && tick > 0
      ? current?.tempo_change ?? { method: 'addition', amount: 0 } as const
      : undefined
    eventEditor = {kind, value, modulation, tempoChange}
  }

  function openBassMenu() {
    if (!chord || chord.root_pitch_class === null) {
      status = 'Set a chord before choosing its bass'
      return
    }
    const first = chord.bass_choices.find(choice => !choice.is_root)
    if (!first) return
    bassMenu = { at: chord.start, selected: chord.bass ?? first.index, remove: false }
  }

  function openSplitMenu() {
    if (!view || !chord) return
    const beatLength = view.chord_beat_length
    const beats = (chord.end - chord.start) / beatLength
    if (beats < 2) {
      notify('A block needs at least two beats to split')
      return
    }
    splitMenu = { at: chord.start, beatLength, beats, left: 1 }
  }

  function openMergeDialog() {
    if (!blockRangeAnchor || !chord) return
    const [left, right] = blockRangeAnchor.start < chord.start ? [blockRangeAnchor, chord] : [chord, blockRangeAnchor]
    if (left.end !== right.start) return
    if (right.has_boundary_event) {
      dialog = openDialog('Cannot merge blocks', 'Move or remove the timeline events at the shared boundary before merging.', [])
      return
    }
    dialog = openDialog('Merge two blocks?', 'Keep the left block’s chord across both blocks.', [
      { label: 'Merge', action: () => enqueue(() => finishStructureEdit(
        { kind: 'mergeChords', left: left.start, right: right.start }, left.start,
      )) },
    ])
  }

  async function handleSplitMenu(key: string) {
    const current = splitMenu
    if (!current) return
    if (key === 'Escape' || key === 'q') {
      splitMenu = undefined
    } else if (key === 'ArrowLeft') {
      current.left = Math.max(1, current.left - 1)
    } else if (key === 'ArrowRight') {
      current.left = Math.min(current.beats - 1, current.left + 1)
    } else if (key === 'Enter') {
      try {
        await read({ kind: 'splitChord', at: current.at, boundary: current.at + current.left * current.beatLength })
        splitMenu = undefined
        status = 'Block split'
      } catch (error) {
        status = String(error)
        notify(status)
      }
    }
  }

  async function handleBassMenu(key: string) {
    if (!bassMenu) return
    const current = bassMenu
    const block = view?.chords.find(item => item.start === current.at)
    if (!block) { bassMenu = undefined; return }
    if (key === 'Escape' || key === 'b') {
      bassMenu = undefined
    } else if (key === 'Delete') {
      if (block.bass !== null) current.remove = true
    } else if (key === 'Enter') {
      const choice = block.bass_choices.find(item => item.index === current.selected || item.alternate_index === current.selected)
      if (!current.remove && (!choice || choice.is_root)) return
      try {
        await read({ kind: 'setBass', at: current.at, index: current.remove ? null : current.selected })
        bassMenu = undefined
        status = current.remove ? 'Bass removed' : 'Bass updated'
      } catch (error) {
        status = String(error)
        notify(String(error))
      }
    } else if (key === 'ArrowUp' || key === 'ArrowDown') {
      const choices = block.bass_choices.filter(item => !item.is_root)
      const index = choices.findIndex(item => item.index === current.selected || item.alternate_index === current.selected)
      const step = key === 'ArrowUp' ? -1 : 1
      current.selected = choices[(Math.max(0, index) + step + choices.length) % choices.length].index
      current.remove = false
    } else if (key === 'ArrowLeft' || key === 'ArrowRight') {
      const choice = block.bass_choices.find(item => item.index === current.selected || item.alternate_index === current.selected)
      if (choice?.alternate_index !== null && choice?.alternate_index !== undefined) {
        current.selected = key === 'ArrowLeft' ? choice.index : choice.alternate_index
        current.remove = false
      }
    }
  }

  function tempoLabel(change: TempoChange) {
    return change.method === 'rate' ? `${change.percent}%` : `${change.amount >= 0 ? '+' : ''}${change.amount} BPM`
  }

  function follow() {
    const width = drawWidth - gutter
    if (width > 0) {
      let kind = 'cursor'
      let start = tick
      let end = tick
      if (playingAt !== undefined) {
        kind = 'playback'
        start = end = playingAt
      } else if (mode === 'Block') {
        const block = view?.chords.find(item => item.start === tick)
        kind = 'block'
        if (block) {
          start = block.sounding
          end = block.sounding_end
        }
      } else if (mode === 'Melody') {
        const selected = focusedNoteId === undefined ? undefined : view?.notes.find(item => item.id === focusedNoteId)
        kind = selected ? 'note' : 'input'
        start = selected?.start ?? tick
        end = selected?.end ?? tick + inputLength
      }
      const extent = { start: start * unit, end: end * unit }
      const direction = previousFollow?.kind === kind
        ? extentDirection(previousFollow.extent, extent, previousFollow.direction) : 1
      targetX = followExtent(targetX, extent, width, 2 * unit, direction)
      previousFollow = { kind, extent, direction }
    }
    const focusedPitch = mode === 'Melody' && focusedNoteId !== undefined
      ? view?.notes.find(item => item.id === focusedNoteId)?.pitch
      : undefined
    const y = (127 - (focusedPitch ?? pitch)) * row
    const height = Math.max(row, drawHeight - header)
    if (y < targetY + row || y > targetY + height - 2 * row) {
      targetY = Math.max(0, y - height / 2)
    }
  }

  function cursorNeedsClamp() {
    return mode === 'Melody' && focusedNoteId === undefined && view && !cursorFitsOutline(tick, inputUnit, meterAt(tick), view.outline_end)
  }

  async function read(edit?: Edit, keepMelodyCursorPosition = false): Promise<View | undefined> {
    follow()
    const requestCursor = tick
    const left = Math.min(cameraX, targetX)
    const right = Math.max(cameraX, targetX)
    const from = Math.max(0, Math.floor(left / unit) - 16)
    const through = Math.max(from + 32, Math.ceil((right + drawWidth) / unit) + 20)
    const targetTick = Math.floor(targetX / unit)
    const window = through - from <= 512
      ? { from, through }
      : { from: Math.max(0, targetTick - 16), through: Math.min(targetTick + 256, timelineEnd + 256) }
    if (!edit && !keepMelodyCursorPosition && !cursorNeedsClamp() && contextAt === tick && coverage.from <= window.from + 8 && coverage.through >= window.through - 8 && view?.track_id === viewedTrack) return
    const next = await invoke<View>('viewport', { ...window, cursor: requestCursor, trackId: viewedTrack, edit })
    if (edit && mode === 'Block') blockRangeAnchor = undefined
    view = next
    if (next.edited_note) pitch = next.edited_note.pitch
    else if (focusedNoteId !== undefined) {
      const focused = next.notes.find(item => item.id === focusedNoteId)
      if (focused) pitch = focused.pitch
    }
    const first = next.tracks[0].id
    if (!next.tracks.some(track => track.id === editingTrack)) {
      editingTrack = next.track_id === accompaniment ? first : next.track_id
    }
    if (highlightedTrack !== accompaniment && !next.tracks.some(track => track.id === highlightedTrack)) {
      highlightedTrack = mode === 'Tracks' ? next.track_id : editingTrack
    }
    contextAt = next.edited_note?.start ?? requestCursor
    coverage = window
    follow()
    if (keepMelodyCursorPosition) {
      inputUnit = unitForCursorAt(tick, inputUnit, meterAt(tick), next.outline_end)
    }
    if (!edit && cursorNeedsClamp()) {
      const [at, value] = next.outline_end_meter
      while (!cursorFitsOutline(at, inputUnit, { at, value }, next.outline_end) && inputUnit > 1) {
        inputUnit = inputUnit === 3 ? 2 : 1
      }
      tick = lastCursorStart(inputUnit, { at, value }, next.outline_end)
      return read()
    }
    return next
  }

  function render() {
    const ctx = canvas.getContext('2d')
    if (!ctx) return
    follow()
    const targetFrom = Math.max(0, Math.floor(targetX / unit))
    const targetThrough = Math.min(timelineEnd + 256, Math.ceil((targetX + drawWidth - gutter) / unit))
    if (view && playingAt === undefined && !followReading &&
        (targetFrom < coverage.from || targetThrough > coverage.through)) {
      followReading = true
      enqueue(async () => { try { await read() } finally { followReading = false } })
    }
    // Retarget from the current position on each frame, including during key repeat.
    const advance = (current: number, target: number) =>
      Math.abs(target - current) < 0.35 ? target : current + (target - current) * 0.13
    cameraX = advance(cameraX, targetX)
    cameraY = advance(cameraY, targetY)
    const start = Math.floor(cameraX / unit)
    const x = (position: number) => gutter + position * unit - cameraX
    const gridEnd = view?.outline_end ?? 0
    const gridRight = Math.max(gutter, Math.min(drawWidth, x(gridEnd)))
    if (chordPalette) {
      const rightEdge = drawWidth - chordPalette.offsetWidth - 8
      const left = Math.max(8, Math.min(x(chord?.sounding ?? tick), rightEdge))
      chordPalette.style.setProperty('--cursor-left', `${left}px`)
    }
    const positionedPopup = canvas.parentElement?.querySelector<HTMLElement>('[data-cursor-popup="true"]')
    if (positionedPopup) {
      const left = Math.max(8, Math.min(x(chord?.sounding ?? tick), drawWidth - positionedPopup.offsetWidth - 8))
      positionedPopup.style.setProperty('--cursor-left', `${left}px`)
    }
    const y = (value: number) => header + (127 - value) * row - cameraY
    const rect = (left: number, top: number, width: number, height: number, fill: string) => {
      ctx.fillStyle = fill
      ctx.fillRect(left, top, width, height)
    }
    const text = (label: string, left: number, top: number, size = 12, fill = colors.text) => {
      ctx.fillStyle = fill
      ctx.font = `${size}px "Segoe UI", sans-serif`
      ctx.fillText(label, left, top)
    }
    const drawPreviewTrail = (position: number) => {
      const right = x(position)
      if (right <= gutter) return
      const left = Math.max(gutter, right - unit * 8)
      const trail = ctx.createLinearGradient(left, 0, right, 0)
      trail.addColorStop(0, 'rgba(69, 168, 255, 0)')
      trail.addColorStop(1, 'rgba(69, 168, 255, 0.2)')
      ctx.fillStyle = trail
      ctx.fillRect(left, header, right - left, drawHeight - header)
    }
    ctx.setTransform(scale, 0, 0, scale, 0, 0)
    rect(0, 0, drawWidth, drawHeight, colors.sheet)
    ctx.save()
    ctx.beginPath()
    ctx.rect(0, header, drawWidth, drawHeight - header)
    ctx.clip()
    const high = Math.min(127, 127 - Math.floor(cameraY / row))
    const low = Math.max(0, high - Math.ceil(drawHeight / row))
    const pitchGuide = mode === 'Melody' && !previewActive && melodyHolds.has('c')
    const chordGuide = pitchGuide && shiftHeld && view ? soundingChordAt(view, tick) : undefined
    const guideLeft = chordGuide ? Math.max(gutter, x(chordGuide.sounding)) : gutter
    const guideRight = chordGuide ? Math.min(gridRight, x(chordGuide.sounding_end)) : gutter
    const keyRegions = (view?.key_regions ?? [[0, 0]]).map(([at, key], index, regions) => ({
      at, key,
      left: Math.max(gutter, x(at)),
      right: Math.min(gridRight, index + 1 < regions.length ? x(regions[index + 1][0]) : gridRight),
    })).filter(region => region.right > region.left)
    for (let p = high; p >= low; p--) {
      for (const region of keyRegions) {
        const degree = (p - region.key % 12 + 12) % 12
        const inScale = (region.key < 12 ? majorScale : minorScale).includes(degree)
        rect(region.left, y(p), region.right - region.left, row - 1,
          degree === 0 ? colors.scaleTonic : inScale ? colors.scaleInside : colors.scaleOutside)
        if (chordGuide && isChordPitch(p, chordGuide.pitch_classes)) {
          const left = Math.max(region.left, guideLeft)
          const right = Math.min(region.right, guideRight)
          if (right > left) {
            const shade = p % 12 === chordGuide.root_pitch_class ? 'rgba(220, 234, 255, 0.28)'
              : inScale ? 'rgba(224, 255, 233, 0.20)' : 'rgba(233, 161, 227, 0.23)'
            rect(left, y(p), right - left, row - 1, shade)
          }
        } else if (pitchGuide && !shiftHeld && inScale && region.at === view?.context[1].at) {
          rect(region.left, y(p), region.right - region.left, row - 1, degree === 0
            ? 'rgba(124, 227, 198, 0.15)' : 'rgba(124, 227, 198, 0.07)')
        }
      }
      rect(0, y(p), gutter - 1, row - 1, colors.ruler)
      text(pitchNames[p % 12] + (Math.floor(p / 12) - 1), 9, y(p) + 15, 11, colors.label)
    }
    for (const mark of view?.marks ?? []) {
      if (mark.at >= gridEnd) continue
      rect(x(mark.at), header, 1, drawHeight, mark.bar === null ? colors.line : colors.measure)
    }
    ctx.save()
    ctx.beginPath()
    ctx.rect(gutter, header, Math.max(0, drawWidth - gutter), Math.max(0, drawHeight - header))
    ctx.clip()
    const previewPosition = playingAt
    // The playhead is updated outside Svelte state, so resolve its chord each frame.
    const playbackChord = view && previewPosition !== undefined
      ? soundingChordAt(view, Math.min(previewPosition, view.outline_end - 1))
      : undefined
    const focusedBlock = workspace === 'Outline' && previewPosition === undefined
      ? view?.chords.find(item => item.start === view?.chord_start)
      : undefined
    const rangeAnchor = mode === 'Block' && previewPosition === undefined ? blockRangeAnchor : undefined
    const blockRange = rangeAnchor
      ? { first: Math.min(rangeAnchor.start, tick), last: Math.max(rangeAnchor.start, tick) }
      : undefined
    const outlineFocus = rangeAnchor && focusedBlock
      ? {
          sounding: Math.min(rangeAnchor.sounding, focusedBlock.sounding),
          sounding_end: Math.max(rangeAnchor.sounding_end, focusedBlock.sounding_end),
        }
      : focusedBlock ?? playbackChord
    const trackFocusAt = focusedNoteId !== undefined && mode === 'Melody'
      ? view?.notes.find(item => item.id === focusedNoteId)?.start ?? tick
      : tick
    const trackFocus = workspace === 'Track' && previewPosition === undefined
      ? view?.chords.find(item => trackFocusAt >= item.start && trackFocusAt < item.end)
      : undefined
    if (outlineFocus) {
      const left = Math.min(gridRight, Math.max(gutter, x(outlineFocus.sounding)))
      const right = Math.min(gridRight, Math.max(gutter, x(outlineFocus.sounding_end)))
      const shade = 'rgba(4, 9, 17, 0.30)'
      rect(gutter, header, left - gutter, drawHeight - header, shade)
      rect(right, header, gridRight - right, drawHeight - header, shade)
      if (previewPosition !== undefined) drawPreviewTrail(previewPosition)
    } else if (mode === 'Tracks') {
      rect(gutter, header, gridRight - gutter, drawHeight - header, 'rgba(4, 9, 17, 0.30)')
    }
    const visibleNotes = view?.notes ?? []
    const focusedNote = mode === 'Melody' ? visibleNotes.find(item => item.id === focusedNoteId) : undefined
    const drawNoteColumn = (note: VocalNote, color: string) => {
      const left = Math.max(gutter, x(note.start))
      const right = Math.min(gridRight, x(note.end))
      if (right > left) {
        rect(left, header, right - left, drawHeight - header, color)
      }
    }
    if (mode === 'Melody' && !previewActive) {
      if (noteRange && noteRange.anchor.at !== noteRange.active.at) {
        const rangeStart = Math.min(noteRange.anchor.at, noteRange.active.at)
        const rangeEnd = Math.max(noteRange.anchor.at, noteRange.active.at)
        for (const note of visibleNotes) {
          if (note.start >= rangeStart && note.start <= rangeEnd) {
            drawNoteColumn(note, 'rgba(245, 70, 70, 0.38)')
          }
        }
      }
      if (focusedNote) drawNoteColumn(focusedNote, 'rgba(237, 244, 255, 0.055)')
    }
    for (const n of visibleNotes) {
      const left = x(n.start) + 1
      const top = y(n.pitch) + 3
      const width = (n.end - n.start) * unit - 2
      const height = row - 6
      const radius = 5
      const dimmed = (mode === 'Tracks' && previewPosition === undefined) ||
        (outlineFocus && (n.start < outlineFocus.sounding || n.start >= outlineFocus.sounding_end))
      ctx.beginPath()
      ctx.roundRect(left, top, width, height, radius)
      const isFocused = !previewActive && focusedNoteId === n.id && mode === 'Melody'
      const palette = dimmed ? colors.dimmedNote : noteColors
      ctx.fillStyle = n.in_scale ? palette.inScale : n.chromatic_chord_tone ? palette.chromaticChordTone : palette.outOfScale
      ctx.fill()
      if (isFocused) {
        ctx.strokeStyle = '#101722'
        ctx.lineWidth = 4
        ctx.beginPath()
        ctx.roundRect(left + 1, top + 1, width - 2, height - 2, radius - 1)
        ctx.stroke()
        ctx.strokeStyle = '#fff2d6'
        ctx.lineWidth = 1.5
        ctx.beginPath()
        ctx.roundRect(left + 1, top + 1, width - 2, height - 2, radius - 1)
        ctx.stroke()
      }
      for (const factor of previewActive ? [] : n.duration_factors) {
        const factorLeft = Math.max(left + 3, x(factor.at) + 0.5)
        const factorRight = Math.min(left + width - 3, x(factor.at + factor.length) - 0.5)
        const factorWidth = factorRight - factorLeft
        if (factorWidth <= 0 || factorRight <= gutter || factorLeft >= drawWidth) continue
        const factorHeight = factor.length === 1 ? 6 : factor.length === 2 ? 8 : 10
        ctx.beginPath()
        ctx.roundRect(factorLeft, top + (height - factorHeight) / 2, factorWidth, factorHeight, factorHeight / 2)
        ctx.fillStyle = factor.length === 1 ? '#14203555' : factor.length === 2 ? '#14203580' : '#142035a6'
        ctx.fill()
      }
      const bottom = top + height
      if (dimmed) ctx.globalAlpha = 0.7
      if (!previewActive) text(n.scale_degree, left, bottom + 11, 10, colors.amber)
      if (n.pron) {
        const pronunciation = pronunciationToKana(n.pron) ?? n.pron
        ctx.font = '10px "Segoe UI", sans-serif'
        const labelWidth = Math.min(width, Math.ceil(ctx.measureText(pronunciation).width) + 4)
        rect(left, bottom + 13, labelWidth, 14, colors.sheet)
        ctx.fillStyle = colors.text
        ctx.fillText(pronunciation, left + 2, bottom + 24, labelWidth - 4)
      }
      if (dimmed) ctx.globalAlpha = 1
    }
    if (mode === 'Melody' && !previewActive) {
      if (focusedNoteId === undefined && view?.track_id === editingTrack && contextAt === tick) {
        const canInsert = canInsertMelodyNote(tick, inputUnit, meterAt(tick), gridEnd, view)
        rect(x(tick), header, 2, drawHeight - header, canInsert ? colors.cursorAvailable : colors.cursorBlocked)
      }
      const unitAnchorAt = focusedNote?.start ?? tick
      const unitAnchorPitch = focusedNote?.pitch ?? pitch
      ctx.font = '600 11px "Segoe UI", sans-serif'
      const labelWidth = Math.ceil(ctx.measureText(inputLabel).width + 12)
      const labelLeft = Math.max(gutter + 2, Math.min(x(unitAnchorAt) + 5, gridRight - labelWidth - 2))
      const labelTop = Math.max(header + 3, Math.min(y(unitAnchorPitch) - 22, drawHeight - 19))
      if (gridRight - gutter >= labelWidth + 4) {
        ctx.beginPath()
        ctx.roundRect(labelLeft, labelTop, labelWidth, 18, 4)
        ctx.fillStyle = '#142238'
        ctx.fill()
        ctx.strokeStyle = colors.mint
        ctx.lineWidth = 1
        ctx.stroke()
        text(inputLabel, labelLeft + 6, labelTop + 13, 11, colors.mint)
      }
    }
    ctx.restore()
    if (lyricInput && lyricEditor) {
      const currentLyricInput = lyricInput
      const selected = view?.notes.find(item => item.id === currentLyricInput.id)
      if (selected) {
        const left = Math.max(8, Math.min(x(selected.start), drawWidth - 236))
        const top = Math.max(header + 6, Math.min(y(selected.pitch) + row + 6, drawHeight - 78))
        lyricEditor.style.left = `${left}px`
        lyricEditor.style.top = `${top}px`
      }
    }
    if (sectionInput && sectionEditor) {
      sectionEditor.style.left = `${Math.max(8, Math.min(x(sectionInput.at), drawWidth - 236))}px`
      sectionEditor.style.top = `${Math.max(8, Math.min(25, drawHeight - 78))}px`
      if (sectionTextRow && sectionCaret) {
        const rowBounds = sectionTextRow.getBoundingClientRect()
        const caretBounds = sectionCaret.getBoundingClientRect()
        if (caretBounds.right > rowBounds.right - 6) sectionTextRow.scrollLeft += caretBounds.right - rowBounds.right + 6
        else if (caretBounds.left < rowBounds.left + 6) sectionTextRow.scrollLeft -= rowBounds.left + 6 - caretBounds.left
      }
    }
    if (mode === 'Melody' && !previewActive && focusedNoteId === undefined && view && cursorFitsOutline(tick, inputUnit, meterAt(tick), gridEnd)) {
      ctx.strokeStyle = colors.amber
      ctx.lineWidth = 2
      ctx.strokeRect(x(tick) + 1, y(pitch) + 2, inputLength * unit - 2, row - 4)
    }
    ctx.restore()
    rect(0, 0, drawWidth, header, colors.ruler)
    ctx.save()
    ctx.beginPath()
    const headerRight = mode === 'Melody' ? gridRight : drawWidth
    ctx.rect(gutter, 0, Math.max(0, headerRight - gutter), header)
    ctx.clip()
    for (const mark of view?.marks ?? []) {
      if (mark.at >= gridEnd) continue
      rect(x(mark.at), barLaneTop + (mark.bar === null ? 15 : 0), 1, mark.bar === null ? 9 : 24, colors.measure)
      if (mark.bar !== null) text(String(mark.bar), x(mark.at) + 6, barLaneTop + 16, 11, colors.label)
    }
    const visibleEvents = view?.events ?? []
    const sectionEvents = visibleEvents.filter(item => item.kind === 0)
    if (!sectionEvents.length || sectionEvents[0].at > start) {
      sectionEvents.unshift({ at: 0, kind: 0, value: 9, label: 'Section 1' })
    }
    sectionEvents.forEach((item, index) => {
      const left = Math.max(gutter, x(item.at))
      const right = Math.min(gridRight, x(sectionEvents[index + 1]?.at ?? start + drawWidth / unit + 2))
      if (right <= left) return
      const selected = !previewActive && mode === 'Section' && tick === item.at
      rect(left, 0, right - left - 1, 24, selected ? colors.active : '#26384d')
      ctx.save()
      ctx.beginPath()
      ctx.rect(left, 0, right - left, 24)
      ctx.clip()
      text(item.label, left + 8, 17, 12, colors.mint)
      ctx.restore()
    })
    const changes = new Map<number, TimelineEvent[]>()
    for (const item of visibleEvents) {
      if (item.kind === 0) continue
      const group = changes.get(item.at) ?? []
      group.push(item)
      changes.set(item.at, group)
    }
    const ordered = [...changes].sort(([a], [b]) => a - b)
    ordered.forEach(([at, group], index) => {
      const left = x(at)
      const right = Math.min(drawWidth, x(ordered[index + 1]?.[0] ?? start + drawWidth / unit + 2))
      if (right <= gutter || left >= drawWidth) return
      rect(left, 25, 2, 18, colors.mint)
      ctx.save()
      ctx.beginPath()
      ctx.rect(left + 4, 24, Math.max(0, right - left - 4), 20)
      ctx.clip()
      const label = group.map(item => item.label).join(' · ')
      text(label, left + 6, 38, 11, colors.label)
      ctx.restore()
    })
    view?.chords.forEach(item => {
      const left = Math.max(gutter, x(item.sounding))
      const right = Math.min(drawWidth, x(item.sounding_end))
      if (right <= left) return
      const selected = previewPosition === undefined
        ? mode === 'Block' && item.start === tick
        : item === playbackChord
      const trackFocused = previewPosition === undefined && trackFocus?.start === item.start
      const inRange = blockRange && item.start >= blockRange.first && item.start <= blockRange.last
      const fill = inRange ? (selected ? colors.blockRangeFocus : colors.blockRange)
        : selected ? colors.active : trackFocused ? 'rgba(126, 204, 238, 0.30)' : colors.chord
      rect(left + 1, chordLaneTop, right - left - 2, chordLaneHeight, fill)
      ctx.save()
      ctx.beginPath()
      ctx.rect(left, chordLaneTop, right - left, chordLaneHeight)
      ctx.clip()
      text(item.label, left + 9, chordLaneTop + 16, 14, item.borrowed ? colors.borrowedChord : colors.text)
      text(item.resolved, left + 9, chordLaneTop + 31, 10, colors.label)
      ctx.restore()
    })
    ctx.restore()
    if (previewPosition !== undefined) {
      const timelineWidth = Math.max(0, drawWidth - gutter)
      const timelineHeight = Math.max(0, drawHeight - header)
      ctx.save()
      ctx.beginPath()
      ctx.rect(gutter, header, timelineWidth, timelineHeight)
      ctx.clip()
      if (!outlineFocus) {
        rect(gutter, header, timelineWidth, timelineHeight, 'rgba(4, 9, 17, 0.42)')
        drawPreviewTrail(previewPosition)
      }
      rect(x(previewPosition) - 1, header, 3, timelineHeight, colors.preview)
      ctx.restore()
    }
    text('SEC', 9, 17, 10, colors.label)
    text('MAP', 9, 38, 10, colors.label)
    text('CHD', 9, chordLaneTop + 22, 10, colors.label)
    text('BAR', 9, barLaneTop + 16, 10, colors.label)
    frame = requestAnimationFrame(render)
  }

  function enqueue(work: () => Promise<void>) {
    queue = queue.then(work).catch(error => { status = String(error) })
  }

  function notify(message: string) {
    toast = message
    clearTimeout(toastTimer)
    toastTimer = window.setTimeout(() => { toast = '' }, 4500)
  }

  function appendTerminal(kind: TerminalEntry['kind'], text: string, category?: TerminalEntry['category']) {
    terminalLog = [...terminalLog, { kind, text, category }].slice(-500)
    requestAnimationFrame(() => { if (terminalScroll) terminalScroll.scrollTop = terminalScroll.scrollHeight })
  }

  async function preloadSoundfonts(names: Iterable<string>, scope = terminalScope) {
    const missing = [...new Set(names)].filter(name => !loadedSoundfont(name))
    terminalWait = 'Loading SoundFonts…'
    appendTerminal('info', missing.length
      ? `Loading SoundFonts: ${missing.join(', ')}`
      : 'SoundFonts already loaded; verifying selection.', scope)
    const results = await Promise.allSettled(missing.map(loadSoundfont))
    for (const result of results) {
      if (result.status === 'rejected') appendTerminal('error', String(result.reason), scope)
    }
    return results.every(result => result.status === 'fulfilled')
  }

  function projectSoundfonts() {
    return [
      ...Object.values(accompanimentSoundfonts),
      ...tracks.flatMap(track => track.instrument ? [track.instrument.name] : []),
    ]
  }

  async function initialize() {
    appendTerminal('info', 'Starting application initialization.', terminalScope)
    try {
      await read()
      const loaded = await preloadSoundfonts(projectSoundfonts())
      appendTerminal('info', loaded
        ? 'Application initialization finished.'
        : 'Application initialization finished with SoundFont errors.', terminalScope)
      status = 'Ready'
    } catch (error) {
      appendTerminal('error', String(error), terminalScope)
      status = 'Initialization failed'
    } finally {
      terminalWait = undefined
    }
  }

  async function runFile(command: GlobalCommand, discard = false) {
    if (command === 'restart') {
      appendTerminal('info', 'Restarting application.', terminalScope)
      try {
        await invoke<void>('restart_app')
      } catch (error) {
        appendTerminal('error', String(error), terminalScope)
      }
      return
    }
    terminalWait = command === 'open' ? 'Opening project…' : 'Saving project…'
    try {
      const result = command === 'open'
        ? await invoke<FileResult>('open_project', { discard })
        : await invoke<FileResult>('save_project', { saveAs: command === 'save --as' })
      if (result.kind === 'confirm') {
        terminalPrompt = {
          title: 'Unsaved changes', message: 'Open another project and discard the current edits?',
          options: ['Cancel', 'Discard and open'], selected: 0,
          onSelect: index => {
            if (index === 1) {
              appendTerminal('info', 'Discarding current edits and opening a project', terminalScope)
              enqueue(() => runFile('open', true))
            } else appendTerminal('info', 'Open cancelled', terminalScope)
          },
          onCancel: () => appendTerminal('info', 'Prompt cancelled', terminalScope),
        }
        return
      }
      if (result.kind === 'cancelled') {
        appendTerminal('info', 'File operation cancelled', terminalScope)
        return
      }
      if (result.kind === 'done') {
        if (command === 'open') {
          tick = 0
          pitch = 69
          inputUnit = 2
          focusedNoteId = undefined
          noteRange = undefined
          blockRangeAnchor = undefined
          editingTrack = highlightedTrack = 1
          setMode('Block')
          cameraX = targetX = 0
          coverage = { from: -1, through: -1 }
          contextAt = -1
          await read()
        }
        appendTerminal('info', `${command === 'open' ? 'Opened' : 'Saved'} ${result.name}${result.title_updated ? '' : ' · Window title unavailable'}`, terminalScope)
        if (command === 'open' && await preloadSoundfonts(projectSoundfonts())) {
          appendTerminal('info', 'Project SoundFonts ready.', terminalScope)
        }
      }
    } catch (error) {
      appendTerminal('error', String(error), terminalScope)
    } finally {
      terminalWait = undefined
    }
  }

  async function runTrackCommand(command: TrackCommand) {
    const scope = 'scope' in command && command.scope ? command.scope : terminalScope
    try {
      if (command.kind === 'setInitialScale') {
        const keyIds: Record<string, number> = {
          c: 0, c_sharp: 1, db: 1, d: 2, d_sharp: 3, eb: 3, e: 4,
          f: 5, f_sharp: 6, gb: 6, g: 7, g_sharp: 8, ab: 8,
          a: 9, a_sharp: 10, bb: 10, b: 11, cb: 11,
        }
        const [tonic, quality] = command.scale.split(/_(?=major$|minor$)/)
        const pitchClass = keyIds[tonic]
        if (pitchClass === undefined) throw new Error(`Unsupported scale "${command.scale}".`)
        const value = pitchClass + (quality === 'minor' ? 12 : 0)
        const result = await read(command.follow
          ? { kind: 'setInitialKeyFollowing', value, follow: command.follow }
          : { kind: 'setInitialKey', value })
        appendTerminal('info', `Initial scale set to ${command.scale}.`, scope)
        if (result?.transposition) {
          const { semitones, tracks } = result.transposition
          const direction = semitones > 0 ? 'up' : 'down'
          const amount = Math.abs(semitones)
          appendTerminal('info', `Transposed ${tracks.join(', ')} ${direction} ${amount} ${amount === 1 ? 'semitone' : 'semitones'}.`, scope)
        }
        return
      }
      if (command.kind === 'setActiveTrackInstrument') {
        const activeTrack = tracks.find(track => track.id === editingTrack)
        if (!activeTrack) throw new Error('No active track is available.')
        await runTrackCommand({
          kind: 'setTrackInstrument', name: activeTrack.name,
          instrument: command.instrument, scope: 'track/edit',
        })
        return
      }
      if (command.kind === 'addMidiTrack' && command.instrument) {
        if (!await preloadSoundfonts([command.instrument], scope)) return
        await read(command)
        appendTerminal('info', `Set SoundFont "${command.instrument}" on track "${command.name}".`, scope)
        const added = tracks.find(track => track.name === command.name)
        if (added && mode === 'Tracks') {
          highlightedTrack = added.id
          focusedNoteId = undefined
          await read()
        }
        appendTerminal('info', `Added MIDI track ${command.name}`, scope)
        return
      }
      if (command.kind === 'setTrackInstrument' && command.instrument) {
        if (!await preloadSoundfonts([command.instrument], scope)) return
        await read(command)
        appendTerminal('info', `Set SoundFont "${command.instrument}" on track "${command.name}".`, scope)
        return
      }
      await read(command)
      if (command.kind === 'addMidiTrack') {
        const added = tracks.find(track => track.name === command.name)
        if (added && mode === 'Tracks') {
          highlightedTrack = added.id
          focusedNoteId = undefined
          await read()
        }
        appendTerminal('info', `Added MIDI track ${command.name}`, scope)
      } else if (command.kind === 'renameTrack') {
        appendTerminal('info', `Track name set to ${command.new_name}`, scope)
      } else {
        appendTerminal('info', `${command.name} · ${command.instrument ?? 'No instrument'}`, scope)
      }
    } catch (error) {
      appendTerminal('error', String(error), scope)
    } finally {
      terminalWait = undefined
    }
  }

  function acceptTerminalPrompt() {
    const prompt = terminalPrompt
    if (!prompt) return
    terminalPrompt = undefined
    prompt.onSelect(prompt.selected)
  }

  function terminalKey(event: KeyboardEvent) {
    const { key } = event
    if (event.ctrlKey || event.altKey || event.metaKey) return
    if (terminalPrompt) {
      if (key === 'Escape') {
        const prompt = terminalPrompt
        terminalPrompt = undefined
        prompt.onCancel?.()
      }
      else if (key === 'ArrowLeft' || key === 'ArrowRight' || key === 'ArrowUp' || key === 'ArrowDown') {
        terminalPrompt.selected = (terminalPrompt.selected + 1) % terminalPrompt.options.length
      } else if (key === 'Enter' && !event.repeat) acceptTerminalPrompt()
      return
    }
    if (key === 'Escape') {
      if (helperVisible) { helperDismissed = true; helperRequested = false; candidate = -1 }
      else terminal = false
      return
    }
    if ((event.shiftKey && (key === 'ArrowUp' || key === 'ArrowDown')) || key === 'PageUp' || key === 'PageDown') {
      if (terminalScroll) terminalScroll.scrollTop += (key === 'ArrowUp' || key === 'PageUp' ? -1 : 1) * 100
      return
    }
    if (key === 'Enter') {
      if (event.repeat) return
      if (helperVisible) {
        const completion = candidates[candidate < 0 ? 0 : candidate]
        const { start, end } = activeTokenRange(commandLine, commandCursor)
        commandLine = commandLine.slice(0, start) + completion + commandLine.slice(end)
        commandCursor = start + completion.length
        candidate = -1
        helperDismissed = true
        helperRequested = false
        return
      }
      if (!commandLine.trim()) return
      try {
        const command = parseCommand(commandLine, terminalScope, terminalDefinitions)
        if (command !== 'clear') appendTerminal('command', `› ${commandLine}`, terminalScope)
        commandLine = ''
        commandCursor = 0
        candidate = -1
        if (command === 'clear') terminalLog = []
        else if (typeof command === 'object') {
          if ('help' in command) appendTerminal('info', command.help, terminalScope)
          else enqueue(() => runTrackCommand(command))
        }
        else enqueue(() => runFile(command))
      } catch (error) {
        appendTerminal('command', `› ${commandLine}`, terminalScope)
        appendTerminal('error', error instanceof Error ? error.message : String(error), terminalScope)
        commandLine = ''
        commandCursor = 0
      }
      return
    }
    if (key === 'ArrowUp' || key === 'ArrowDown') {
      if (helperVisible) candidate = Math.max(0, Math.min(candidates.length - 1, candidate + (key === 'ArrowUp' ? -1 : 1)))
      return
    }
    if (key === 'Tab') {
      helperDismissed = false
      helperRequested = true
      candidate = candidates.length ? 0 : -1
      return
    }
    if (key === 'ArrowLeft') commandCursor = Math.max(0, commandCursor - 1)
    else if (key === 'ArrowRight') commandCursor = Math.min(commandLine.length, commandCursor + 1)
    else if (key === 'Home') commandCursor = 0
    else if (key === 'End') commandCursor = commandLine.length
    else if (key === 'Backspace' && commandCursor > 0) {
      commandLine = commandLine.slice(0, commandCursor - 1) + commandLine.slice(commandCursor)
      commandCursor--
    } else if (key === 'Delete') {
      commandLine = commandLine.slice(0, commandCursor) + commandLine.slice(commandCursor + 1)
    } else if (/^[\x20-\x7e]$/.test(key) && commandLine.length < 120) {
      commandLine = commandLine.slice(0, commandCursor) + key + commandLine.slice(commandCursor)
      commandCursor++
    } else return
    candidate = -1
    helperDismissed = false
    helperRequested = false
  }

  function soundingChordAt(snapshot: View, position: number) {
    return snapshot.chords.find(item => item.sounding <= position && position < item.sounding_end)
  }

  function restoreEditorAtPlaybackPosition(position: number | undefined) {
    if (position === undefined || !view || mode === 'Tracks') return
    const stopAt = Math.floor(Math.min(position, view.outline_end - 1))
    const melody = mode === 'Melody'
    enqueue(async () => {
      let target = view && soundingChordAt(view, stopAt)
      if (!target) {
        const snapshot = await invoke<View>('viewport', {
          from: stopAt, through: stopAt, cursor: stopAt, trackId: viewedTrack,
        })
        target = soundingChordAt(snapshot, stopAt)
      }
      if (!target) return
      if (melody) {
        tick = target.sounding
        focusedNoteId = undefined
        noteRange = undefined
        await read(undefined, true)
      } else {
        tick = target.start
        blockRangeAnchor = undefined
        if (mode !== 'Section') setMode('Block')
        await read()
        if (mode === 'Section' && view) {
          tick = view.context[0].at
          await read()
        }
      }
    })
  }

  function stopPlayback() {
    playGeneration++
    loading = false
    stop?.()
    stop = undefined
    playing = false
    playingAt = undefined
  }

  function togglePlayback() {
    if (playing || loading) {
      restoreEditorAtPlaybackPosition(playingAt)
      stopPlayback()
      status = 'Stopped'
      return
    }
    const generation = ++playGeneration
    loading = true
    status = 'Preparing playback…'
    // Start resuming Web Audio inside the trusted key event.
    const audio = resumeAudio()
    const preview = queue.then(() => {
      let start = 0
      if (workspace === 'Outline') start = view?.chord_start ?? tick
      else if (mode === 'Melody') start = note?.start ?? tick
      return invoke<Preview>('playback', { start })
    })
    void Promise.all([audio, preview]).then(async ([audio, data]) => {
      if (generation !== playGeneration) return
      if (data.start >= data.end) {
        loading = false
        status = 'No music after the cursor'
        return
      }
      const requestedParts = previewParts(data)
      const missing = requestedParts.map(part => part.name).filter(name => !loadedSoundfont(name))
      if (missing.length) {
        terminal = true
        try {
          if (!await preloadSoundfonts(missing)) {
            loading = false
            status = 'SoundFont playback unavailable'
            return
          }
          terminal = false
        } finally {
          terminalWait = undefined
        }
      }
      if (generation !== playGeneration) return
      const parts = prepareParts(requestedParts)
      loading = false
      playing = true
      status = 'Playing'
      stop = play(audio, data, parts, position => {
        if (generation !== playGeneration) return
        if (position === undefined) restoreEditorAtPlaybackPosition(data.end)
        playingAt = position
        if (position === undefined) { playing = false; status = 'Ready' }
        else if (position + drawWidth / unit > coverage.through - 8 && !playbackReading) {
          playbackReading = true
          enqueue(async () => { try { await read() } finally { playbackReading = false } })
        }
      })
    }).catch(error => {
      if (generation !== playGeneration) return
      loading = false
      status = 'SoundFont playback unavailable. Check network access. ' + String(error)
    })
  }
  let playbackReading = false

  function meterAt(at: number) {
    const finalMeter = view?.outline_end_meter
    if (mode === 'Melody' && finalMeter && at >= finalMeter[0]) {
      return { at: finalMeter[0], value: finalMeter[1] }
    }
    const current = view?.context[3]
    let meter = current && current.at <= at ? current : { at: 0, value: 2 }
    for (const event of view?.events ?? []) {
      if (event.kind === 3 && event.at >= meter.at && event.at <= at) meter = event
    }
    return meter
  }

  async function selectNote(target: VocalNote, autoUnit?: InputUnit) {
    noteRange = undefined
    focusedNoteId = target.id
    tick = target.start
    pitch = target.pitch
    await read()
    previewFocusedNote(target.pitch)
    if (autoUnit !== undefined) inputUnit = unitForNote(target, meterAt(tick), autoUnit)
  }

  function previewFocusedNote(notePitch: number) {
    const track = tracks.find(item => item.id === editingTrack)
    if (!track?.instrument || track.muted || (view?.solo_track != null && view.solo_track !== editingTrack)) return
    previewSoundfont(track.instrument.name, notePitch, 5 * track.volume / 100)
  }

  async function updateNote(selected: VocalNote, changes: Partial<Pick<VocalNote, 'start' | 'end' | 'pitch'>>, adjustUnit = false) {
    const next = { ...selected, ...changes }
    if (next.start < 0 || next.end <= next.start || next.end > timelineEnd) {
      throw new Error('The note needs a positive duration within the timeline.')
    }
    const result = await read({ kind: 'updateNote', at: selected.start, ...next })
    if (result?.edited_note) await selectNote(result.edited_note, adjustUnit ? inputUnit : undefined)
  }

  function openLyricInput(selected: VocalNote) {
    noteRange = undefined
    lyricInput = {
      at: selected.start,
      id: selected.id,
      value: selected.pron ?? '',
      cursor: (selected.pron ?? '').length,
    }
  }

  async function commitLyricInput() {
    if (!lyricInput) return
    const current = lyricInput
    const value = current.value.trim()
    const pron = value ? value : null
    if (value && !pronunciationToKana(value)) {
      status = 'Enter one mora in romaji or kana, such as ka or kya'
      return
    }
    await read({ kind: 'setNotePron', at: current.at, id: current.id, pron })
    lyricInput = undefined
    focusedNoteId = current.id
    tick = current.at
    status = 'Pronunciation updated'
  }

  async function handleLyricInput(key: string, shift: boolean) {
    if (!lyricInput) return
    if (key === 'Escape') {
      lyricInput = undefined
    } else if (key === 'Enter') {
      try {
        await commitLyricInput()
      } catch (error) {
        status = String(error)
        notify(String(error))
      }
    } else if (key === 'ArrowLeft' || key === 'ArrowRight') {
      const delta = key === 'ArrowLeft' ? -1 : 1
      lyricInput.cursor = Math.max(0, Math.min(lyricInput.value.length, lyricInput.cursor + delta))
    } else if (key === 'Backspace' && lyricInput.cursor > 0) {
      const cursor = lyricInput.cursor
      lyricInput.value = lyricInput.value.slice(0, cursor - 1) + lyricInput.value.slice(cursor)
      lyricInput.cursor -= 1
    } else if (key === 'Delete' && lyricInput.cursor < lyricInput.value.length) {
      const cursor = lyricInput.cursor
      lyricInput.value = lyricInput.value.slice(0, cursor) + lyricInput.value.slice(cursor + 1)
    } else if (!shift && key.length === 1 && /^[a-zぁ-ゖァ-ヺ]$/iu.test(key)) {
      const cursor = lyricInput.cursor
      lyricInput.value = lyricInput.value.slice(0, cursor) + key.toLowerCase() + lyricInput.value.slice(cursor)
      lyricInput.cursor += key.length
    }
  }

  function openSectionInput() {
    const section = view?.context[0]
    if (!section) return
    sectionInput = { at: section.at, value: section.label, cursor: section.label.length, selectAll: false }
  }

  async function handleSectionInput(key: string, control: boolean) {
    if (!sectionInput) return
    const input = sectionInput
    if (control && key.toLowerCase() === 'a') {
      input.selectAll = true
    } else if (control) {
      return
    } else if (key === 'Escape') {
      sectionInput = undefined
    } else if (key === 'Enter') {
      const name = input.value.trim()
      if (!name) { status = 'Enter a section name'; return }
      try {
        await read({ kind: 'setSectionName', at: input.at, name })
        sectionInput = undefined
        status = 'Section name updated'
      } catch (error) {
        status = String(error)
        notify(String(error))
      }
    } else if (key === 'ArrowLeft' || key === 'ArrowRight' || key === 'Home' || key === 'End') {
      if (key === 'Home' || (input.selectAll && key === 'ArrowLeft')) input.cursor = 0
      else if (key === 'End' || (input.selectAll && key === 'ArrowRight')) input.cursor = input.value.length
      else input.cursor = Math.max(0, Math.min(input.value.length, input.cursor + (key === 'ArrowLeft' ? -1 : 1)))
      input.selectAll = false
    } else if (key === 'Backspace' || key === 'Delete') {
      if (input.selectAll) { input.value = ''; input.cursor = 0 }
      else if (key === 'Backspace' && input.cursor > 0) {
        input.value = input.value.slice(0, input.cursor - 1) + input.value.slice(input.cursor)
        input.cursor--
      } else if (key === 'Delete') {
        input.value = input.value.slice(0, input.cursor) + input.value.slice(input.cursor + 1)
      }
      input.selectAll = false
    } else if (key.length === 1 && key >= ' ' && key <= '~') {
      if (input.selectAll) { input.value = ''; input.cursor = 0 }
      input.value = input.value.slice(0, input.cursor) + key + input.value.slice(input.cursor)
      input.cursor++
      input.selectAll = false
    }
  }

  async function handleMelody(
    key: string, digit: number, shift: boolean, hold: MelodyHold | undefined,
  ) {
    await read()
    if (!view || view.track_id !== editingTrack) return
    const selected = note
    const left = key === 'ArrowLeft'
    const horizontal = left || key === 'ArrowRight'
    const up = key === 'ArrowUp'
    const vertical = up || key === 'ArrowDown'
    const meter = meterAt(tick)
    if (horizontal) {
      const direction = left ? -1 : 1
      if (shift && !hold && selected) {
        const target = left ? view.note_previous : view.note_next
        if (target) {
          const anchor = noteRange?.anchor ?? { at: selected.start, id: selected.id, end: selected.end }
          noteRange = { anchor, active: { at: target.start, id: target.id, end: target.end } }
          focusedNoteId = target.id
          tick = target.start
          pitch = target.pitch
          await read()
          previewFocusedNote(target.pitch)
        }
      } else if (hold === 'e') {
        const target = left ? view.note_previous : selected ? view.note_next : view.note_here ?? view.note_next
        if (target) await selectNote(target, 3)
      } else if (selected && (hold === 'd' || hold === 'f')) {
        if (noteRange && hold === 'f') { status = 'Collapse the note range before editing a note'; return }
        const delta = direction * unitTicks(inputUnit, meter)
        if (noteRange && noteRange.anchor.at !== noteRange.active.at) {
          const { anchor, active } = noteRange
          const [first, last] = anchor.at < active.at ? [anchor, active] : [active, anchor]
          await read({ kind: 'moveNoteRange', from: { at: first.at, id: first.id }, to: { at: last.at, id: last.id }, delta })
          noteRange = {
            anchor: { ...anchor, at: anchor.at + delta, end: anchor.end + delta },
            active: { ...active, at: active.at + delta, end: active.end + delta },
          }
          tick = active.at + delta
          await read()
          return
        }
        const changes = hold === 'd' ? { start: selected.start + delta, end: selected.end + delta } : { end: selected.end + delta }
        await updateNote(selected, changes, hold === 'd')
      } else if (!hold && selected && !shift) {
        if (noteRange && noteRange.anchor.at !== noteRange.active.at) {
          const { anchor, active } = noteRange
          const [first, last] = anchor.at < active.at ? [anchor, active] : [active, anchor]
          const edge = left ? first : last
          noteRange = undefined
          focusedNoteId = edge.id
          tick = edge.at
          await read()
          if (note) {
            pitch = note.pitch
            previewFocusedNote(note.pitch)
          }
          return
        }
        const target = left ? selected.start : selected.end
        if (!cursorFitsOutline(target, inputUnit, meterAt(target), view.outline_end)) return
        tick = target
        noteRange = undefined
        focusedNoteId = undefined
        await read()
      } else if (!hold && !selected) {
        const stepMeter = left ? meterAt(Math.max(0, tick - 1)) : meter
        const boundary = view.events.find(event => event.kind === 3 && event.at > tick)?.at ?? view.outline_end
        const next = stepCursor(tick, direction, inputUnit, stepMeter, boundary)
        const target = shift ? undefined : noteInStep(tick, next, view)
        if (target) await selectNote(target, 3)
        else if (next !== tick && cursorFitsOutline(next, inputUnit, meterAt(next), view.outline_end)) {
          tick = next
          await read()
        }
      }
    } else if (vertical && hold === 'c') {
      const direction = up ? 1 : -1
      const chordTones = shift ? soundingChordAt(view, tick)?.pitch_classes ?? 0 : 0
      if (shift && chordTones === 0) return
      if (selected) {
        const from = noteRange && noteRange.anchor.at < noteRange.active.at ? noteRange.anchor : noteRange?.active
        const to = noteRange && noteRange.anchor.at < noteRange.active.at ? noteRange.active : noteRange?.anchor
        const ref = { at: selected.start, id: selected.id }
        await read({ kind: 'moveNotePitch', from: from ? { at: from.at, id: from.id } : ref,
          to: to ? { at: to.at, id: to.id } : ref, direction, constraint: shift ? 'chord' : 'scale' })
        const updated = view?.notes.find(item => item.id === selected.id)
        if (updated) {
          pitch = updated.pitch
          previewFocusedNote(updated.pitch)
        }
      } else {
        pitch = shift
          ? nextPitchInChord(pitch, chordTones, direction)
          : nextPitchInScale(pitch, view.context[1].value, direction)
        previewFocusedNote(pitch)
      }
    } else if (vertical && (!hold || hold === 'x')) {
      if (noteRange) { status = 'Collapse the note range before editing a note'; return }
      const next = Math.min(127, Math.max(0, pitch + (up ? 1 : -1) * (hold === 'x' ? 12 : 1)))
      if (next !== pitch) {
        if (selected) await updateNote(selected, { pitch: next })
        else pitch = next
        previewFocusedNote(next)
      }
    } else if (!hold && (digit === 1 || digit === 2 || digit === 3)) {
      if (!selected) {
        const target = gridStart(tick, digit, meter)
        if (!cursorFitsOutline(target, digit, meter, view.outline_end)) return
        inputUnit = digit
        tick = target
        await read()
      } else if (digit <= unitForNote(selected, meter)) inputUnit = digit
    } else if (!hold && key === 'a') {
      if (noteRange) { status = 'Collapse the note range before adding a note'; return }
      const at = selected?.end ?? tick
      const insertMeter = selected ? { at, value: view.note_end_meter ?? meter.value } : meter
      const length = unitTicks(inputUnit, insertMeter)
      const result = await read({ kind: 'insertNote', at, length, pitch: selected?.pitch ?? pitch })
      if (result?.edited_note) await selectNote(result.edited_note)
    } else if (!hold && key === 'w') {
      if (selected && !noteRange) openLyricInput(selected)
      else status = 'Select one note to edit its pronunciation'
    } else if (key === 'Delete' && selected && noteRange && noteRange.anchor.at !== noteRange.active.at && (!hold || hold === 'e')) {
      const [from, to] = noteRange.anchor.at < noteRange.active.at
        ? [noteRange.anchor, noteRange.active] : [noteRange.active, noteRange.anchor]
      tick = from.at
      await read({ kind: 'deleteNoteRange', from: { at: from.at, id: from.id }, to: { at: to.at, id: to.id } })
      noteRange = undefined
      focusedNoteId = undefined
      await read()
    } else if (key === 'Delete' && selected && (!hold || hold === 'e')) {
      const previous = hold === 'e' ? view.note_previous : null
      await read({ kind: 'deleteNote', at: selected.start, id: selected.id })
      noteRange = undefined
      if (previous) await selectNote(previous, 3)
      else {
        focusedNoteId = undefined
        await read()
      }
    } else if (key === 'Escape') {
      if (noteRange) noteRange = undefined
      else {
        focusedNoteId = undefined
        await read()
      }
    }
  }

  async function handle(
    key: string, code: string, shift: boolean, control: boolean, palette: boolean,
    hold: 'f' | 'g' | undefined, melodyHold: MelodyHold | undefined,
  ) {
    if (dialog) return
    if (splitMenu) {
      if (!control) await handleSplitMenu(key)
      return
    }
    let edit: Edit | undefined
    let after: (() => void) | undefined
    const left = key === 'ArrowLeft'
    const right = key === 'ArrowRight'
    const up = key === 'ArrowUp'
    const down = key === 'ArrowDown'
    const direction = left || down ? -1 : 1
    const digit = /^Digit[1-7]$/.test(code) ? Number(code.at(-1)) : 0

    if (eventEditor) {
      const { kind, value, modulation, tempoChange } = eventEditor
      if (key === 'Escape') { eventEditor = undefined; return }
      if (key === 'Enter') {
        const edit: Edit = modulation ? { kind: 'setModulation', at: tick, modulation }
          : tempoChange ? { kind: 'setTempoChange', at: tick, change: tempoChange }
          : kind === 1 ? { kind: 'setInitialKey', value }
          : kind === 2 ? { kind: 'setInitialTempo', value }
          : { kind: 'setEvent', at: tick, lane: kind, value }
        await read(edit)
        if (view && tick !== view.chord_start) {
          tick = view.chord_start
          await read()
        }
        eventEditor = undefined
        status = eventNames[kind] + ' updated'
        return
      }
      if (left || right || up || down) {
        if (tempoChange) {
          const step = (up ? 1 : -1) * (shift ? 10 : 1)
          const next: TempoChange = left || right
            ? tempoChange.method === 'addition' ? { method: 'rate', percent: 100 } : { method: 'addition', amount: 0 }
            : tempoChange.method === 'addition'
              ? { method: 'addition', amount: Math.min(240, Math.max(-240, tempoChange.amount + step)) }
              : { method: 'rate', percent: Math.min(2509, Math.max(4, tempoChange.percent + step)) }
          eventEditor = { kind, value, tempoChange: next }
          return
        }
        if (modulation) {
          const amount = 'amount' in modulation ? modulation.amount : 0
          if (left || right) {
            const method = methods[(methods.indexOf(modulation.method) + direction + methods.length) % methods.length]
            eventEditor = {kind, value, modulation: method === 'fifths' || method === 'semitones' ? {method, amount} : {method}}
          } else if ('amount' in modulation) {
            eventEditor = {kind, value, modulation: {...modulation, amount: Math.max(-3, Math.min(3, amount + direction))}}
          }
          return
        }
        let next = value
        if (kind === 2) next = Math.min(250, Math.max(10, value + direction * (shift ? 10 : 1)))
        else if (kind === 1 && (left || right)) next = (value + 12) % 24
        else if (kind === 1) next = (value >= 12 ? 12 : 0) + (value % 12 + direction + 12) % 12
        else {
          const size = kind === 0 ? sections.length : meters.length
          next = (value + direction + size) % size
        }
        eventEditor = { kind, value: next }
      }
      return
    }
    if (menu) {
      if (key === 'Escape' || key === 'm') menu = false
      else if (up || down) eventKind = 1 + (eventKind - 1 + (up ? 2 : 1)) % 3
      else if (key === 'Enter') {
        openEventEditor(eventKind)
        menu = false
      } else if (key === 'Delete' && hasBlockEvent(eventKind)) {
        if (await applyOutlineEdit({ kind: 'deleteEvent', at: tick, lane: eventKind })) {
          if (view && tick !== view.chord_start) {
            tick = view.chord_start
            await read()
          }
          status = eventNames[eventKind] + ' removed'
        }
      }
      return
    }
    if (control && key === 'z') { edit = { kind: 'undo' }; focusedNoteId = undefined; noteRange = undefined }
    else if (control && key === 'y') { edit = { kind: 'redo' }; focusedNoteId = undefined; noteRange = undefined }
    else if (control) return
    else if (key === 'r') {
      if (shift) {
        if (workspace === 'Outline' || mode === 'Tracks') setMode('Melody')
        else {
          highlightedTrack = editingTrack
          setMode('Tracks')
        }
      }
      else setMode(workspace === 'Outline' ? 'Melody' : lastOutlineMode)
      focusedNoteId = undefined
    } else if (key === 'Tab' && workspace === 'Outline') {
      if (mode === 'Block') {
        tick = view?.context[0].at ?? 0
        setMode('Section')
      } else setMode('Block')
      focusedNoteId = undefined
    } else if (key === 'm' && mode === 'Block') {
      menu = true
    } else if (key === 's' && mode === 'Block') {
      openEventEditor(0)
    } else if (melodyHold === 'f' && workspace === 'Track' && (up || down)) {
      await read({ kind: 'adjustTrackVolume', id: viewedTrack, direction: up ? 1 : -1 })
      return
    } else if (melodyHold === 'd' && (mode === 'Melody' || mode === 'Tracks') && (up || down)) {
      const id = mode === 'Tracks' ? highlightedTrack : editingTrack
      if (id === accompaniment) {
        status = 'Accompaniment order is fixed'
        return
      }
      edit = { kind: 'moveTrack', id, direction: up ? -1 : 1 }
    } else if (mode === 'Tracks') {
      if (up || down) {
        const ids = [...tracks.map(track => track.id), accompaniment]
        const index = Math.max(0, ids.indexOf(highlightedTrack))
        highlightedTrack = ids[(index + (up ? -1 : 1) + ids.length) % ids.length]
        focusedNoteId = undefined
      }
      if (key === 'v' || (key === 'm' && highlightedTrack === accompaniment)) {
        if (key === 'v' && shift && highlightedTrack === accompaniment) {
          status = 'Select an editable track to solo'
          return
        }
        edit = { kind: key === 'v' && shift ? 'toggleTrackSolo' : 'toggleTrackMute', id: highlightedTrack }
      } else if (key === 'Delete') {
        confirmTrackDeletion()
        return
      } else if (key === 'Enter') {
        if (highlightedTrack === accompaniment) { status = 'Accompaniment is generated from the outline'; return }
        editingTrack = highlightedTrack
        focusedNoteId = undefined
        setMode('Melody')
      } else if (key === 'Escape') {
        focusedNoteId = undefined
        setMode('Melody')
      }
    } else if (mode === 'Block') {
      if (key === 'b') {
        openBassMenu()
      } else if (key === 'q') {
        if (blockRangeAnchor) openMergeDialog()
        else openSplitMenu()
      } else if (melodyHold === 'e' && (left || right) && view) {
        blockRangeAnchor = undefined
        const jumps = view.block_jumps
        tick = shift
          ? left ? jumps.previous_event : jumps.next_event
          : left ? jumps.previous_section : jumps.next_section
      } else if (hold === 'f' && (left || right)) {
        edit = { kind: 'resizeChord', at: tick, delta: direction }
      } else if (hold === 'f' && (up || down)) {
        edit = { kind: 'changeRoot', at: tick, direction }
      } else if (hold === 'g' && (left || right)) {
        if (view?.next_chord == null) return
        edit = { kind: 'offsetChordTail', at: tick, delta: direction }
      } else if (palette && (left || right || up || down)) {
        edit = { kind: 'changeSymbol', at: tick, direction: left ? 0 : right ? 1 : up ? 2 : 3 }
      } else if (left || right) {
        if (!shift && blockRangeAnchor !== undefined) {
          tick = left ? Math.min(blockRangeAnchor.start, tick) : Math.max(blockRangeAnchor.start, tick)
          blockRangeAnchor = undefined
        } else {
          const target = left ? view?.previous_chord : view?.next_chord
          if (target != null) {
            const anchor = blockRangeAnchor ?? chord
            tick = target
            blockRangeAnchor = shift && target !== anchor?.start ? anchor : undefined
          }
        }
      } else if (key === 'Escape') {
        blockRangeAnchor = undefined
      } else if (key === 'a') {
        const at = view?.chord_end
        if (at !== undefined && view) {
          edit = { kind: 'insertChord', at, length: view.chord_end - view.chord_start }
          after = () => { tick = at }
        }
      } else if (key === 'Delete' && view) {
        if (blockRangeAnchor !== undefined) {
          const first = Math.min(blockRangeAnchor.start, tick)
          const last = Math.max(blockRangeAnchor.start, tick)
          await finishStructureEdit({ kind: 'deleteChordRange', first, last }, first)
          return
        }
        if (tick !== 0 && view.context[1].at === tick) chooseModulationRemoval(tick, view.next_chord)
        else edit = { kind: 'deleteChord', at: tick, keep_modulation: false }
      } else if (digit) {
        edit = { kind: 'setDegree', at: tick, index: digit - 1, seventh: shift }
      }
    } else if (mode === 'Section') {
      if (key === 'w') {
        openSectionInput()
      } else if (left || right) {
        if (melodyHold === 'd') {
          if (tick === 0) { status = 'The first section cannot be moved'; return }
          const to = left ? view?.previous_chord : view?.next_chord
          if (to == null) return
          edit = { kind: 'moveEvent', at: tick, lane: 0, to }
          after = () => { tick = to }
        } else {
          tick = (left ? view?.previous_section : view?.next_section) ?? tick
        }
      } else if (key === 'Delete') {
        if (tick === 0) { status = 'The first section cannot be deleted'; return }
        edit = { kind: 'deleteEvent', at: tick, lane: 0 }
      }
    } else {
      try {
        const melodyDigit = /^[1-3]$/.test(key) ? Number(key) : shift ? 0 : digit
        await handleMelody(key, melodyDigit, shift, melodyHold)
        status = 'Ready'
      } catch (error) {
        const message = error instanceof Error ? error.message : String(error)
        status = message
        notify(message)
      }
      return
    }
    if (edit) {
      if (!await applyOutlineEdit(edit)) return
      status = 'Ready'
    }
    after?.()
    await read()
    const start = mode === 'Block' ? view?.chord_start : mode === 'Section' ? view?.context[0].at : undefined
    if (start !== undefined && tick !== start) {
      tick = start
      await read()
    }
  }

  function confirmTrackDeletion() {
    const track = tracks.find(item => item.id === highlightedTrack)
    if (!track) {
      status = 'Select an editable track to delete'
      return
    }
    if (tracks.length === 1) {
      status = 'Keep at least one editable track'
      return
    }
    dialog = openDialog('Delete track?', `Delete ${track.name} and all its notes?`, [
      { label: 'Delete', action: () => enqueue(async () => {
        await read({ kind: 'deleteTrack', id: track.id })
        focusedNoteId = undefined
        status = `Deleted ${track.name}`
      }) },
    ], 'danger')
  }

  async function applyOutlineEdit(edit: Edit, focusAt?: number) {
    try {
      await read(edit)
      return true
    } catch (error) {
      const message = String(error)
      if (!message.startsWith('Confirm removal: ')) throw error
      dialog = openDialog('Remove timeline content?', message.slice('Confirm removal: '.length), [
        { label: 'Remove', action: () => enqueue(() => finishStructureEdit({ ...edit, allow_removal: true }, focusAt)) },
      ], 'danger')
      return false
    }
  }

  function chooseModulationRemoval(at: number, next: number | null) {
    const remove = (keep_modulation: boolean) =>
      enqueue(() => finishStructureEdit({ kind: 'deleteChord', at, keep_modulation }))
    const choices: DialogChoice[] = [{ label: 'Remove modulation', action: () => remove(false) }]
    if (next !== null) {
      choices.push({ label: 'Move modulation to next chord', action: () => remove(true) })
    }
    dialog = openDialog('Delete chord with modulation?', 'Choose what to do with this chord’s modulation.', choices, 'danger')
  }

  async function finishStructureEdit(edit: Edit, focusAt?: number) {
    if (!await applyOutlineEdit(edit, focusAt)) return
    if (focusAt !== undefined) {
      tick = focusAt
      await read()
    }
    if (mode === 'Block') tick = view?.chord_start ?? tick
    await read()
    status = 'Ready'
  }

  function keydown(event: KeyboardEvent) {
    event.preventDefault()
    shiftHeld = event.shiftKey
    if (event.isComposing) return
    if (terminalWait) return
    if (terminal) { terminalKey(event); return }
    if (dialog) {
      if (event.key === 'Escape') dialog = undefined
      else if (event.key === 'Enter' && !event.repeat) {
        const action = dialog.choices[dialog.selected].action
        dialog = undefined
        action?.()
      } else dialog.selected = moveDialogSelection(dialog, event.key)
      return
    }
    const key = event.key.length === 1 ? event.key.toLowerCase() : event.key
    if (splitMenu) {
      if ((!event.repeat || key === 'ArrowLeft' || key === 'ArrowRight') &&
          !event.ctrlKey && !event.altKey && !event.metaKey) {
        enqueue(() => handleSplitMenu(key))
      }
      return
    }
    if (bassMenu) {
      if (!(event.repeat && ['b', 'Enter', 'Delete', 'Escape'].includes(key)) &&
          !event.ctrlKey && !event.altKey && !event.metaKey) {
        enqueue(() => handleBassMenu(key))
      }
      return
    }
    if (sectionInput) {
      if (!event.altKey && !event.metaKey) enqueue(() => handleSectionInput(event.key, event.ctrlKey))
      return
    }
    if (lyricInput) {
      if (!event.ctrlKey && !event.altKey && !event.metaKey) {
        enqueue(() => handleLyricInput(key, event.shiftKey))
      }
      return
    }
    if (key === ' ' && !event.ctrlKey && !menu && !eventEditor) {
      if (!event.repeat) togglePlayback()
      return
    }
    if (loading || playing) return
    if (key === 't' && !menu && !eventEditor && !event.ctrlKey && !event.altKey && !event.metaKey) {
      if (event.repeat) return
      terminal = true
      commandLine = ''
      commandCursor = 0
      candidate = -1
      helperDismissed = false
      helperRequested = false
      held = false
      chordHold = undefined
      melodyHolds.clear()
      return
    }
    if (!menu && !eventEditor && !event.ctrlKey && (mode === 'Block' || mode === 'Melody')) {
      if (key === 'c') {
        if (mode === 'Block') held = true
        else if (!event.repeat) melodyHolds.add('c')
        return
      }
    }
    if (!menu && !eventEditor && !event.ctrlKey && mode === 'Block') {
      if (key === 'f' || key === 'g') { chordHold = key; return }
    }
    if (!event.ctrlKey && !event.altKey && !event.metaKey &&
        ((mode === 'Block' && key === 'e') || (mode === 'Section' && key === 'd') ||
         ((mode === 'Melody' || mode === 'Tracks') && (key === 'd' || key === 'e' || key === 'f' || key === 'x')))) {
      if (!event.repeat) melodyHolds.add(key)
      return
    }
    const { code, shiftKey, ctrlKey } = event
    if (event.repeat && (['q', 'r', 's', 'Tab', 'Escape', 'Enter'].includes(key)
      || key === 'Delete'
      || (mode === 'Tracks' && (key === 'v' || key === 'm')))) return
    const palette = held
    const hold = chordHold
    const melodyHold = Array.from(melodyHolds).at(-1)
    enqueue(() => handle(key, code, shiftKey, ctrlKey, palette, hold, melodyHold))
  }

  onMount(() => {
    const cancelPointer = (event: Event) => { event.preventDefault(); event.stopImmediatePropagation() }
    const pointerEvents = [
      'pointerdown', 'pointerup', 'pointermove', 'mousedown', 'mouseup', 'mousemove', 'click',
      'dblclick', 'auxclick', 'contextmenu', 'wheel', 'dragstart', 'dragover', 'drop', 'touchstart', 'touchmove',
    ]
    for (const type of pointerEvents) window.addEventListener(type, cancelPointer, { capture: true, passive: false })
    const observer = new ResizeObserver(() => {
      drawWidth = canvas.clientWidth
      drawHeight = canvas.clientHeight
      scale = window.devicePixelRatio || 1
      canvas.width = Math.round(drawWidth * scale)
      canvas.height = Math.round(drawHeight * scale)
      enqueue(async () => { await read() })
    })
    observer.observe(canvas)
    enqueue(initialize)
    frame = requestAnimationFrame(render)
    return () => {
      observer.disconnect()
      cancelAnimationFrame(frame)
      stopPlayback()
      clearTimeout(toastTimer)
      for (const type of pointerEvents) window.removeEventListener(type, cancelPointer, true)
    }
  })
</script>

{#snippet trackVolume(volume: number)}
  {@const level = volume / 5}
  <small class="track-volume">
    <span class="track-volume-bar" role="meter" aria-label="Volume" aria-valuemin="0" aria-valuemax="20" aria-valuenow={level} aria-valuetext={level === 0 ? 'Silent' : undefined}>
      <span style:height={volume + '%'}></span>
    </span>
    <span aria-hidden="true">{level || '–'}</span>
  </small>
{/snippet}

<svelte:window onkeydown={keydown} onkeyup={event => {
  shiftHeld = event.shiftKey
  if (event.code === 'KeyC') { held = false; melodyHolds.delete('c') }
  if (event.code === 'KeyF' && chordHold === 'f' || event.code === 'KeyG' && chordHold === 'g') chordHold = undefined
  const key = event.key.toLowerCase()
  if (key === 'd' || key === 'e' || key === 'f' || key === 'x') melodyHolds.delete(key)
}} onresize={positionTerminalHelper} onblur={() => { shiftHeld = false; held = false; chordHold = undefined; melodyHolds.clear() }} />
<header>
  <strong>Derivation</strong>
  <span class="mode">{workspace}</span><span class="submode">{mode}</span>
  <span class="context">{view?.context[0].label ?? 'Section 1'} <i>·</i> {view?.context[1].label ?? 'C major'} <i>·</i> {view?.context[3].label ?? '4/4'} <i>·</i> {view?.context[2].label ?? '108 BPM'}</span>
  <span class="transport">{loading ? 'Loading audio' : playing ? 'Playing' : 'Stopped'}</span>
</header>
<main>
  <aside aria-label="Tracks" bind:this={trackList}>
    <h2>Tracks</h2>
    {#each tracks as track (track.id)}
      <div data-track-id={track.id} class:chosen={mode === 'Tracks' && highlightedTrack === track.id}>
        <span class="track-details">
          <strong class:active-track={editingTrack === track.id}>{track.name}</strong>
          <small class="track-method">{track.method[0].toUpperCase() + track.method.slice(1)}</small>
          <small>{track.instrument?.name.replaceAll('_', ' ') ?? 'No instrument'}</small>
          {#if track.muted || view?.solo_track === track.id}
            <small class="track-mix">{track.muted && view?.solo_track === track.id ? 'Muted · Solo' : track.muted ? 'Muted' : 'Solo'}</small>
          {/if}
        </span>
        {@render trackVolume(track.volume)}
      </div>
    {/each}
    <div data-track-id={accompaniment} class:chosen={mode === 'Tracks' && highlightedTrack === accompaniment}>
      <span class="track-details">
        <strong>Accompaniment</strong><small>Piano · Bass</small>
        {#if view?.accompaniment_muted}<small class="track-mix">Muted</small>{/if}
      </span>
      {#if view}{@render trackVolume(view.accompaniment_volume)}{/if}
    </div>
  </aside>
  <div class="timeline">
    <canvas bind:this={canvas} aria-label="Timeline and piano roll"></canvas>
    {#if sectionInput}
      <div class="pron-editor" aria-label="Edit section name" bind:this={sectionEditor}>
        <div class="pron-editor-heading"><strong>Section name</strong></div>
        <div class="pron-editor-input section-text-input" aria-label="Section name input" bind:this={sectionTextRow}>
          {#if sectionInput.selectAll}
            <span class="selected-text">{sectionInput.value}</span>
          {:else}
            <span>{sectionInput.value.slice(0, sectionInput.cursor)}</span><i bind:this={sectionCaret}></i><span>{sectionInput.value.slice(sectionInput.cursor)}</span>
          {/if}
        </div>
        <small>ASCII text · Ctrl+A Select all · Enter Apply · Esc Cancel</small>
      </div>
    {:else if lyricInput}
      <div class="pron-editor" aria-label="Edit note pronunciation" bind:this={lyricEditor}>
        <div class="pron-editor-heading"><strong>Pronunciation</strong><span>{pronunciationToKana(lyricInput.value) ?? 'Enter one mora'}</span></div>
        <div class="pron-editor-input" aria-label="Pronunciation input"><span>{lyricInput.value.slice(0, lyricInput.cursor)}</span><i></i><span>{lyricInput.value.slice(lyricInput.cursor)}</span></div>
        <small>Romaji or kana · Enter Apply · Esc Cancel · Backspace to clear</small>
      </div>
    {:else if menu}
      <div class="popup cursor-palette" data-cursor-popup="true" aria-label="Timeline events">
        <strong>Timeline events</strong>
        {#each [1, 2, 3] as kind}
          <span class:current={kind === eventKind} class:existing-event={hasBlockEvent(kind)}>{kind === eventKind ? '› ' : ''}{eventNames[kind]}</span>
        {/each}
        <small>↑ ↓ Select · Enter Edit · Del Remove · Esc Close</small>
      </div>
    {:else if eventEditor}
      <div class="popup cursor-palette" data-cursor-popup="true" aria-label="Edit timeline event">
        <strong>{eventEditor.modulation ? 'Modulation' : eventEditor.tempoChange ? 'Tempo change' : eventEditor.kind === 1 ? 'Initial key' : eventEditor.kind === 2 ? 'Initial tempo' : eventNames[eventEditor.kind]}</strong>
        <span class="current">{eventEditor.modulation ? modulationLabel(eventEditor.modulation) : eventEditor.tempoChange ? tempoLabel(eventEditor.tempoChange) : eventLabel(eventEditor.kind, eventEditor.value)}</span>
        <small>{eventEditor.modulation || eventEditor.tempoChange ? '← → Method · ↑ ↓ Amount' : eventEditor.kind === 1 ? '↑ ↓ Key · ← → Major / Minor' : 'Arrows Change value'} · Enter Apply · Esc Cancel</small>
      </div>
    {:else if splitMenu}
      <div class="popup cursor-palette chord-popup" data-cursor-popup="true" aria-label="Split chord block">
        <strong>Split block</strong>
        <span class="current">{splitMenu.left} : {splitMenu.beats - splitMenu.left}</span>
        <small>← → Change split · Enter Apply · Q / Esc Cancel</small>
      </div>
    {:else if bassMenu}
      <div class="popup cursor-palette chord-popup" data-cursor-popup="true" aria-label="Choose chord bass">
        <strong>Chord bass</strong>
        {#each view?.chords.find(item => item.start === bassMenu?.at)?.bass_choices ?? [] as choice}
          {@const selectedChoice = bassMenu.selected === choice.index || bassMenu.selected === choice.alternate_index}
          {@const existingBass = view?.chords.find(item => item.start === bassMenu?.at)?.bass}
          <span class:current={!bassMenu.remove && selectedChoice}
            class:existing-event={existingBass === choice.index || existingBass === choice.alternate_index}
            class:unavailable={choice.is_root}>
            {selectedChoice && bassMenu.selected === choice.alternate_index ? choice.alternate_label : choice.label} · {selectedChoice && bassMenu.selected === choice.alternate_index ? choice.alternate_pitch_name : choice.pitch_name}{choice.is_root ? ' (root)' : ''}
          </span>
        {/each}
        {#if bassMenu.remove}<span class="current">Remove bass on Enter</span>{/if}
        <small>↑ ↓ Select pitch · ← → Flat / sharp · Enter Apply · Del Remove · B / Esc Close</small>
      </div>
    {:else if held && mode === 'Block'}
      <div class="palette cursor-palette" aria-label="Chord relationships" bind:this={chordPalette}>
        <span>↑ {chord?.related[2] ?? '—'}</span>
        <span>← {chord?.related[0] ?? '—'}</span><strong>{chord?.label ?? 'N.C.'}</strong><span>{chord?.related[1] ?? '—'} →</span>
        <span>↓ {chord?.related[3] ?? '—'}</span>
      </div>
    {:else if chordHold === 'f' && mode === 'Block'}
      <div class="popup cursor-palette" aria-label="Chord duration" bind:this={chordPalette}>
        <strong>Chord duration</strong>
        <span>{chord ? `${chord.end - chord.start} sixteenths · ${chord.resolved || 'N.C.'}` : 'Select a chord slot'}</span>
        <small>← → Shorten / Lengthen by one beat · ↑ ↓ Root by semitone</small>
      </div>
    {:else if chordHold === 'g' && mode === 'Block'}
      <div class="popup cursor-palette" aria-label="Chord timing" bind:this={chordPalette}>
        <strong>Chord end and bass</strong>
        <span>{chord ? `${chord.sounding_end - chord.sounding} sixteenths · Offset ${chord.tail_offset} · ${chord.resolved || 'N.C.'}` : 'Select a chord slot'}</span>
        <small>← → Earlier / Later end</small>
      </div>
    {/if}
    {#if toast}<div class="toast" role="status">{toast}</div>{/if}
  </div>
</main>
{#if terminal}
  <div class="terminal-backdrop" aria-hidden="true"></div>
  <section class="terminal-dock" aria-label="Command terminal" bind:this={terminalDock}>
    <div class="terminal-heading"><strong>Terminal</strong><span class="terminal-context">{inputLocation.detail} &gt;</span><span class="terminal-spacer"></span><small>Global · {workspace} commands</small></div>
    <div class="terminal-log" bind:this={terminalScroll} aria-label="Terminal output" aria-live="polite">
      {#each terminalLog as entry}
        <div class="terminal-entry" class:error={entry.kind === 'error'} class:command={entry.kind === 'command'}>
          <span class="entry-category">{entry.category ?? 'System'}</span><span>{entry.text}</span>
        </div>
      {/each}
      {#if terminalPrompt}
        <div class="terminal-prompt" role="group" aria-label={terminalPrompt.title}>
          <strong>{terminalPrompt.title}</strong><span>{terminalPrompt.message}</span>
          <div class="terminal-options">
            {#each terminalPrompt.options as option, index}<span class:selected={terminalPrompt.selected === index}>{terminalPrompt.selected === index ? '› ' : '  '}{option}</span>{/each}
          </div>
          <small>← → Select · Enter Confirm · Esc Cancel</small>
        </div>
      {/if}
    </div>
    <div class="terminal-input-row" bind:this={terminalInputRow}><span class="terminal-scope">{inputLocation.detail} &gt;</span>
      {#if terminalWait}
        <div class="command-line" role="status">{terminalWait}</div>
      {:else}
        <div class="command-line" aria-label="Command input"><span>{commandLine.slice(0, commandCursor)}</span><i bind:this={terminalCaret}></i><span>{commandLine.slice(commandCursor)}</span></div>
      {/if}
    </div>
    <div class="terminal-help"><small>{terminalWait ? 'Please wait' : 'Tab Show suggestions · ↑ ↓ Select · Enter Apply / Run · Shift+↑↓ Scroll log · Esc Hide / Close'}</small></div>
    {#if helperVisible}
      <div class="terminal-helper" role="listbox" aria-label="Command completion" style={`left:${helperPosition.left}px;bottom:${helperPosition.bottom}px;--helper-max-height:${helperPosition.maxHeight}px`}>
        <div class="helper-heading"><strong>{helperLabel}</strong></div>
        <div class="helper-items" bind:this={terminalHelperList}>
          {#each candidates as item, index}
            <div class:focused={candidate === index} class="helper-item" role="option" aria-selected={candidate === index} data-candidate-index={index}>
              {#if completionToken}
                {#each item.split(completionToken) as part, partIndex}{#if partIndex > 0}<span class="helper-match">{completionToken}</span>{/if}{part}{/each}
              {:else}
                {item}
              {/if}
            </div>
          {/each}
        </div>
      </div>
    {/if}
  </section>
{/if}
<footer>
  <div class="keys">
    {#if mode === 'Block'}<span><kbd>A</kbd> Insert block</span><span><kbd>Del</kbd> Delete block</span><span><kbd>1–7</kbd> Degree</span><span><kbd>F</kbd> + ↑ ↓ Root</span><span><kbd>E</kbd> + ← → Section</span><span><kbd>E+Shift</kbd> + ← → Event</span><span><kbd>M</kbd> Events</span><span><kbd>S</kbd> Section</span><span><kbd>Tab</kbd> Select section</span>
    {:else if mode === 'Section'}<span><kbd>← →</kbd> Select section</span><span><kbd>W</kbd> Edit name</span><span><kbd>D</kbd> + ← → Move start</span><span><kbd>Del</kbd> Delete section</span><span><kbd>Tab</kbd> Go to block</span>
    {:else if mode === 'Melody'}<span><kbd>A</kbd> Add</span><span><kbd>1–3</kbd> {inputLabel}</span><span><kbd>E/D/F</kbd> + ← →</span><span><kbd>C</kbd> + ↑ ↓ Scale</span><span><kbd>C+Shift</kbd> + ↑ ↓ Chord</span><span><kbd>X</kbd> + ↑ ↓</span><span><kbd>W</kbd> Pronunciation</span><span><kbd>Del</kbd> Remove</span>
    {:else}<span><kbd>↑ ↓</kbd> Track</span><span><kbd>V</kbd> Mute</span><span><kbd>Shift+V</kbd> Solo</span><span><kbd>Del</kbd> Delete</span>{/if}
    {#if workspace === 'Track'}<span><kbd>F</kbd> + ↑ ↓ Volume</span>{/if}
    <span><kbd>R</kbd> Outline / Track</span><span><kbd>Shift+R</kbd> Track list</span><span><kbd>Tab</kbd> Header</span><span><kbd>Space</kbd> Play</span><span><kbd>T</kbd> Terminal</span>
  </div>
  <div class="status" role="status">Bar {barAt?.bar ?? '—'} · {mode === 'Section' ? view?.context[0].label ?? '—' : note ? pitchNames[note.pitch % 12] : mode === 'Melody' ? pitchNames[pitch % 12] : chord?.label ?? '—'} · {status}</div>
</footer>
{#if dialog}<ChoiceDialog {dialog} />{/if}

