import { configurationLines } from './config-lines.js';
export function configStatusEntries(inspection) {
  if (!inspection) return [];
  const names = {
    database_properties: 'database.properties', ssoclient_properties: 'ssoclient.properties',
    stcliblog4j_properties: 'stcliblog4j.properties', web_xml: 'web.xml',
    propertie_location: 'propertie.location', classpath_file: '.classpath',
  };
  const entries = Object.entries(names)
    .filter(([key]) => key !== 'propertie_location' || inspection[key]?.found)
    .map(([key, name]) => ({ key, name, file: inspection[key] }));
  (inspection.portal_files || []).forEach((file, index) => {
    const name = (file.path || file.expected_path).split(/[\\/]/).pop();
    if (name === 'ssoserver.properties' && !file.found) return;
    const entry = { key: 'portal_' + index, name, file };
    if (name === 'ssoserver.properties') entries.splice(2, 0, entry);
    else entries.push(entry);
  });
  return entries;
}

const normalize = value => String(value ?? '').replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase();
const decode = value => value.replace(/\\u([0-9a-f]{4})/gi, (_, code) => String.fromCharCode(parseInt(code, 16))).replace(/\\([\\:= ])/g, '$1');

export function configurationChecks(inspection, key, content = '') {
  const entry = configStatusEntries(inspection).find(item => item.key === key);
  if (!entry) return [];
  if (!entry.file?.found) return [{ label: 'Configuration unavailable', ok: false, detail: 'File not found.' }];
  const checks = [];
  const add = (label, actual, expected, line, path = false) => checks.push({ lines: line ? [line - 1] : [], label: label + (line ? ' (line ' + line + ')' : ''), ok: path ? normalize(actual) === normalize(expected) : actual === expected, detail: 'Current: ' + (actual || '(empty)') + ' -> Expected: ' + expected });
  const lines = content.split(/\r?\n/);
  const props = lines.flatMap((line, index) => {
    if (/^\s*[#!]/.test(line)) return [];
    const match = line.match(/^\s*([^=,:]+?)\s*([=,:])(.*)$/);
    return match ? [{ key: match[1].trim(), value: decode(match[3].trim()), line: index + 1 }] : [];
  });
  const domain = (inspection.default_portal_domain || '').replace(/\/+$/, '');
  if (entry.name === 'stcliblog4j.properties') {
    for (const prop of props.filter(p => /^log4j\.appender\..*\.File$/i.test(p.key))) {
      const filename = prop.value.replace(/\\/g, '/').split('/').pop();
      add(prop.key, prop.value, inspection.expected_log_dir + '/' + filename, prop.line, true);
    }
  } else if (entry.name === 'database.properties') {
    for (const prop of props) {
      const k = prop.key.toLowerCase();
      if (['url', 'jdbc.url', 'db.url'].includes(k)) {
        add('JDBC server', prop.value.match(/jdbc:sqlserver:\/\/([^;]+)/i)?.[1] || '', inspection.default_db_host, prop.line, true);
        add('JDBC database', prop.value.match(/databaseName=([^;]+)/i)?.[1] || '', inspection.default_db_name, prop.line, true);
      } else if (['host', 'db.host', 'database.host'].includes(k)) add(prop.key, prop.value, inspection.default_db_host, prop.line, true);
      else if (['database', 'databasename', 'db.name'].includes(k)) add(prop.key, prop.value, inspection.default_db_name, prop.line, true);
      else if (['user', 'username', 'db.user'].includes(k)) add(prop.key, prop.value, inspection.default_db_user, prop.line);
      else if (['pswd', 'password', 'db.password'].includes(k)) checks.push({ lines: [prop.line - 1], label: prop.key + ' (line ' + prop.line + ')', ok: prop.value === inspection.default_db_password, detail: prop.value === inspection.default_db_password ? 'Matches saved password.' : 'Differs from saved password.' });
    }
  } else if (/^(ssoclient|ssoclien)\.properties$/.test(entry.name) || entry.name === 'ssoserver.properties') {
    const key = entry.name === 'ssoserver.properties' ? 'SsoServerUrl' : 'PortalDomain';
    const values = props.filter(p => p.key.toLowerCase() === key.toLowerCase());
    if (!values.length) add(key, '', domain);
    for (const prop of values) add(key, prop.value, domain, prop.line, true);
    for (const prop of props.filter(p => /^(?:PortalContextPath|ContextPath)$/i.test(p.key))) {
      checks.push({
        lines: [prop.line - 1],
        label: prop.key + ' (line ' + prop.line + ')',
        ok: true,
        warning: true,
        status: 'NOTE WARNING',
        detail: 'Preserved by Auto Config. Review manually if needed.'
      });
    }
  } else if (entry.name === 'web.xml') {
    const xml = content.replace(/<!--[\s\S]*?-->/g, comment => comment.replace(/[^\n]/g, ' '));
    const xmlLines = xml.split(/\r?\n/);
    const values = [...xml.matchAll(/<param-name>\s*property-dir\s*<\/param-name>\s*<param-value>([\s\S]*?)<\/param-value>/gi)];
    values.forEach((match, index) => {
      add('property-dir ' + (index + 1), match[1].trim(), inspection.expected_properties_dir, null, true);
      const start = xml.slice(0, match.index).split('\n').length - 1;
      checks.at(-1).lines = Array.from({ length: match[0].split('\n').length }, (_, offset) => start + offset)
        .filter(lineIdx => xmlLines[lineIdx]?.trim());
    });
    if (!values.length) add('property-dir', '', inspection.expected_properties_dir);
    for (const tag of ['request-character-encoding', 'response-character-encoding']) {
      const match = xml.match(new RegExp('<' + tag + '>([\\s\\S]*?)</' + tag + '>', 'i'));
      if (match) {
        const lineNum = xml.slice(0, match.index).split('\n').length;
        const actual = match[1].trim();
        const ok = actual.toLowerCase() === 'ms932';
        checks.push({
          lines: Array.from({ length: match[0].split('\n').length }, (_, offset) => lineNum - 1 + offset),
          label: tag + ' (line ' + lineNum + ')',
          ok,
          detail: 'Current: ' + (actual || '(empty)') + ' -> Expected: MS932'
        });
      } else {
        add(tag, '', 'MS932');
      }
    }
  } else if (entry.name === 'propertie.location') {
    add('Properties directory', lines.find(line => line.trim() && !/^\s*[#!]/.test(line))?.trim() || '', inspection.expected_properties_dir, lines.findIndex(line => line.trim() && !/^\s*[#!]/.test(line)) + 1, true);
  } else if (entry.name === '.project') {
    const xml = content.replace(/<!--[\s\S]*?-->/g, comment => comment.replace(/[^\n]/g, ' '));
    checks.push({ label: 'JavaScript nature', ok: xml.includes('<nature>org.eclipse.wst.jsdt.core.jsNature</nature>'), detail: 'org.eclipse.wst.jsdt.core.jsNature' });
  } else if (entry.name === '.classpath') {
    const xml = content.replace(/<!--[\s\S]*?-->/g, comment => comment.replace(/[^\n]/g, ' '));
    const xmlLines = xml.split(/\r?\n/);
    checks.push({ lines: xmlLines.flatMap((line, index) => line.includes('org.eclipse.jst.j2ee.internal.web.container') ? [index] : []), label: 'Web app library container', ok: xml.includes('org.eclipse.jst.j2ee.internal.web.container'), detail: 'org.eclipse.jst.j2ee.internal.web.container' });
    const runtimeLines = xmlLines.flatMap((line, index) => /org\.eclipse\.jst\.server\.core\.container|runtimeTarget/.test(line) ? [index] : []);
    if (runtimeLines.length) {
      checks.push({
        lines: runtimeLines,
        label: 'Tomcat runtime container',
        ok: true,
        warning: true,
        status: 'NOTE WARNING',
        detail: 'Highlighted for manual review only (not auto-configured).'
      });
    }
    if (inspection.project_name?.toLowerCase().includes('portal')) {
      checks.push({ lines: xmlLines.flatMap((line, index) => line.includes('org.eclipse.jst.j2ee.internal.module.container') ? [index] : []), label: 'Module library container', ok: xml.includes('org.eclipse.jst.j2ee.internal.module.container'), detail: 'org.eclipse.jst.j2ee.internal.module.container' });
      for (const jar of inspection.missing_lib_jars || []) if (!xml.includes(jar)) checks.push({ label: 'Library: ' + jar, ok: false, detail: 'Missing classpath entry.' });
    }
    for (const [index, line] of xmlLines.entries()) {
      if (!/kind="lib"/.test(line)) continue;
      const path = line.match(/path="([^"]+)"/)?.[1];
      const external = path && /tomcat/i.test(path) && /^(?:[a-z]:|[\\/])/i.test(path);
      if (path) checks.push({ lines: [index], label: 'Library: ' + path, ok: !external, detail: external ? 'Remove external Tomcat library.' : 'Classpath entry present.' });
    }
  } else if (entry.name.toLowerCase().endsWith('.java')) {
    const authority = domain.replace(/^https?:\/\//, '');
    const marked = configurationLines(entry.name, content);
    for (const index of marked) {
      const line = lines[index];
      // Declarations are represented by their following rewrite when already configured.
      const variable = line.match(/^\s*String\s+(domainurl|urltx)\s*=/)?.[1];
      if (variable && lines.slice(index + 1, index + 5).some(next => new RegExp('^\\s*' + variable + '\\s*=.*\\.replace').test(next))) continue;
      const rewrite = line.match(/\.replace(?:All)?\s*\(\s*"([a-z0-9.:-]+)"\s*,\s*"([^"]*)"/i);
      const declaration = lines.slice(Math.max(0, index - 4), index).findLastIndex(previous => /^\s*String\s+(domainurl|urltx)\s*=/.test(previous) && line.trim().startsWith(previous.match(/String\s+(\w+)/)?.[1]));
      const affected = declaration >= 0 ? [Math.max(0, index - 4) + declaration, index] : [index];
      const urlOk = !!rewrite && rewrite[2] === authority;
      checks.push({ lines: affected, label: 'URL rewrite (line ' + (index + 1) + ')', ok: urlOk, status: urlOk ? 'OK CONFIG' : 'NEED CONFIG', detail: (rewrite?.[1] || 'Source IP required') + ' -> ' + authority });
    }
  }
  if (!checks.length) checks.push({ label: 'Required configuration', ok: false, detail: 'No supported configuration entries were found. Review this file before treating it as configured.' });
  if (entry.name.toLowerCase().endsWith('.java')) {
    const runtime = inspection.portal_java_runtime?.find(item => normalize(item.source_path) === normalize(entry.file.path));
    if (runtime) checks.push({ label: 'Compiled class / deployment', ok: runtime.ok, status: runtime.ok ? 'OK COMPILE' : 'NEED COMPILE', detail: runtime.detail + ' ' + runtime.class_path });
  }
  if (entry.name === 'database.properties') {
    let seenKeys = new Set();
    for (const prop of props) {
      const key = prop.key.toLowerCase();
      if (key === 'database_name') seenKeys = new Set();
      if (seenKeys.has(key)) checks.push({ lines: [prop.line - 1], label: 'Duplicate setting: ' + prop.key, ok: false, detail: 'Repeated key in the same database block. Review before running.' });
      seenKeys.add(key);
    }
    for (const [label, keys] of [
      ['Database URL / host', ['url', 'jdbc.url', 'db.url', 'database.url', 'host', 'db.host', 'database.host']],
      ['Database user', ['user', 'username', 'db.user']],
      ['Database password entry', ['pswd', 'password', 'db.password']],
    ]) if (!props.some(prop => keys.includes(prop.key.toLowerCase()))) checks.push({ label, ok: false, detail: 'Required setting is missing.' });
  }
  for (const check of inspection.runtime_config_checks || []) {
    if (check.key === key) checks.push({ label: check.label, ok: check.ok, detail: check.detail });
  }
  return checks;
}

export function javaSourceConfigState(tab, key) {
  const entry = configStatusEntries(tab?.inspection).find(item => item.key === key);
  const file = entry?.file;
  if (!file?.found) return null;
  const content = tab.activePreviewKey === key && tab.previewEditable && tab.previewDirty ? tab.previewDraftContent : tab.configContents?.[key];
  if (content === undefined) {
    const ok = !file.needs_fix;
    return { text: ok ? 'OK CONFIG' : 'NEED CONFIG', color: ok ? 'badge-green' : 'badge-yellow' };
  }
  const sourceChecks = configurationChecks(tab.inspection, key, content).filter(check => check.label !== 'Compiled class / deployment');
  const ok = sourceChecks.length > 0 && sourceChecks.every(check => check.ok);
  return { text: ok ? 'OK CONFIG' : 'NEED CONFIG', color: ok ? 'badge-green' : 'badge-yellow' };
}

export function javaCompileState(tab, key) {
  const entry = configStatusEntries(tab?.inspection).find(item => item.key === key);
  const file = entry?.file;
  if (!file?.found) return { text: 'MISSING', color: 'badge-red' };
  const runtime = tab?.inspection?.portal_java_runtime?.find(item => normalize(item.source_path) === normalize(file.path));
  const ok = !!runtime?.ok;
  return { text: ok ? 'OK COMPILE' : 'NEED COMPILE', color: ok ? 'badge-green' : 'badge-yellow' };
}

export function describeConfigStatus(tab, key) {
  const entry = configStatusEntries(tab?.inspection).find(item => item.key === key);
  if (!entry?.file?.found) return 'MISSING';
  if (entry.name.toLowerCase().endsWith('.java')) {
    const cfg = javaSourceConfigState(tab, key);
    const cmp = javaCompileState(tab, key);
    return [cfg?.text, cmp?.text].filter(Boolean).join(' / ');
  }
  const content = tab.activePreviewKey === key && tab.previewEditable && tab.previewDirty ? tab.previewDraftContent : tab.configContents?.[key];
  if (content === undefined) return entry.file.detail || 'NEEDS FIX';
  const checks = configurationChecks(tab.inspection, key, content);
  const failed = checks.filter(c => !c.ok && !c.warning);
  if (failed.length) return failed.map(c => c.label + ' (' + (c.status || 'NEEDS FIX') + ')').join(', ');
  const warnings = checks.filter(c => c.warning);
  if (warnings.length) return warnings.map(c => c.label + ' (' + (c.status || 'NOTE WARNING') + ')').join(', ');
  return 'OK';
}

export function configurationFileState(tab, key) {
  if (tab?.checkingConfig) return { text: 'CHECKING', color: 'badge-yellow' };
  const entry = configStatusEntries(tab?.inspection).find(item => item.key === key);
  const file = entry?.file;
  if (!file?.found) return { text: 'MISSING', color: 'badge-red' };
  if (entry.name.toLowerCase().endsWith('.java')) {
    return javaCompileState(tab, key);
  }
  if (key === 'database_properties' && tab.dbConnStatus === 'failed') return { text: 'ERROR', color: 'badge-red' };
  const content = tab.activePreviewKey === key && tab.previewEditable && tab.previewDirty ? tab.previewDraftContent : tab.configContents?.[key];
  if (content === undefined) return { text: 'NEEDS FIX', color: 'badge-yellow' };
  const checks = configurationChecks(tab.inspection, key, content);
  if (checks.some(check => !check.ok && !check.warning)) return { text: 'NEEDS FIX', color: 'badge-yellow' };
  if (checks.some(check => check.warning)) return { text: 'NOTE WARNING', color: 'badge-yellow' };
  if (key === 'database_properties' && (tab.dbConnStatus !== 'ok' || tab.previewDirty && tab.activePreviewKey === key)) return { text: 'PENDING', color: 'badge-yellow' };
  return { text: 'OK', color: 'badge-green' };
}

export function jumpToConfigLine(lineIndex) {
  const editor = document.getElementById('code-editor-textarea');
  if (!editor) return;
  const lines = editor.value.split('\n');
  const index = Math.max(0, Math.min(lines.length - 1, lineIndex));
  const start = lines.slice(0, index).reduce((sum, line) => sum + line.length + 1, 0);
  editor.focus({ preventScroll: true });
  editor.setSelectionRange(start, start + lines[index].replace(/\r$/, '').length);
  const style = getComputedStyle(editor);
  const lineHeight = parseFloat(style.lineHeight) || 18;
  editor.scrollTop = Math.max(0, (index - 2) * lineHeight + (parseFloat(style.paddingTop) || 0));
  editor.scrollLeft = 0;
  editor.dispatchEvent(new Event('scroll'));
}

export function configCheckLine(check, content, key) {
  if (check.lines?.length) return check.lines[0];
  const lines = (content || '').split('\n');
  let index = -1;
  if (key === 'database_properties') index = lines.findIndex(line => /^\s*(url|jdbc.url|db.url)\s*[,=:]/i.test(line));
  else if (key === 'classpath_file') index = lines.findIndex(line => /<\/classpath>/.test(line));
  else if (check.label === 'JavaScript nature') index = lines.findIndex(line => /<\/?natures>/.test(line));
  return Math.max(0, index);
}

export function renderConfigChecklist(inspection, selectedKey, content, tab) {
  const container = document.getElementById('config-checklist-items');
  if (!container) return;
  container.replaceChildren();
  if (!inspection) { container.textContent = 'Select a project.'; return; }
  const checks = configurationChecks(inspection, selectedKey, content);
  if (selectedKey === 'database_properties' && tab) {
    const pending = tab.dbConnStatus !== 'failed' && (tab.dbConnStatus !== 'ok' || tab.previewDirty);
    checks.push({ label: 'Database connection', ok: !pending && tab.dbConnStatus === 'ok', status: pending ? 'PENDING' : tab.dbConnStatus === 'failed' ? 'ERROR' : 'OK', detail: pending ? 'Save changes and test connection.' : tab.dbConnMessage || 'Connection verified.' });
  }
  if (!checks.length) { container.textContent = 'No configurable items in this selection.'; return; }
  for (const check of checks) {
    const { label, ok, warning, status, detail: description } = check;
    const row = document.createElement('div');
    row.className = 'config-check-row ' + (warning ? 'needs-attention is-warning' : ok ? 'is-ok' : 'needs-attention');
    const line = configCheckLine(check, content, selectedKey);
    row.tabIndex = 0;
    row.setAttribute('role', 'button');
    row.title = 'Go to line ' + (line + 1);
    row.addEventListener('click', () => jumpToConfigLine(line));
    row.addEventListener('keydown', event => {
      if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); jumpToConfigLine(line); }
    });
    const icon = document.createElement('span');
    icon.className = 'config-check-icon';
    icon.setAttribute('aria-hidden', 'true');
    const text = document.createElement('span');
    text.textContent = label + ' - ' + (status || (warning ? 'NOTE WARNING' : ok ? 'OK' : 'NEEDS FIX'));
    const detail = document.createElement('small');
    detail.textContent = description;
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
