export function configStatusEntries(inspection) {
  if (!inspection) return [];
  const names = {
    database_properties: 'database.properties', ssoclient_properties: 'ssoclient.properties',
    stcliblog4j_properties: 'stcliblog4j.properties', web_xml: 'web.xml',
    propertie_location: 'propertie.location', classpath_file: '.classpath',
  };
  const entries = Object.entries(names).map(([key, name]) => ({ key, name, file: inspection[key] }));
  (inspection.portal_files || []).forEach((file, index) => {
    const name = (file.path || file.expected_path).split(/[\\/]/).pop();
    if (name === 'ssoserver.properties' && !file.found) return;
    const entry = { key: 'portal_' + index, name, file };
    if (name === 'ssoserver.properties') entries.splice(2, 0, entry);
    else entries.push(entry);
  });
  return entries;
}

export function renderConfigChecklist(inspection, selectedKey) {
  const container = document.getElementById('config-checklist-items');
  if (!container) return;
  container.replaceChildren();
  if (!inspection) { container.textContent = 'Select a project.'; return; }
  const selected = configStatusEntries(inspection).filter(entry => entry.key === selectedKey);
  if (!selected.length) { container.textContent = 'Select a configuration file.'; return; }
  for (const { name, file } of selected) {
    const ok = !!file?.found && !file.needs_fix;
    const row = document.createElement('div');
    row.className = 'config-check-row ' + (ok ? 'is-ok' : 'needs-attention');
    const icon = document.createElement('span');
    icon.className = 'config-check-icon';
    icon.setAttribute('aria-hidden', 'true');
    const text = document.createElement('span');
    text.textContent = name + ' — ' + (ok ? 'OK' : file?.found ? 'NEEDS FIX' : 'MISSING');
    const detail = document.createElement('small');
    detail.textContent = file?.detail || (ok ? 'Configured.' : 'File not found.');
    row.append(icon, text, detail);
    container.appendChild(row);
  }
}

export function configResultMessage(result, selectedKey) {
  const selected = configStatusEntries(result.inspection).find(entry => entry.key === selectedKey);
  const scope = selectedKey ? selected?.name || selectedKey : 'All config';
  const changes = result.changes || [];
  const missing = result.skipped_files || [];
  let message = changes.length ? scope + ' updated:\n- ' + changes.join('\n- ') : scope + ' is already up to date.';
  if (missing.length) message += '\nMissing files: ' + missing.join(', ');
  return message;
}

export function setupConfigChecklist() {
  const handle = document.getElementById('config-checklist-resizer');
  const panel = document.getElementById('config-checklist');
  const pane = document.getElementById('right-preview-pane');
  const setHeight = height => {
    const maximum = Math.max(64, pane.clientHeight - 140);
    const next = Math.max(64, Math.min(maximum, height));
    panel.style.flexBasis = next + 'px';
    handle.setAttribute('aria-valuenow', String(Math.round(next)));
    handle.setAttribute('aria-valuemax', String(Math.round(maximum)));
  };
  handle.addEventListener('pointerdown', event => {
    if (event.button !== 0) return;
    event.preventDefault();
    const startY = event.clientY;
    const startHeight = panel.getBoundingClientRect().height;
    handle.setPointerCapture(event.pointerId);
    pane.classList.add('resizing-checklist');
    const move = current => setHeight(startHeight + startY - current.clientY);
    const stop = () => {
      pane.classList.remove('resizing-checklist');
      handle.removeEventListener('pointermove', move);
      handle.removeEventListener('pointerup', stop);
      handle.removeEventListener('pointercancel', stop);
      handle.removeEventListener('lostpointercapture', stop);
    };
    handle.addEventListener('pointermove', move);
    handle.addEventListener('pointerup', stop);
    handle.addEventListener('pointercancel', stop);
    handle.addEventListener('lostpointercapture', stop);
  });
  handle.addEventListener('keydown', event => {
    if (!['ArrowUp', 'ArrowDown'].includes(event.key)) return;
    event.preventDefault();
    setHeight(panel.getBoundingClientRect().height + (event.key === 'ArrowUp' ? 20 : -20));
  });
  new ResizeObserver(() => setHeight(panel.getBoundingClientRect().height)).observe(pane);
}
