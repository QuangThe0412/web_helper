import { invoke } from './modal-loading.js';
let finishPending = null;
const sourceCacheKey = tab => 'web-helper.portal-java-source.v1:' + String(tab.projectPath || '').replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase();
export function cachedPortalSource(tab) {
  if (tab.javaSourceHost) return tab.javaSourceHost;
  try {
    const saved = localStorage.getItem(sourceCacheKey(tab));
    return saved ? sourceAuthority(saved) : '';
  } catch { return ''; }
}
export function cachePortalSource(tab, source) {
  const normalized = sourceAuthority(source);
  localStorage.setItem(sourceCacheKey(tab), normalized);
  tab.javaSourceHost = normalized;
}
export function needsPortalJavaPrompt(tab, targetKey) {
  if (!tab?.inspection?.project_name?.toLowerCase().includes('portal')) return false;
  if (!targetKey) return true;
  const index = targetKey.startsWith('portal_') ? Number(targetKey.slice(7)) : -1;
  const file = tab.inspection.portal_files?.[index];
  return !!file?.found && /\.java$/i.test(file.path || file.expected_path || '');
}
export function sourceAuthority(value) {
  const source = value.trim().replace(/^https?:\/\//i, '');
  if (!/^[a-z0-9.-]+(?::[0-9]+)?$/i.test(source)) throw new Error('Enter IP or hostname, optionally followed by :port.');
  const parsed = new URL('http://' + source);
  if (!parsed.hostname || parsed.port === '0') throw new Error('Invalid host or port.');
  return source;
}
export async function requestPortalJavaSource(tab, tomcatPath, showAutoCompile = false) {
  const modal = document.getElementById('modal-portal-java');
  const input = document.getElementById('portal-java-source');
  const target = document.getElementById('portal-java-target');
  const compileRow = document.getElementById('portal-java-auto-compile-row');
  const compileChk = document.getElementById('portal-java-auto-compile');
  const status = document.getElementById('portal-java-error');
  const confirm = document.getElementById('portal-java-confirm');
  modal.style.display = 'flex';
  input.value = cachedPortalSource(tab);
  target.value = '';
  if (compileRow) compileRow.style.display = showAutoCompile ? 'flex' : 'none';
  if (compileChk) compileChk.checked = true;
  status.textContent = 'Reading Apache Tomcat URL...';
  confirm.disabled = true;
  return new Promise(resolve => {
    const finish = value => { finishPending = null; modal.style.display = 'none'; resolve(value); };
    finishPending = finish;
    invoke('inspect_tomcat_config', { tomcatPath: tomcatPath || null, projectPath: tab.projectPath }).then(info => {
      if (finishPending !== finish) return;
      if (!info?.configured_url) throw new Error('Configure Apache Tomcat URL first.');
      // Preserve the configured authority, including its explicitly configured port.
      target.value = info.configured_url.replace(/^https?:\/\//i, '').replace(/\/+$/, '');
      status.textContent = '';
      confirm.disabled = false;
      input.focus();
    }).catch(error => { if (finishPending === finish) status.textContent = String(error); });
    confirm.onclick = () => {
      try {
        const source = sourceAuthority(input.value);
        if (!target.value) return;
        cachePortalSource(tab, source);
        finish({ source, autoCompile: showAutoCompile && compileChk ? !!compileChk.checked : false });
      } catch (error) { status.textContent = String(error); input.focus(); }
    };
  });
}
export function closePortalJavaModal() {
  if (!finishPending) return false;
  finishPending(null);
  return true;
}
export function setupPortalJavaModal() {
  document.getElementById('portal-java-close').addEventListener('click', closePortalJavaModal);
  document.getElementById('portal-java-cancel').addEventListener('click', closePortalJavaModal);
  document.getElementById('portal-java-source').addEventListener('keydown', event => {
    if (event.key === 'Enter' && !document.getElementById('portal-java-confirm').disabled) document.getElementById('portal-java-confirm').click();
  });
}
