import { configurationLines } from './config-lines.js';
import { configurationChecks } from './config-status.js';
export { configurationLines } from './config-lines.js';

export function configurationLineStates(tab, content) {
  const checks = configurationChecks(tab.inspection, tab.activePreviewKey, content);
  const states = new Map();
  for (const check of checks) {
    const lineOk = check.ok && !check.warning;
    for (const line of check.lines || []) {
      // One incorrect or warning value makes the entire line a warning.
      states.set(line, (states.get(line) ?? true) && lineOk);
    }
  }
  const name = (tab.previewFilePath || '').split(/[\\/]/).pop().toLowerCase();
  for (const line of configurationLines(tab.previewFilePath, content)) {
    if (name === '.classpath' && /org\.eclipse\.jst\.server\.core\.container|runtimeTarget/.test(content.split('\n')[line])) { states.set(line, false); continue; }
    if (states.has(line)) continue;
    if (name === '.project' || name === '.classpath') states.set(line, checks.length > 0 && checks.every(check => check.ok));
    else if (/^ssoclie|^ssoserver/.test(name) && /ContextPath\s*[,=:]/i.test(content.split('\n')[line])) states.set(line, false);
  }
  return states;
}

export function renderEditorHighlights(tab) {
  const editor = document.getElementById('code-editor-textarea');
  const layer = document.getElementById('editor-line-highlights');
  if (!editor || !layer) return;
  layer.replaceChildren();
  if (!tab?.previewEditable || tab.activePreviewKey === 'activity_log' || tab.activePreviewKey === 'stclib_app_log') return;
  const style = getComputedStyle(editor);
  const lineHeight = parseFloat(style.lineHeight);
  const padding = parseFloat(style.paddingTop);
  const fragment = document.createDocumentFragment();
  for (const [index, ok] of configurationLineStates(tab, editor.value)) {
    const top = padding + index * lineHeight - editor.scrollTop;
    if (top + lineHeight < 0 || top > editor.clientHeight) continue;
    const highlight = document.createElement('div');
    highlight.className = 'editor-line-highlight ' + (ok ? 'is-ok' : 'needs-attention');
    highlight.style.top = top + 'px';
    highlight.style.height = lineHeight + 'px';
    highlight.style.width = editor.clientWidth + 'px';
    fragment.appendChild(highlight);
  }
  layer.appendChild(fragment);
}

export function setupEditorHighlights(getActiveTab) {
  const editor = document.getElementById('code-editor-textarea');
  const refresh = () => renderEditorHighlights(getActiveTab());
  editor.addEventListener('scroll', refresh);
  new ResizeObserver(refresh).observe(editor);
}
