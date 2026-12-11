import { invoke as tauriInvoke } from '@tauri-apps/api/core';

const pending = new WeakMap();

export async function invoke(command, args) {
  const modals = [...document.querySelectorAll('.win95-modal-backdrop')].filter(modal => getComputedStyle(modal).display !== 'none');
  for (const modal of modals) {
    let state = pending.get(modal);
    if (!state) {
      const controls = [...modal.querySelectorAll('button, input, select, textarea')].filter(control => control.getAttribute('aria-label') !== 'Close' && !/close/i.test(control.id));
      state = { count: 0, controls: controls.map(control => [control, control.disabled]) };
      pending.set(modal, state);
      modal.setAttribute('aria-busy', 'true');
      for (const [control] of state.controls) control.disabled = true;
    }
    state.count++;
  }
  try { return await tauriInvoke(command, args); }
  finally {
    for (const modal of modals) {
      const state = pending.get(modal);
      if (--state.count === 0) {
        for (const [control, disabled] of state.controls) control.disabled = disabled;
        modal.removeAttribute('aria-busy');
        pending.delete(modal);
      }
    }
  }
}
