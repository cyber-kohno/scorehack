export type GlobalCommand = 'open' | 'save' | 'save --as' | 'restart'
export type FileResult =
  | { kind: 'confirm' | 'cancelled' }
  | { kind: 'done'; name: string; title_updated: boolean }

export type TerminalScope =
  | 'global' | 'outline' | 'outline/section' | 'outline/block'
  | 'track' | 'track/select' | 'track/edit' | 'track/melody' | 'track/list'
export type TerminalCategory = TerminalScope | 'System'
export type TerminalEntry = { kind: 'command' | 'info' | 'error'; text: string; category?: TerminalCategory }
export type TerminalPrompt = {
  title: string; message: string; options: string[]; selected: number
  onSelect: (index: number) => void; onCancel?: () => void
}

export type TerminalOption = {
  name: string
  description: string
  takesValue?: boolean
  optionalValue?: boolean
  valueName?: string
  required?: boolean
  values?: readonly string[]
}
export type TerminalArgument = {
  name: string
  description: string
  required?: boolean
  values?: readonly string[]
  suggestions?: readonly string[]
}

export type TrackCommand =
  | { kind: 'setInitialScale'; scale: string; follow?: 'nearest' | 'up' | 'down' }
  | { kind: 'addMidiTrack'; name: string; method: 'vocal'; instrument: string | null }
  | { kind: 'setTrackInstrument'; name: string; instrument: string | null; scope?: TerminalScope }
  | { kind: 'setActiveTrackInstrument'; instrument: string | null }
  | { kind: 'renameTrack'; name: string; new_name: string }

export function trackCommandDefinitions(
  trackNames: readonly string[], instruments: readonly string[],
): readonly TerminalCommandDefinition[] {
  const scopes = ['track/select'] as const
  const name = { name: 'name', required: true, description: 'An existing track name.', suggestions: trackNames }
  return [
    ...commandDefinitions,
    {
      name: 'initial', scopes: ['outline/block'], description: 'Set initial song properties.',
      subcommands: [{
        name: 'scale', scopes: ['outline/block'], description: 'Set the initial key and scale.',
        action: 'setInitialScale',
        arguments: [{
          name: 'key_scale', required: true, description: 'A supported fifth-circle key and scale.',
          values: KEY_SCALE_CANDIDATES,
        }],
        options: [{
          name: '--follow', description: 'Transpose all track melodies. Omit the direction for the nearest pitch shift that fits.',
          takesValue: true, optionalValue: true, valueName: 'up|down', values: ['up', 'down'],
        }],
      }],
    },
    {
      name: 'inst', scopes: ['track/edit'], description: 'Change the active track SoundFont instrument.',
      action: 'setActiveTrackInstrument',
      arguments: [{
        name: 'instrument', required: true, description: 'A SoundFont instrument or none to clear it.',
        values: [...instruments, 'none'],
      }],
    },
    {
      name: 'add', scopes, description: 'Add a track.',
      subcommands: [{
        name: 'midi', scopes, description: 'Add a MIDI track.', action: 'addMidiTrack',
        arguments: [
          { name: 'name', required: true, description: 'A unique name with 1–48 ASCII letters, digits, or underscores.' },
          { name: 'method', required: true, description: 'MIDI track method. Available method is vocal.', values: ['vocal'] },
        ],
        options: [{
          name: '--inst', description: 'SoundFont instrument. Omit to leave the track silent.',
          takesValue: true, valueName: 'instrument', values: instruments,
        }],
      }],
    },
    {
      name: 'mod', scopes, description: 'Modify a track.',
      subcommands: [
        {
          name: 'inst', scopes, description: 'Change or clear a track instrument.', action: 'setTrackInstrument',
          arguments: [name, {
            name: 'instrument', required: true, description: 'A SoundFont instrument or none to clear it.',
            values: [...instruments, 'none'],
          }],
        },
        {
          name: 'name', scopes, description: 'Rename a track.', action: 'renameTrack',
          arguments: [name, {
            name: 'new_name', required: true, description: 'A unique name with 1–48 ASCII letters, digits, or underscores.',
          }],
        },
      ],
    },
  ]
}
export type TerminalCommandDefinition = {
  name: string
  description: string
  scopes: readonly TerminalScope[]
  action?: string
  subcommands?: readonly TerminalCommandDefinition[]
  arguments?: readonly TerminalArgument[]
  options?: readonly TerminalOption[]
  /** help uses the rest of the line as a command path. */
  helpTarget?: boolean
}
export type TerminalInvocation = {
  action: string
  path: string[]
  positionals: string[]
  options: Record<string, string | true>
}

export const commandDefinitions: readonly TerminalCommandDefinition[] = [
  { name: 'clear', scopes: ['global'], description: 'Clear the terminal log.', action: 'clear' },
  {
    name: 'help', scopes: ['global'], description: 'Show available commands or details for a command path.',
    action: 'help', helpTarget: true,
  },
  { name: 'open', scopes: ['global'], description: 'Open a project using the file chooser.', action: 'open' },
  {
    name: 'save', scopes: ['global'], description: 'Save to the current file, or choose a file on first save.',
    action: 'save', options: [{ name: '--as', description: 'Choose a new save location.' }],
  },
  { name: 'restart', scopes: ['global'], description: 'Restart the application process.', action: 'restart' },
]

export const KEY_SCALE_CANDIDATES = [
  'c_major', 'g_major', 'd_major', 'a_major', 'e_major', 'b_major', 'f_sharp_major', 'c_sharp_major',
  'f_major', 'bb_major', 'eb_major', 'ab_major', 'db_major', 'gb_major', 'cb_major',
  'a_minor', 'e_minor', 'b_minor', 'f_sharp_minor', 'c_sharp_minor', 'g_sharp_minor', 'd_sharp_minor',
  'd_minor', 'g_minor', 'c_minor', 'f_minor', 'bb_minor', 'eb_minor', 'ab_minor',
] as const

function isAvailable(definition: TerminalCommandDefinition, scope: TerminalScope) {
  return definition.scopes.some(item => item === 'global' || item === scope || scope.startsWith(`${item}/`))
}

function visibleChildren(definition: TerminalCommandDefinition, scope: TerminalScope) {
  return (definition.subcommands ?? []).filter(child => isAvailable(child, scope))
}

function words(line: string) { return line.trim().split(/\s+/).filter(Boolean) }

export function activeTokenRange(line: string, cursor: number) {
  let start = Math.max(0, Math.min(cursor, line.length))
  let end = start
  while (start > 0 && line[start - 1] !== ' ') start--
  while (end < line.length && line[end] !== ' ') end++
  return { start, end, token: line.slice(start, end), previous: line.slice(0, start).trim() }
}

function rootCandidates(scope: TerminalScope, definitions: readonly TerminalCommandDefinition[]) {
  return definitions.filter(item => isAvailable(item, scope))
}

function findPath(path: readonly string[], scope: TerminalScope, definitions: readonly TerminalCommandDefinition[]) {
  let siblings = rootCandidates(scope, definitions)
  let current: TerminalCommandDefinition | undefined
  for (const part of path) {
    current = siblings.find(item => item.name === part)
    if (!current) return undefined
    siblings = visibleChildren(current, scope)
  }
  return current
}

function optionByName(definition: TerminalCommandDefinition, name: string) {
  return definition.options?.find(option => option.name === name)
}

function completionContext(prefixTokens: string[], token: string, scope: TerminalScope, definitions: readonly TerminalCommandDefinition[]) {
  if (!prefixTokens.length) return { label: 'COMMAND', options: rootCandidates(scope, definitions).map(item => item.name) }
  const { current, remaining } = nodeAtTokens(prefixTokens, scope, definitions)
  if (!current) return { label: 'COMMAND', options: [] }
  if (current.helpTarget) {
    const targetPath = prefixTokens.slice(1)
    const parent = targetPath.length ? findPath(targetPath, scope, definitions) : undefined
    const options = targetPath.length ? (parent ? visibleChildren(parent, scope) : []) : rootCandidates(scope, definitions)
    return { label: 'COMMAND PATH', options: options.map(item => item.name) }
  }
  if (current.subcommands?.length) {
    const options = remaining.length ? [] : visibleChildren(current, scope)
    return { label: 'SUBCOMMAND', options: options.map(item => item.name) }
  }

  let argIndex = 0
  const seenOptions = new Set<string>()
  let pendingOption: TerminalOption | undefined
  for (const part of remaining) {
    if (pendingOption && !part.startsWith('--')) { pendingOption = undefined; continue }
    if (part.startsWith('--')) {
      pendingOption = undefined
      const option = optionByName(current, part)
      if (!option || seenOptions.has(part)) continue
      seenOptions.add(part)
      if (option.takesValue) pendingOption = option
      continue
    }
    argIndex++
  }
  if (pendingOption && !(pendingOption.optionalValue && token.startsWith('-'))) {
    return { label: pendingOption.valueName ?? 'VALUE', options: pendingOption.values ?? [] }
  }

  const argument = current.arguments?.[argIndex]
  const options = (current.options ?? []).filter(item => !seenOptions.has(item.name)).map(item => item.name)
  if (argument && !token.startsWith('-')) {
    return { label: argument.name, options: [...(argument.values ?? argument.suggestions ?? [])] }
  }
  return { label: 'OPTION', options }
}

export function commandCandidates(
  line: string, cursor: number, scope: TerminalScope,
  definitions: readonly TerminalCommandDefinition[] = commandDefinitions,
): string[] {
  const { start, token } = activeTokenRange(line, cursor)
  const prefix = words(line.slice(0, start))
  const context = completionContext(prefix, token, scope, definitions)
  const matching = context.options.filter(choice => choice.includes(token))
  const choices = [
    ...matching.filter(choice => choice.startsWith(token)),
    ...matching.filter(choice => !choice.startsWith(token)),
  ]
  // Skip the popup when the only candidate is already entered.
  if (choices.length === 1 && choices[0] === token) return []
  return choices
}

function nodeAtTokens(tokens: readonly string[], scope: TerminalScope, definitions: readonly TerminalCommandDefinition[]) {
  let current = rootCandidates(scope, definitions).find(item => item.name === tokens[0])
  if (!current) return { current: undefined, path: [] as string[], remaining: tokens.slice(1) }
  const path = [current.name]
  let index = 1
  while (index < tokens.length) {
    const parent: TerminalCommandDefinition | undefined = current
    if (!parent) break
    const child: TerminalCommandDefinition | undefined = visibleChildren(parent, scope).find(item => item.name === tokens[index])
    if (!child) break
    current = child
    path.push(child.name)
    index++
  }
  return { current, path, remaining: tokens.slice(index) }
}

function describeParameters(items: readonly (TerminalArgument | TerminalOption)[] | undefined) {
  if (!items?.length) return '  None'
  return items.map(item => {
    const value = 'takesValue' in item ? optionValueUsage(item) : ''
    const requirement = item.required ? 'required' : 'optional'
    return `  ${item.name}${value} (${requirement}) · ${item.description}`
  }).join('\n')
}

function optionValueUsage(option: TerminalOption) {
  if (!option.takesValue) return ''
  const name = option.valueName ?? 'value'
  return option.optionalValue ? ` [${name}]` : ` <${name}>`
}

function usage(definition: TerminalCommandDefinition, prefix: readonly string[] = []) {
  const args = (definition.arguments ?? []).map(arg => arg.required ? `<${arg.name}>` : `[${arg.name}]`)
  const options = (definition.options ?? []).map(option => {
    const value = optionValueUsage(option)
    return option.required ? `${option.name}${value}` : `[${option.name}${value}]`
  })
  const children = definition.subcommands?.length ? definition.subcommands.map(item => item.name).join('|') : ''
  return [...prefix, definition.name, ...(children ? [`<${children}>`] : []), ...args, ...options].join(' ')
}

function helpText(scope: TerminalScope, path: readonly string[], definitions: readonly TerminalCommandDefinition[]) {
  if (!path.length) {
    const available = rootCandidates(scope, definitions)
    return [`Available commands in ${scope}`, ...available.map(item => `${item.name} · ${item.description}`)].join('\n')
  }
  const definition = findPath(path, scope, definitions)
  if (!definition) throw new Error(`[${path.join(' ')}] command path not found.`)
  const children = visibleChildren(definition, scope)
  return [
    definition.description,
    `Usage: ${usage(definition, path.slice(0, -1))}`,
    ...(children.length ? ['Subcommands', children.map(item => `  ${item.name} · ${item.description}`).join('\n')] : []),
    'Arguments', describeParameters(definition.arguments),
    'Options', describeParameters(definition.options),
  ].join('\n')
}

function fail(definition: TerminalCommandDefinition, path: string[], message: string): never {
  throw new Error(`[${path.join(' ')}] ${message} Usage: ${usage(definition, path.slice(0, -1))}`)
}

export function parseInvocation(
  line: string, scope: TerminalScope,
  definitions: readonly TerminalCommandDefinition[] = commandDefinitions,
): TerminalInvocation {
  const tokens = words(line)
  const first = tokens[0]
  if (!first) throw new Error('Enter a command.')
  const roots = rootCandidates(scope, definitions)
  const root = roots.find(item => item.name === first)
  if (!root) {
    const elsewhere = definitions.some(item => item.name === first)
    throw new Error(elsewhere ? `[${first}] command is unavailable in ${scope}.` : `[${first}] command not found.`)
  }
  if (root.helpTarget) {
    return { action: root.action ?? 'help', path: [root.name], positionals: [helpText(scope, tokens.slice(1), definitions)], options: {} }
  }

  const located = nodeAtTokens(tokens, scope, definitions)
  const definition = located.current!
  const path = located.path
  let remaining = located.remaining
  if (definition.subcommands?.length && !visibleChildren(definition, scope).length) {
    fail(definition, path, `No subcommands are available in ${scope}.`)
  }
  if (definition.subcommands?.length) {
    const token = remaining[0]
    if (!token) fail(definition, path, 'A subcommand is required.')
    fail(definition, path, `Unknown subcommand "${token}".`)
  }

  const positionals: string[] = []
  const optionValues: Record<string, string | true> = {}
  const options = new Map((definition.options ?? []).map(option => [option.name, option]))
  while (remaining.length) {
    const token = remaining.shift()!
    if (!token.startsWith('--')) {
      if (positionals.length >= (definition.arguments?.length ?? 0)) fail(definition, path, `Unexpected argument "${token}".`)
      positionals.push(token)
      continue
    }
    const option = options.get(token)
    if (!option) fail(definition, path, `Unknown option "${token}".`)
    if (token in optionValues) fail(definition, path, `Duplicate option "${token}".`)
    if (option.takesValue) {
      const value = remaining[0]
      if (!value || value.startsWith('--')) {
        if (!option.optionalValue) fail(definition, path, `Option "${token}" requires <${option.valueName ?? 'value'}>.`)
        optionValues[token] = true
      } else {
        remaining.shift()
        if (option.values?.length && !option.values.includes(value)) fail(definition, path, `Invalid value "${value}" for ${token}.`)
        optionValues[token] = value
      }
    } else optionValues[token] = true
  }
  for (let index = 0; index < (definition.arguments ?? []).length; index++) {
    const argument = definition.arguments![index]
    if (argument.required && positionals[index] === undefined) fail(definition, path, `Missing required argument <${argument.name}>.`)
    if (positionals[index] && argument.values?.length && !argument.values.includes(positionals[index])) {
      fail(definition, path, `Invalid value "${positionals[index]}" for <${argument.name}>.`)
    }
  }
  for (const option of definition.options ?? []) {
    if (option.required && !(option.name in optionValues)) fail(definition, path, `Missing required option ${option.name}.`)
  }
  return { action: definition.action ?? path.join(' '), path, positionals, options: optionValues }
}

export function commandHelp(scope: TerminalScope, name?: string, definitions: readonly TerminalCommandDefinition[] = commandDefinitions) {
  return helpText(scope, name ? words(name) : [], definitions)
}

export function parseCommand(
  line: string, scope: TerminalScope, definitions = commandDefinitions,
): GlobalCommand | 'clear' | { help: string } | TrackCommand {
  const invocation = parseInvocation(line, scope, definitions)
  if (invocation.action === 'help') return { help: invocation.positionals[0] ?? commandHelp(scope) }
  if (invocation.action === 'setInitialScale') {
    const follow = invocation.options['--follow']
    return {
      kind: 'setInitialScale', scale: invocation.positionals[0],
      follow: follow === true ? 'nearest' : follow === 'up' || follow === 'down' ? follow : undefined,
    }
  }
  if (invocation.action === 'save' && invocation.options['--as'] === true) return 'save --as'
  if (invocation.action === 'restart') return 'restart'
  if (invocation.action === 'open' || invocation.action === 'save' || invocation.action === 'clear') return invocation.action
  const [name, value] = invocation.positionals
  if (invocation.action === 'addMidiTrack' && value === 'vocal') {
    const instrument = invocation.options['--inst']
    return { kind: 'addMidiTrack', name, method: value, instrument: typeof instrument === 'string' ? instrument : null }
  }
  if (invocation.action === 'setTrackInstrument') {
    return { kind: 'setTrackInstrument', name, instrument: value === 'none' ? null : value, scope: 'track/select' }
  }
  if (invocation.action === 'setActiveTrackInstrument') {
    return { kind: 'setActiveTrackInstrument', instrument: invocation.positionals[0] === 'none' ? null : invocation.positionals[0] }
  }
  if (invocation.action === 'renameTrack') return { kind: 'renameTrack', name, new_name: value }
  throw new Error(`Unsupported command action "${invocation.action}".`)
}

export function inputPart(line: string, cursor: number, scope: TerminalScope, definitions = commandDefinitions) {
  const { token, previous } = activeTokenRange(line, cursor)
  return { label: completionContext(words(previous), token, scope, definitions).label, detail: scope }
}
