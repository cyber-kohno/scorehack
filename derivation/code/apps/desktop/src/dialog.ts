export type DialogChoice = {
  label: string
  action?: () => void
}

export type Dialog = {
  title: string
  message: string
  choices: readonly DialogChoice[]
  selected: number
  tone?: 'danger'
}

export function openDialog(title: string, message: string, choices: readonly DialogChoice[], tone?: Dialog['tone']): Dialog {
  return { title, message, choices: [{ label: 'Cancel' }, ...choices], selected: 0, tone }
}

export function moveDialogSelection(dialog: Dialog, key: string) {
  if (key === 'ArrowLeft' || key === 'ArrowUp') return Math.max(0, dialog.selected - 1)
  if (key === 'ArrowRight' || key === 'ArrowDown') return Math.min(dialog.choices.length - 1, dialog.selected + 1)
  return dialog.selected
}
