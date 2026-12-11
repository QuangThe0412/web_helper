import { invoke } from './modal-loading.js';

const fileKey = path => path.replace(/\\/g, '/').toLowerCase();

export function rememberOriginalContent(tab, path, content) {
  tab.configBaselines ||= new Map();
  const key = fileKey(path);
  if (!tab.configBaselines.has(key)) tab.configBaselines.set(key, content);
}

export function originalContent(tab, path) {
  return tab.configBaselines?.get(fileKey(path));
}

export async function resetConfigFile(tab, key) {
  const file = key.startsWith('portal_') ? tab.inspection?.portal_files?.[Number(key.slice(7))] : tab.inspection?.[key];
  if (!file?.path) throw new Error('File is unavailable.');
  const content = originalContent(tab, file.path);
  if (content === undefined) throw new Error('The original content is unavailable in this session.');
  await invoke('reset_config_file', { path: file.path, fallback: content });
  await invoke('clean_config_classes', { projectPath: tab.projectPath, sourcePath: file.path });
}

function configEntries(inspection = {}) {
  const keys = ['database_properties', 'ssoclient_properties', 'stcliblog4j_properties', 'web_xml', 'propertie_location', 'classpath_file'];
  return [...keys.map(key => [key, inspection[key]]), ...(inspection.portal_files || []).map((file, index) => ['portal_' + index, file])];
}

export async function resetAllConfigFiles(tab) {
  const result = { restored: [], unchanged: [], unavailable: [], failed: [] };
  const seen = new Set();
  for (const [key, file] of configEntries(tab.inspection)) {
    if (!file?.found || !file.path || seen.has(fileKey(file.path))) continue;
    seen.add(fileKey(file.path));
    const content = originalContent(tab, file.path);
    if (content === undefined) { result.unavailable.push(file.path); continue; }
    try {
      const current = await invoke('read_text_file', { path: file.path });
      await resetConfigFile(tab, key);
      (current === content ? result.unchanged : result.restored).push(file.path);
    } catch (error) { result.failed.push({ path: file.path, error: String(error) }); }
  }
  return result;
}

export async function captureConfigBaselines(tab, targetKey) {
  tab.configBaselines ||= new Map();
  const inspection = tab.inspection || {};
  const files = targetKey
    ? [targetKey.startsWith('portal_') ? inspection.portal_files?.[Number(targetKey.slice(7))] : inspection[targetKey]]
    : configEntries(inspection).map(([, file]) => file);
  const paths = [...new Set(files.filter(file => file?.found && file?.path).map(file => file.path))];
  await Promise.all(paths.map(async path => {
    const key = fileKey(path);
    try {
      const content = await invoke('original_config_file', { path });
      tab.configBaselines.set(key, content);
    } catch (error) {
      throw new Error('Cannot capture original content for ' + path + ': ' + String(error));
    }
  }));
}

export function diffLines(before, after) {
  if (before === after) return [];
  const left = before.split('\n');
  const right = after.split('\n');
  let prefix = 0;
  while (prefix < left.length && prefix < right.length && left[prefix] === right[prefix]) prefix++;
  let leftEnd = left.length;
  let rightEnd = right.length;
  while (leftEnd > prefix && rightEnd > prefix && left[leftEnd - 1] === right[rightEnd - 1]) { leftEnd--; rightEnd--; }
  const rows = leftEnd - prefix;
  const cols = rightEnd - prefix;
  const result = [];
  for (let i = Math.max(0, prefix - 3); i < prefix; i++) result.push([' ', left[i]]);
  // Bound memory for large files. A large changed block is shown as a single replacement.
  if (rows * cols > 2000000) {
    for (let i = prefix; i < leftEnd; i++) result.push(['-', left[i]]);
    for (let i = prefix; i < rightEnd; i++) result.push(['+', right[i]]);
  } else {
    const table = Array.from({ length: rows + 1 }, () => new Uint32Array(cols + 1));
    for (let i = rows - 1; i >= 0; i--) {
      for (let j = cols - 1; j >= 0; j--) {
        table[i][j] = left[prefix + i] === right[prefix + j] ? table[i + 1][j + 1] + 1 : Math.max(table[i + 1][j], table[i][j + 1]);
      }
    }
    let i = 0;
    let j = 0;
    while (i < rows || j < cols) {
      if (i < rows && j < cols && left[prefix + i] === right[prefix + j]) {
        result.push([' ', left[prefix + i++]]); j++;
      } else if (j < cols && (i === rows || table[i][j + 1] > table[i + 1][j])) {
        result.push(['+', right[prefix + j++]]);
      } else { result.push(['-', left[prefix + i++]]); }
    }
  }
  for (let i = leftEnd; i < Math.min(left.length, leftEnd + 3); i++) result.push([' ', left[i]]);
  return result;
}

export async function openFileDiff(tab) {
  if (!tab?.previewEditable || !tab.previewFilePath) return;
  const path = tab.previewFilePath;
  const before = originalContent(tab, path);
  const draft = tab.previewDirty ? tab.previewDraftContent : null;
  let current;
  try { current = draft ?? await invoke('read_text_file', { path }); }
  catch (error) {
    document.getElementById('modal-file-diff').style.display = 'flex';
    document.getElementById('diff-path').textContent = path;
    document.getElementById('diff-content').replaceChildren();
    document.getElementById('diff-status').textContent = 'Cannot read current file: ' + String(error);
    return;
  }
  if (before === undefined) {
    document.getElementById('modal-file-diff').style.display = 'flex';
    document.getElementById('diff-path').textContent = path;
    document.getElementById('diff-content').replaceChildren();
    document.getElementById('diff-status').textContent = 'Original content is unavailable. Changes made before this session cannot be compared.';
    return;
  }
  const lines = diffLines(before, current);
  document.getElementById('modal-file-diff').style.display = 'flex';
  document.getElementById('diff-path').textContent = path;
  document.getElementById('diff-status').textContent = lines.length ? '+ Added lines / - Removed lines' : 'No changes.';
  const output = document.getElementById('diff-content');
  output.replaceChildren();
  const fragment = document.createDocumentFragment();
  for (const [type, text] of lines) {
    const line = document.createElement('span');
    line.className = type === '+' ? 'diff-added' : type === '-' ? 'diff-removed' : '';
    line.textContent = type + ' ' + text.replace(/\r$/, '');
    fragment.appendChild(line);
  }
  output.appendChild(fragment);
}

export function setupDiffModal() {
  const close = () => { document.getElementById('modal-file-diff').style.display = 'none'; };
  document.getElementById('btn-close-diff').addEventListener('click', close);
  document.getElementById('modal-btn-close-diff').addEventListener('click', close);
}
