import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { commandCandidates, commandHelp, inputPart, parseCommand, parseInvocation, trackCommandDefinitions } from './terminal.ts'

const instruments = ['flute', 'acoustic_grand_piano', 'bright_acoustic_piano']
const scopedDefinitions = [
  {
    name: 'add', scopes: ['track/select'], description: 'Add a track.', subcommands: [
      {
        name: 'midi', scopes: ['track/select'], description: 'Add a MIDI track.', action: 'test.add-midi',
        arguments: [
          { name: 'name', description: 'Track name.', required: true },
          { name: 'method', description: 'Track method.', required: true, values: ['vocal', 'melodic'] },
        ],
        options: [{ name: '--inst', description: 'SoundFont instrument.', takesValue: true, valueName: 'instrument', values: instruments }],
      },
      {
        name: 'audio', scopes: ['track/select'], description: 'Add an audio track.', action: 'test.add-audio',
        arguments: [{ name: 'name', description: 'Track name.', required: true }],
      },
    ],
  },
  {
    name: 'mod', scopes: ['track/select'], description: 'Modify a track.', subcommands: [
      {
        name: 'inst', scopes: ['track/select'], description: 'Change instrument.', action: 'test.mod-inst',
        arguments: [
          { name: 'name', description: 'Existing track name.', required: true },
          { name: 'instrument', description: 'SoundFont instrument.', required: true, values: instruments },
        ],
      },
      {
        name: 'name', scopes: ['track/select'], description: 'Rename a track.', action: 'test.mod-name',
        arguments: [
          { name: 'name', description: 'Existing track name.', required: true },
          { name: 'new_name', description: 'New track name.', required: true },
        ],
      },
    ],
  },
  { name: 'help', scopes: ['global'], description: 'Show help.', action: 'help', helpTarget: true },
]

test('scoped command is offered only in track/select', () => {
  assert.deepEqual(commandCandidates('a', 1, 'track/select', scopedDefinitions), ['add'])
  assert.deepEqual(commandCandidates('a', 1, 'track/edit', scopedDefinitions), [])
  assert.throws(() => parseInvocation('add midi vo1 vocal', 'track/edit', scopedDefinitions), /unavailable in track\/edit/)
})

test('subcommand and option values complete from the active grammar position', () => {
  assert.deepEqual(commandCandidates('add m', 5, 'track/select', scopedDefinitions), ['midi'])
  assert.deepEqual(commandCandidates('add midi vo1 vocal --inst flu', 28, 'track/select', scopedDefinitions), ['flute'])
  assert.deepEqual(commandCandidates('mod inst vo1 bright', 22, 'track/select', scopedDefinitions), ['bright_acoustic_piano'])
})

test('required arguments and value options parse into a structured invocation', () => {
  assert.deepEqual(parseInvocation('add midi vo1 vocal --inst flute', 'track/select', scopedDefinitions), {
    action: 'test.add-midi', path: ['add', 'midi'], positionals: ['vo1', 'vocal'], options: { '--inst': 'flute' },
  })
  assert.deepEqual(parseInvocation('add midi vo1 vocal', 'track/select', scopedDefinitions).options, {})
  assert.deepEqual(parseInvocation('mod name vo1 new_vo1', 'track/select', scopedDefinitions).positionals, ['vo1', 'new_vo1'])
})

test('help describes scoped subcommands and their arguments', () => {
  const detail = parseInvocation('help add midi', 'track/select', scopedDefinitions).positionals[0]
  assert.match(detail, /Usage: add midi <name> <method> \[--inst <instrument>\]/)
  assert.match(detail, /method \(required\)/)
  assert.match(commandHelp('track/select', undefined, scopedDefinitions), /add · Add a track/)
  assert.doesNotMatch(commandHelp('track/edit', undefined, scopedDefinitions), /add ·/)
  assert.deepEqual(commandCandidates('help add mi', 11, 'track/select', scopedDefinitions), ['midi'])
})

test('parse errors identify missing values, invalid values, duplicate options, and extra arguments', () => {
  assert.throws(() => parseInvocation('add midi vo1', 'track/select', scopedDefinitions), /Missing required argument <method>/)
  assert.throws(() => parseInvocation('add midi vo1 vocal --inst', 'track/select', scopedDefinitions), /requires <instrument>/)
  assert.throws(() => parseInvocation('add midi vo1 vocal --inst cello', 'track/select', scopedDefinitions), /Invalid value "cello"/)
  assert.throws(() => parseInvocation('add midi vo1 vocal --inst flute --inst flute', 'track/select', scopedDefinitions), /Duplicate option "--inst"/)
  assert.throws(() => parseInvocation('add midi vo1 vocal extra', 'track/select', scopedDefinitions), /Unexpected argument "extra"/)
})

test('existing global commands retain their established CLI behavior', () => {
  assert.equal(parseCommand('open', 'track/edit'), 'open')
  assert.equal(parseCommand('save', 'outline/block'), 'save')
  assert.equal(parseCommand('save --as', 'track/select'), 'save --as')
  assert.equal(parseCommand('restart', 'track/edit'), 'restart')
  assert.equal(parseCommand('clear', 'outline/section'), 'clear')
  assert.match(parseCommand('help save', 'track/edit').help, /Usage: save/)
  assert.throws(() => parseCommand('save --unknown', 'track/edit'), /Unknown option/)
})

test('registered track commands use the current track names and built-in SoundFont catalog', () => {
  const instruments = JSON.parse(readFileSync(new URL('../src-tauri/src/editor/soundfont-names.json', import.meta.url), 'utf8'))
  const scope = 'track/select'
  const defs = trackCommandDefinitions(['Melody', 'vo1'], instruments)
  const candidates = (line, activeScope = scope) => commandCandidates(line, line.length, activeScope, defs)
  assert.deepEqual(candidates('mod name '), ['Melody', 'vo1'])
  assert.deepEqual(candidates('mod inst v'), ['vo1'])
  assert.deepEqual(candidates('mod inst vo1 flu'), ['flute', 'pan_flute'])
  assert.deepEqual(candidates('add midi vo1 vocal --inst '), instruments)
  assert.deepEqual(candidates('inst piano', 'track/edit'), instruments.filter(instrument => instrument.includes('piano')))
  assert.deepEqual(candidates('inst ', 'track/edit'), instruments.concat('none'))
  assert.match(commandHelp('track/edit', 'inst', defs), /inst <instrument>/)
  assert.throws(() => parseCommand('inst made_up', 'track/edit', defs), /Invalid value/)
  assert.throws(() => parseCommand('inst flute', 'track/select', defs), /unavailable in track\/select/)
  const optionValue = 'add midi vo1 vocal --inst '
  assert.equal(inputPart(optionValue, optionValue.length, scope, defs).label, 'instrument')
  assert.deepEqual(candidates('add '), ['midi'])
  assert.deepEqual(candidates('mod ', 'track/edit'), [])
  assert.doesNotMatch(commandHelp('track/edit', undefined, defs), /add ·|mod ·/)
  assert.match(commandHelp(scope, 'mod inst', defs), /mod inst <name> <instrument>/)
  assert.deepEqual(parseCommand('add midi vo2 vocal --inst flute', scope, defs), {
    kind: 'addMidiTrack', name: 'vo2', method: 'vocal', instrument: 'flute',
  })
  assert.equal(parseCommand('add midi vo2 vocal', scope, defs).instrument, null)
  assert.equal(parseCommand('mod inst vo1 none', scope, defs).instrument, null)
  assert.deepEqual(parseCommand('inst flute', 'track/edit', defs), {
    kind: 'setActiveTrackInstrument', instrument: 'flute',
  })
  assert.deepEqual(parseCommand('inst none', 'track/edit', defs), {
    kind: 'setActiveTrackInstrument', instrument: null,
  })
  assert.deepEqual(parseCommand('mod name vo1 lead', scope, defs), {
    kind: 'renameTrack', name: 'vo1', new_name: 'lead',
  })
  assert.throws(() => parseCommand('mod inst vo1 flute', 'track/edit', defs), /unavailable in track\/edit/)
  assert.throws(() => parseCommand('add midi vo1 vocal --inst made_up', scope, defs), /Invalid value/)
  assert.throws(() => parseCommand('add audio vo1', scope, defs), /Unknown subcommand/)
  const renamed = trackCommandDefinitions(['Melody', 'lead'], instruments)
  assert.deepEqual(commandCandidates('mod inst ', 9, scope, renamed), ['Melody', 'lead'])
})

test('completion matches text anywhere in available command names and argument values', () => {
  const defs = trackCommandDefinitions(['vo1'], instruments)
  const candidates = line => commandCandidates(line, line.length, 'track/select', defs)
  assert.deepEqual(candidates('estart'), ['restart'])
  assert.deepEqual(candidates('restart'), [])
  assert.deepEqual(candidates('mod inst vo1 piano'), ['acoustic_grand_piano', 'bright_acoustic_piano'])
  assert.deepEqual(candidates('add midi vo2 vocal --inst acoustic'), ['acoustic_grand_piano', 'bright_acoustic_piano'])
  const fluteDefs = trackCommandDefinitions(['vo1'], ['flute', 'pan_flute'])
  const exactWithAlternatives = 'mod inst vo1 flute'
  assert.deepEqual(commandCandidates(exactWithAlternatives, exactWithAlternatives.length, 'track/select', fluteDefs), ['flute', 'pan_flute'])
  const broadMatch = candidates('a')
  assert.equal(broadMatch[0], 'add')
  assert.ok(broadMatch.includes('restart'))
  assert.ok(broadMatch.indexOf('add') < broadMatch.indexOf('restart'))
})
test('initial scale supports optional follow direction, completion, and help', () => {
  const scope = 'outline/block'
  const defs = trackCommandDefinitions([], [])
  const line = 'initial scale d_major'
  for (const [suffix, follow] of [['', undefined], [' --follow', 'nearest'], [' --follow up', 'up'], [' --follow down', 'down']]) {
    assert.deepEqual(parseCommand(line + suffix, scope, defs), { kind: 'setInitialScale', scale: 'd_major', follow })
  }
  const candidates = text => commandCandidates(text, text.length, scope, defs)
  assert.deepEqual(candidates(line + ' --f'), ['--follow'])
  assert.deepEqual(candidates(line + ' --follow '), ['up', 'down'])
  assert.match(commandHelp(scope, 'initial scale', defs), /\[--follow \[up\|down\]\]/)
  assert.throws(() => parseCommand(line + ' --follow sideways', scope, defs), /Invalid value/)
  assert.throws(() => parseCommand(line + ' --follow --follow up', scope, defs), /Duplicate option/)
})
