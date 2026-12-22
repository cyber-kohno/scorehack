<script lang="ts">
  import type { Dialog } from './dialog'

  let { dialog }: { dialog: Dialog } = $props()
</script>

<div class="overlay">
  <div class="dialog" class:danger={dialog.tone === 'danger'} role="alertdialog"
    aria-modal="true" aria-labelledby="dialog-title" aria-describedby="dialog-message">
    <h2 id="dialog-title">{dialog.title}</h2>
    <p id="dialog-message">{dialog.message}</p>
    <div class="choices" role="listbox" aria-label="Choices">
      {#each dialog.choices as choice, index}
        <div class="choice" class:selected={index === dialog.selected} role="option"
          aria-selected={index === dialog.selected}>
          <span class="marker" aria-hidden="true">{index === dialog.selected ? '›' : ''}</span>
          {choice.label}
        </div>
      {/each}
    </div>
    <small>Arrows Select · Enter Confirm · Esc Cancel</small>
  </div>
</div>

<style>
  .overlay {
    position: fixed;
    inset: 0;
    z-index: 100;
    display: grid;
    place-items: center;
    padding: 16px;
    background: #080d1499;
  }
  .dialog {
    width: min(520px, 100%);
    max-height: calc(100vh - 32px);
    overflow: auto;
    padding: 16px;
    border: 1px solid var(--accent);
    border-radius: 8px;
    background: var(--panel, #192332);
    box-shadow: 0 12px 32px #0009;
  }
  .danger { border-color: #ffc683; }
  h2 { margin: 0 0 8px; font-size: 16px; }
  p { margin: 0; line-height: 1.5; overflow-wrap: anywhere; white-space: pre-line; }
  .choices { display: grid; gap: 4px; margin: 14px 0; }
  .choice {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 8px;
    border: 1px solid var(--border);
    border-radius: 4px;
  }
  .selected { border-color: var(--accent); background: #294849; color: var(--accent); }
  .marker { flex: 0 0 10px; }
  small { color: var(--muted); }
</style>
