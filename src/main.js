import { invoke } from '@tauri-apps/api/core';

let projectTabs = [];
let activeTabId = null;
let tabCounter = 0;
let historyListCache = [];
let darkTheme = false;
let dbPasswordVisible = false;

function normalizeProjectKeyLocal(rawPath) {
  const clean = String(rawPath || '').trim().replace(/^["']+|["']+$/g, '').replace(/\//g, '\\');
  if (!clean) return '';
  const noTrail = clean.length > 3 ? clean.replace(/\\+$/, '') : clean;
  return noTrail.toLowerCase();
}

function getFolderLeafName(path) {
  const clean = String(path || '').trim().replace(/[\\/]+$/, '');
  if (!clean) return 'New Tab';
  const parts = clean.split(/[\\/]/);
  return parts[parts.length - 1] || clean;
}

function escapeHtml(str) {
  return String(str ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function formatCurrentTime() {
  const d = new Date();
  const hh = String(d.getHours()).padStart(2, '0');
  const mm = String(d.getMinutes()).padStart(2, '0');
  const ss = String(d.getSeconds()).padStart(2, '0');
  return `${hh}:${mm}:${ss}`;
}

function createTabState(projectPath = '') {
  tabCounter += 1;
  return {
    id: `tab_${Date.now()}_${tabCounter}`,
    requestSeq: 0,
    projectPath: projectPath || '',
    projectPathKey: normalizeProjectKeyLocal(projectPath),
    inspection: null,
    dbInfo: null,
    dbConnStatus: 'idle',
    dbConnMessage: '',
    dbConnDurationMs: null,
    dbConnSeq: 0,
    activePreviewKey: 'database_properties',
    previewContent: '',
    activityLogs: [],
    footerStatus: 'Ready',
  };
}

function getActiveTab() {
  return projectTabs.find((t) => t.id === activeTabId) || null;
}

function getTabById(id) {
  return projectTabs.find((t) => t.id === id) || null;
}

function showAlert(title, htmlMsg, icon = '[i]') {
  const modal = document.getElementById('alert-modal');
  const titleEl = document.getElementById('alert-title');
  const msgEl = document.getElementById('alert-message');
  const iconEl = document.getElementById('alert-icon');
  if (!modal) return;
  if (titleEl) titleEl.textContent = title;
  if (msgEl) msgEl.innerHTML = htmlMsg;
  if (iconEl) iconEl.textContent = icon;
  modal.style.display = 'flex';
}

function closeAlert() {
  const modal = document.getElementById('alert-modal');
  if (modal) modal.style.display = 'none';
}

function appendTabLog(tab, message) {
  if (!tab) return;
  tab.activityLogs.push(`[${formatCurrentTime()}] ${message}`);
  if (tab.id === activeTabId && tab.activePreviewKey === 'activity_log') {
    renderPreviewPane(tab);
  }
}

async function persistTabsState() {
  try {
    const openTabs = projectTabs
      .map((t) => (t.projectPath || '').trim())
      .filter((p) => p !== '');
    const activeTab = getActiveTab();
    const activeIdx =
      activeTab && activeTab.projectPath
        ? openTabs.findIndex(
            (p) => normalizeProjectKeyLocal(p) === normalizeProjectKeyLocal(activeTab.projectPath)
          )
        : 0;
    await invoke('save_tabs_state', {
      openTabs,
      activeTabIndex: activeIdx >= 0 ? activeIdx : 0,
    });
  } catch (err) {
    console.error('Failed to persist tabs state:', err);
  }
}

function renderTabsBar() {
  const listEl = document.getElementById('project-tabs-list');
  if (!listEl) return;
  listEl.innerHTML = '';

  projectTabs.forEach((tab) => {
    const tabDiv = document.createElement('div');
    tabDiv.className = `project-tab${tab.id === activeTabId ? ' active' : ''}`;
    tabDiv.title = tab.projectPath || 'Empty project tab';

    const titleSpan = document.createElement('span');
    titleSpan.className = 'project-tab-title';
    titleSpan.textContent = tab.projectPath ? getFolderLeafName(tab.projectPath) : 'New Tab';
    tabDiv.appendChild(titleSpan);

    if (projectTabs.length > 1) {
      const closeBtn = document.createElement('button');
      closeBtn.type = 'button';
      closeBtn.className = 'project-tab-close';
      closeBtn.textContent = 'x';
      closeBtn.title = 'Close tab';
      closeBtn.addEventListener('click', (e) => {
        e.stopPropagation();
        closeTab(tab.id);
      });
      tabDiv.appendChild(closeBtn);
    }

    tabDiv.addEventListener('click', () => {
      switchToTab(tab.id);
    });
    listEl.appendChild(tabDiv);
  });
}

function updateHistoryDropdown(historyList = [], activePath = '') {
  const labelEl = document.getElementById('history-dropdown-label');
  const menuEl = document.getElementById('history-dropdown-menu');
  if (!labelEl || !menuEl) return;

  const activeKey = normalizeProjectKeyLocal(activePath);
  const items = Array.isArray(historyList) ? historyList : [];
  if (items.length === 0) {
    labelEl.textContent = '(No history)';
    menuEl.innerHTML = '<div class="history-empty-row">(No history)</div>';
    return;
  }

  const matched = items.find((p) => normalizeProjectKeyLocal(p) === activeKey);
  labelEl.textContent = matched || items[0];
  menuEl.innerHTML = '';

  items.forEach((histPath) => {
    const row = document.createElement('div');
    row.className = `history-item-row${normalizeProjectKeyLocal(histPath) === activeKey ? ' active' : ''}`;
    row.title = histPath;

    const textSpan = document.createElement('span');
    textSpan.className = 'history-item-text text-mono';
    textSpan.textContent = histPath;
    row.appendChild(textSpan);

    const delBtn = document.createElement('button');
    delBtn.type = 'button';
    delBtn.className = 'win95-btn history-item-delete';
    delBtn.textContent = 'x';
    delBtn.title = 'Remove from history';
    delBtn.addEventListener('click', async (e) => {
      e.stopPropagation();
      try {
        const updated = await invoke('remove_project_history', { path: histPath });
        historyListCache = updated.history || [];
        updateHistoryDropdown(historyListCache, (getActiveTab() || {}).projectPath || '');
      } catch (err) {
        console.error('Remove history error:', err);
      }
    });
    row.appendChild(delBtn);

    row.addEventListener('click', async () => {
      menuEl.style.display = 'none';
      await openOrSwitchProject(histPath);
    });
    menuEl.appendChild(row);
  });
}

function setStatusBadge(el, statusText, badgeClass) {
  if (!el) return;
  el.textContent = statusText;
  el.className = `badge ${badgeClass}`;
}

function renderFilePathRows(tab) {
  const insp = (tab && tab.inspection) || null;
  const mapping = [
    ['db', insp ? insp.database_properties : null, 'database.properties'],
    ['sso', insp ? insp.ssoclient_properties : null, 'ssoclient.properties'],
    ['log4j', insp ? insp.stcliblog4j_properties : null, 'stcliblog4j.properties'],
    ['webxml', insp ? insp.web_xml : null, 'web.xml'],
    ['proploc', insp ? insp.propertie_location : null, 'propertie.location'],
    ['classpath', insp ? insp.classpath_file : null, '.classpath'],
  ];

  mapping.forEach(([key, st, fileName]) => {
    const inputEl = document.getElementById(`path-${key}`);
    const badgeEl = document.getElementById(`badge-${key}`);
    const btnEl = document.getElementById(`btn-open-${key}`);

    if (!tab || !tab.projectPath || !insp || !st) {
      if (inputEl) {
        inputEl.value = '';
        inputEl.classList.remove('is-missing-path');
        inputEl.title = `Select a Web project directory to locate ${fileName}`;
      }
      setStatusBadge(badgeEl, 'N/A', 'badge-gray');
      if (btnEl) {
        btnEl.disabled = true;
        btnEl.dataset.filePath = '';
      }
      return;
    }

    const displayPath = st.path || st.expected_path || '';
    const isMissing = !st.found && !!displayPath;
    if (inputEl) {
      inputEl.value = displayPath;
      inputEl.classList.toggle('is-missing-path', isMissing);
      inputEl.title = st.found
        ? `${st.path}\n${st.detail || ''}`
        : `Missing file (searched: ${displayPath})`;
    }
    const badgeClass = !st.found
      ? 'badge-red'
      : st.needs_fix
        ? 'badge-yellow'
        : 'badge-green';
    setStatusBadge(badgeEl, st.status || (st.found ? 'OK' : 'MISSING'), badgeClass);
    if (btnEl) {
      btnEl.disabled = !st.found;
      btnEl.dataset.filePath = st.path || '';
      btnEl.title = st.found ? `Open ${st.path}` : `Missing: ${displayPath}`;
    }
  });
}

function renderAutoConfigInputs(tab) {
  const insp = (tab && tab.inspection) || null;
  const dbHost = document.getElementById('input-db-host');
  const dbName = document.getElementById('input-db-name');
  const dbUser = document.getElementById('input-db-user');
  const dbPwd = document.getElementById('input-db-password');
  const ssoCtx = document.getElementById('input-sso-context');
  const ssoDom = document.getElementById('input-sso-domain');
  const logDir = document.getElementById('input-log-dir');
  const propDir = document.getElementById('input-property-dir');
  const tomcatRoot = document.getElementById('input-tomcat-root');
  const tomcatRuntime = document.getElementById('input-tomcat-runtime');
  const missingLibsNote = document.getElementById('missing-libs-note');
  const libBadge = document.getElementById('web-lib-summary-badge');

  if (!insp || !insp.is_valid_directory) {
    if (logDir) logDir.value = '';
    if (propDir) propDir.value = '';
    if (missingLibsNote) missingLibsNote.textContent = 'Select a valid Web project directory.';
    setStatusBadge(libBadge, 'WEB-INF/lib: 0 JARs', 'badge-gray');
    setStatusBadge(document.getElementById('cfg-status-db'), 'N/A', 'badge-gray');
    setStatusBadge(document.getElementById('cfg-status-sso'), 'N/A', 'badge-gray');
    setStatusBadge(document.getElementById('cfg-status-paths'), 'N/A', 'badge-gray');
    setStatusBadge(document.getElementById('cfg-status-classpath'), 'N/A', 'badge-gray');
    return;
  }

  if (dbHost) dbHost.value = insp.default_db_host || '10.51.162.54\\YSZY_UT';
  if (dbName) dbName.value = insp.default_db_name || 'UT_013';
  if (dbUser) dbUser.value = insp.default_db_user || 'UT_013';
  if (dbPwd) dbPwd.value = insp.default_db_password || 'UT_013';
  if (ssoCtx) ssoCtx.value = insp.default_portal_context_path || `/${insp.project_name}`;
  if (ssoDom) ssoDom.value = insp.default_portal_domain || 'http://localhost:8080';
  if (logDir) logDir.value = insp.expected_log_dir || '';
  if (propDir) propDir.value = insp.expected_properties_dir || '';
  if (tomcatRoot && insp.detected_tomcat_path) {
    tomcatRoot.value = insp.detected_tomcat_path;
  }
  if (tomcatRuntime) {
    tomcatRuntime.value = insp.derived_tomcat_runtime || 'Apache Tomcat v11.0';
  }

  const missingList = insp.missing_lib_jars || [];
  if (missingLibsNote) {
    missingLibsNote.textContent =
      missingList.length > 0
        ? `${missingList.length} JAR(s) to add: ${missingList.join(', ')}`
        : `All ${insp.web_lib_jar_count || 0} JAR(s) already linked`;
    missingLibsNote.title = missingList.join('\n') || missingLibsNote.textContent;
  }
  if (libBadge) {
    setStatusBadge(
      libBadge,
      `WEB-INF/lib: ${insp.web_lib_jar_count || 0} JARs (${missingList.length} missing)`,
      missingList.length > 0 ? 'badge-yellow' : 'badge-green'
    );
  }

  const dbSt = insp.database_properties;
  setStatusBadge(
    document.getElementById('cfg-status-db'),
    dbSt.status,
    !dbSt.found ? 'badge-red' : dbSt.needs_fix ? 'badge-yellow' : 'badge-green'
  );
  const ssoSt = insp.ssoclient_properties;
  setStatusBadge(
    document.getElementById('cfg-status-sso'),
    ssoSt.status,
    !ssoSt.found ? 'badge-red' : ssoSt.needs_fix ? 'badge-yellow' : 'badge-green'
  );
  const pathsNeedFix =
    insp.stcliblog4j_properties.needs_fix ||
    insp.web_xml.needs_fix ||
    insp.propertie_location.needs_fix;
  setStatusBadge(
    document.getElementById('cfg-status-paths'),
    pathsNeedFix ? 'NEEDS FIX' : 'OK',
    pathsNeedFix ? 'badge-yellow' : 'badge-green'
  );
  const cpSt = insp.classpath_file;
  setStatusBadge(
    document.getElementById('cfg-status-classpath'),
    cpSt.status,
    !cpSt.found ? 'badge-red' : cpSt.needs_fix ? 'badge-yellow' : 'badge-green'
  );
}

function renderFooterUI(tab) {
  const tomcatVal = document.getElementById('footer-tomcat-val');
  const dbVal = document.getElementById('footer-db-val');
  const dbBtn = document.getElementById('footer-db-btn');
  const statusEl = document.getElementById('footer-status-text');

  const insp = tab && tab.inspection;
  const tcPath =
    (insp && insp.detected_tomcat_path) ||
    (document.getElementById('input-tomcat-root') &&
      document.getElementById('input-tomcat-root').value.trim()) ||
    '';
  if (tomcatVal) {
    tomcatVal.textContent = tcPath || 'Not detected';
    tomcatVal.title = tcPath || 'Click to browse local Apache Tomcat folder';
  }

  if (dbBtn) {
    dbBtn.classList.remove('footer-db-ok', 'footer-db-err', 'footer-db-testing');
  }
  const dbInfo = tab && tab.dbInfo;
  if (!dbVal) return;

  if (!dbInfo || !dbInfo.found) {
    dbVal.textContent = 'N/A';
    if (dbBtn) {
      dbBtn.title = 'Click to inspect & test Database connection';
    }
  } else {
    dbVal.textContent = dbInfo.summary_label || 'Configured';
    const st = (tab && tab.dbConnStatus) || 'idle';
    if (dbBtn) {
      if (st === 'ok') dbBtn.classList.add('footer-db-ok');
      else if (st === 'failed') dbBtn.classList.add('footer-db-err');
      else if (st === 'testing') dbBtn.classList.add('footer-db-testing');
      dbBtn.title = [
        `Server: ${dbInfo.effective_server || '-'}`,
        `Database: ${dbInfo.database || '-'}`,
        `User: ${dbInfo.user || '-'}`,
        `Connection: ${st.toUpperCase()}${tab.dbConnMessage ? ` - ${tab.dbConnMessage}` : ''}`,
      ].join('\n');
    }
  }

  if (statusEl) {
    statusEl.textContent = (tab && tab.footerStatus) || 'Ready';
  }
}

async function loadPreviewFileForTab(tab, key) {
  if (!tab) return;
  tab.activePreviewKey = key || 'database_properties';
  if (tab.activePreviewKey === 'activity_log') {
    if (tab.id === activeTabId) renderPreviewPane(tab);
    return;
  }

  const insp = tab.inspection;
  const st = insp ? insp[tab.activePreviewKey] : null;
  if (!st || !st.found || !st.path) {
    tab.previewContent = st
      ? `File does not exist on disk.\nSearched path: ${st.expected_path}`
      : 'Select a Web project directory to inspect files.';
    if (tab.id === activeTabId) renderPreviewPane(tab);
    return;
  }

  try {
    const content = await invoke('read_text_file', { path: st.path });
    tab.previewContent = content;
  } catch (err) {
    tab.previewContent = `Failed to read file:\n${err}`;
  }
  if (tab.id === activeTabId) {
    renderPreviewPane(tab);
  }
}

function renderPreviewPane(tab) {
  const tabsBar = document.getElementById('preview-tabs-bar');
  const pathBar = document.getElementById('preview-file-path-bar');
  const contentEl = document.getElementById('code-viewer-content');
  const openActiveBtn = document.getElementById('btn-open-active-file');

  const key = (tab && tab.activePreviewKey) || 'database_properties';
  if (tabsBar) {
    tabsBar.querySelectorAll('.preview-tab').forEach((btn) => {
      btn.classList.toggle('active', btn.dataset.key === key);
    });
  }

  if (key === 'activity_log') {
    if (pathBar) pathBar.textContent = 'Web Helper - Auto Config Activity Log';
    if (openActiveBtn) {
      openActiveBtn.disabled = true;
      openActiveBtn.dataset.filePath = '';
    }
    if (contentEl) {
      contentEl.textContent =
        tab && tab.activityLogs && tab.activityLogs.length > 0
          ? tab.activityLogs.join('\n')
          : 'No activity logged yet.';
    }
    return;
  }

  const insp = tab && tab.inspection;
  const st = insp ? insp[key] : null;
  if (pathBar) {
    pathBar.textContent = st ? st.path || `${st.expected_path} [Missing]` : 'No project selected.';
  }
  if (openActiveBtn) {
    openActiveBtn.disabled = !(st && st.found && st.path);
    openActiveBtn.dataset.filePath = (st && st.path) || '';
  }
  if (contentEl) {
    contentEl.textContent =
      (tab && tab.previewContent) ||
      'Select a Web project directory above to inspect configuration files.';
  }
}

function syncUIToActiveTab() {
  const tab = getActiveTab();
  if (!tab) return;

  const inputPath = document.getElementById('project-path-input');
  if (inputPath) inputPath.value = tab.projectPath || '';
  updateHistoryDropdown(historyListCache, tab.projectPath);
  renderFilePathRows(tab);
  renderAutoConfigInputs(tab);
  renderPreviewPane(tab);
  renderFooterUI(tab);

  const hasValid = !!(tab.inspection && tab.inspection.is_valid_directory);
  const autoBtn = document.getElementById('btn-auto-config');
  const rescanBtn = document.getElementById('btn-rescan-project');
  const openDirBtn = document.getElementById('btn-open-project-dir');
  if (autoBtn) autoBtn.disabled = !hasValid;
  if (rescanBtn) rescanBtn.disabled = !tab.projectPath;
  if (openDirBtn) openDirBtn.disabled = !hasValid;

  const overallBadge = document.getElementById('badge-overall-status');
  if (!hasValid) {
    setStatusBadge(overallBadge, 'READY', 'badge-gray');
  } else {
    const i = tab.inspection;
    const anyFix =
      i.database_properties.needs_fix ||
      i.ssoclient_properties.needs_fix ||
      i.stcliblog4j_properties.needs_fix ||
      i.web_xml.needs_fix ||
      i.propertie_location.needs_fix ||
      i.classpath_file.needs_fix;
    setStatusBadge(overallBadge, anyFix ? 'NEEDS FIX' : 'ALL OK', anyFix ? 'badge-yellow' : 'badge-green');
  }
}

async function autoTestDatabaseForTab(tab) {
  if (!tab || !tab.projectPath || !tab.dbInfo || !tab.dbInfo.found) {
    if (tab) {
      tab.dbConnStatus = 'idle';
      tab.dbConnMessage = '';
      if (tab.id === activeTabId) renderFooterUI(tab);
    }
    return null;
  }

  const seq = (tab.dbConnSeq || 0) + 1;
  tab.dbConnSeq = seq;
  tab.dbConnStatus = 'testing';
  tab.dbConnMessage = 'Testing database connection...';
  if (tab.id === activeTabId) renderFooterUI(tab);

  try {
    const res = await invoke('test_database_connection', { projectPath: tab.projectPath });
    if (tab.dbConnSeq !== seq) return null;
    tab.dbConnStatus = res && res.success ? 'ok' : 'failed';
    tab.dbConnMessage = (res && res.message) || '';
    tab.dbConnDurationMs = res && typeof res.duration_ms === 'number' ? res.duration_ms : null;
    appendTabLog(
      tab,
      `DB Auto-Test: ${tab.dbConnStatus.toUpperCase()} (${tab.dbConnMessage})`
    );
    if (tab.id === activeTabId) renderFooterUI(tab);
    return res;
  } catch (err) {
    if (tab.dbConnSeq !== seq) return null;
    tab.dbConnStatus = 'failed';
    tab.dbConnMessage = String(err);
    if (tab.id === activeTabId) renderFooterUI(tab);
    return null;
  }
}

async function inspectWebProjectForTab(tab, rawPath) {
  if (!tab || !rawPath) return;
  const seq = (tab.requestSeq || 0) + 1;
  tab.requestSeq = seq;
  tab.projectPath = rawPath;
  tab.projectPathKey = normalizeProjectKeyLocal(rawPath);
  tab.footerStatus = 'Inspecting...';
  renderTabsBar();
  if (tab.id === activeTabId) renderFooterUI(tab);

  try {
    const [inspection, dbInfo] = await Promise.all([
      invoke('inspect_web_project', { projectPath: rawPath }),
      invoke('inspect_database_config', { projectPath: rawPath }).catch(() => null),
    ]);
    if (tab.requestSeq !== seq) return;

    tab.inspection = inspection;
    if (inspection && inspection.project_path) {
      tab.projectPath = inspection.project_path;
      tab.projectPathKey = normalizeProjectKeyLocal(inspection.project_path);
    }
    tab.dbInfo = dbInfo;
    tab.dbConnStatus = 'idle';
    tab.dbConnMessage = '';
    tab.footerStatus = inspection && inspection.is_valid_directory ? 'Ready' : 'Invalid Directory';
    appendTabLog(tab, `Inspected project: ${tab.projectPath}`);

    renderTabsBar();
    if (tab.id === activeTabId) {
      syncUIToActiveTab();
      await loadPreviewFileForTab(tab, tab.activePreviewKey);
    }
    if (dbInfo && dbInfo.found) {
      void autoTestDatabaseForTab(tab);
    }
  } catch (err) {
    tab.footerStatus = 'Error';
    appendTabLog(tab, `Inspection failed: ${err}`);
    if (tab.id === activeTabId) {
      syncUIToActiveTab();
      showAlert('Inspection Error', escapeHtml(String(err)), '[X]');
    }
  }
}

async function openOrSwitchProject(rawPath) {
  const trimmed = String(rawPath || '').trim().replace(/^["']+|["']+$/g, '');
  if (!trimmed) {
    showAlert('Notice', 'Please select or enter a Web project directory path.', '[!]');
    return null;
  }

  let displayPath = trimmed;
  let key = normalizeProjectKeyLocal(trimmed);
  try {
    const norm = await invoke('normalize_project_path', { path: trimmed });
    if (norm && norm.display_path) displayPath = norm.display_path;
    if (norm && norm.key) key = norm.key;
  } catch (_) {}

  const existing = projectTabs.find((t) => (t.projectPathKey || normalizeProjectKeyLocal(t.projectPath)) === key);
  let targetTab = existing;
  if (!targetTab) {
    const current = getActiveTab();
    if (current && !current.projectPath) {
      targetTab = current;
    } else {
      targetTab = createTabState(displayPath);
      projectTabs.push(targetTab);
    }
  }

  targetTab.projectPath = displayPath;
  targetTab.projectPathKey = key;
  activeTabId = targetTab.id;

  try {
    const updated = await invoke('add_project_history', { path: displayPath });
    historyListCache = updated.history || [];
  } catch (_) {}

  renderTabsBar();
  syncUIToActiveTab();
  await inspectWebProjectForTab(targetTab, displayPath);
  await persistTabsState();
  return targetTab;
}

function addNewEmptyTab() {
  const newTab = createTabState('');
  projectTabs.push(newTab);
  activeTabId = newTab.id;
  renderTabsBar();
  syncUIToActiveTab();
  void persistTabsState();
}

function closeTab(tabId) {
  if (projectTabs.length <= 1) return;
  const idx = projectTabs.findIndex((t) => t.id === tabId);
  if (idx < 0) return;
  projectTabs.splice(idx, 1);
  if (activeTabId === tabId) {
    const nextIdx = Math.min(idx, projectTabs.length - 1);
    activeTabId = projectTabs[nextIdx].id;
  }
  renderTabsBar();
  syncUIToActiveTab();
  void persistTabsState();
}

function switchToTab(tabId) {
  if (!getTabById(tabId) || activeTabId === tabId) return;
  activeTabId = tabId;
  renderTabsBar();
  syncUIToActiveTab();
  const tab = getActiveTab();
  if (tab && tab.projectPath && !tab.inspection) {
    void inspectWebProjectForTab(tab, tab.projectPath);
  }
  void persistTabsState();
}

async function applyAutoConfigForActiveTab() {
  const tab = getActiveTab();
  if (!tab || !tab.projectPath) {
    showAlert('Auto Config', 'Please select a Web project directory first.', '[!]');
    return;
  }

  const btn = document.getElementById('btn-auto-config');
  try {
    if (btn) {
      btn.disabled = true;
      btn.textContent = 'Applying...';
    }
    const req = {
      project_path: tab.projectPath,
      db_host: (document.getElementById('input-db-host')?.value || '').trim() || null,
      db_name: (document.getElementById('input-db-name')?.value || '').trim() || null,
      db_user: (document.getElementById('input-db-user')?.value || '').trim() || null,
      db_password: (document.getElementById('input-db-password')?.value || '').trim() || null,
      portal_context_path: (document.getElementById('input-sso-context')?.value || '').trim() || null,
      portal_domain: (document.getElementById('input-sso-domain')?.value || '').trim() || null,
      tomcat_root: (document.getElementById('input-tomcat-root')?.value || '').trim() || null,
      tomcat_runtime_name: (document.getElementById('input-tomcat-runtime')?.value || '').trim() || null,
      property_dir: (document.getElementById('input-property-dir')?.value || '').trim() || null,
    };

    const res = await invoke('run_web_auto_config', { req });
    tab.inspection = res.inspection;
    tab.footerStatus = `Auto Config Complete (${formatCurrentTime()})`;
    appendTabLog(tab, res.message || 'Auto Config complete.');

    const dbInfo = await invoke('inspect_database_config', { projectPath: tab.projectPath }).catch(() => null);
    tab.dbInfo = dbInfo;

    syncUIToActiveTab();
    await loadPreviewFileForTab(tab, tab.activePreviewKey);
    if (dbInfo && dbInfo.found) {
      void autoTestDatabaseForTab(tab);
    }

    showAlert(
      'Web Auto Config Complete',
      escapeHtml(res.message || 'Done.').replace(/\n/g, '<br>'),
      '[OK]'
    );
  } catch (err) {
    appendTabLog(tab, `Auto Config Error: ${err}`);
    showAlert('Auto Config Error', escapeHtml(String(err)), '[X]');
  } finally {
    if (btn) {
      btn.disabled = !(tab && tab.inspection && tab.inspection.is_valid_directory);
      btn.textContent = 'Auto Config';
    }
  }
}

function renderDatabaseModal(info, tab) {
  const statusEl = document.getElementById('modal-db-status');
  const driverEl = document.getElementById('modal-db-driver');
  const serverEl = document.getElementById('modal-db-server');
  const nameEl = document.getElementById('modal-db-name');
  const userEl = document.getElementById('modal-db-user');
  const pwdEl = document.getElementById('modal-db-password');
  const toggleBtn = document.getElementById('modal-btn-toggle-db-pwd');
  const urlEl = document.getElementById('modal-db-url');
  const propEl = document.getElementById('modal-db-prop-file');
  const testBtn = document.getElementById('modal-btn-test-db');
  const openBtn = document.getElementById('modal-btn-open-db-prop');
  const resultEl = document.getElementById('modal-db-test-result');

  const hasConfig = !!(info && info.found);
  if (statusEl) {
    statusEl.innerHTML = hasConfig
      ? `<span class="badge badge-green">CONFIGURED (${escapeHtml(info.db_type || 'DB')})</span>`
      : '<span class="badge badge-yellow">NOT FOUND</span>';
  }
  if (driverEl) driverEl.textContent = (info && info.driver) || (info && info.db_type) || '-';
  if (serverEl) serverEl.textContent = (info && info.effective_server) || '-';
  if (nameEl) nameEl.textContent = (info && info.database) || '-';
  if (userEl) userEl.textContent = (info && info.user) || '-';

  const pwd = info && info.password;
  if (pwdEl) {
    if (!pwd) {
      pwdEl.textContent = '-';
      if (toggleBtn) toggleBtn.style.display = 'none';
    } else {
      pwdEl.textContent = dbPasswordVisible ? pwd : '*'.repeat(Math.min(Math.max(pwd.length, 6), 12));
      if (toggleBtn) {
        toggleBtn.style.display = 'inline-block';
        toggleBtn.textContent = dbPasswordVisible ? 'Hide' : 'Show';
      }
    }
  }

  if (urlEl) urlEl.textContent = (info && info.jdbc_url) || '-';
  const searchedDb = (tab && tab.inspection && tab.inspection.database_properties.expected_path) || '';
  if (propEl) {
    propEl.textContent = (info && info.properties_file) || (searchedDb ? `${searchedDb} [Missing]` : '-');
  }
  if (testBtn) testBtn.disabled = !(tab && tab.projectPath && hasConfig);
  if (openBtn) openBtn.disabled = !(info && info.properties_file);

  if (resultEl) {
    if (tab && (tab.dbConnStatus === 'ok' || tab.dbConnStatus === 'failed')) {
      const badge =
        tab.dbConnStatus === 'ok'
          ? '<span class="badge badge-green">CONNECTED</span>'
          : '<span class="badge badge-red">FAILED</span>';
      resultEl.style.display = 'block';
      resultEl.innerHTML = `${badge} ${escapeHtml(tab.dbConnMessage || '')}`;
    } else {
      resultEl.style.display = 'none';
    }
  }
}

window.addEventListener('DOMContentLoaded', async () => {
  const initialTab = createTabState('');
  projectTabs = [initialTab];
  activeTabId = initialTab.id;
  renderTabsBar();

  document.getElementById('btn-add-tab').addEventListener('click', addNewEmptyTab);
  document.getElementById('btn-ok-alert').addEventListener('click', closeAlert);
  document.getElementById('btn-close-alert').addEventListener('click', closeAlert);

  document.getElementById('btn-browse-folder').addEventListener('click', async () => {
    const folder = await invoke('pick_folder');
    if (folder) await openOrSwitchProject(folder);
  });

  const pathInput = document.getElementById('project-path-input');
  pathInput.addEventListener('keydown', async (e) => {
    if (e.key === 'Enter') {
      await openOrSwitchProject(pathInput.value);
    }
  });
  pathInput.addEventListener('change', async () => {
    if (pathInput.value.trim()) {
      await openOrSwitchProject(pathInput.value);
    }
  });

  const histTrigger = document.getElementById('btn-history-dropdown');
  const histMenu = document.getElementById('history-dropdown-menu');
  histTrigger.addEventListener('click', (e) => {
    e.stopPropagation();
    histMenu.style.display = histMenu.style.display === 'none' ? 'block' : 'none';
  });
  document.addEventListener('click', () => {
    if (histMenu) histMenu.style.display = 'none';
  });

  ['db', 'sso', 'log4j', 'webxml', 'proploc', 'classpath'].forEach((k) => {
    const btn = document.getElementById(`btn-open-${k}`);
    if (btn) {
      btn.addEventListener('click', async () => {
        if (btn.dataset.filePath) {
          await invoke('open_file_in_text_editor', { path: btn.dataset.filePath });
        }
      });
    }
  });

  document.getElementById('btn-auto-config').addEventListener('click', applyAutoConfigForActiveTab);
  document.getElementById('btn-rescan-project').addEventListener('click', async () => {
    const tab = getActiveTab();
    if (tab && tab.projectPath) await inspectWebProjectForTab(tab, tab.projectPath);
  });
  document.getElementById('btn-open-project-dir').addEventListener('click', async () => {
    const tab = getActiveTab();
    if (tab && tab.projectPath) await invoke('open_path_in_explorer', { path: tab.projectPath });
  });

  document.getElementById('btn-reset-defaults').addEventListener('click', () => {
    const tab = getActiveTab();
    document.getElementById('input-db-host').value = '10.51.162.54\\YSZY_UT';
    document.getElementById('input-db-name').value = 'UT_013';
    document.getElementById('input-db-user').value = 'UT_013';
    document.getElementById('input-db-password').value = 'UT_013';
    document.getElementById('input-sso-domain').value = 'http://localhost:8080';
    if (tab && tab.inspection) {
      document.getElementById('input-sso-context').value = `/${tab.inspection.project_name}`;
    }
  });

  const pickTomcatFolder = async () => {
    const folder = await invoke('pick_folder');
    if (!folder) return;
    const clean = String(folder).trim().replace(/\\/g, '/').replace(/\/+$/, '');
    document.getElementById('input-tomcat-root').value = clean;
    const m = clean.toLowerCase().match(/tomcat[^\d]*(\d+)(?:\.(\d+))?/);
    if (m) {
      document.getElementById('input-tomcat-runtime').value = `Apache Tomcat v${m[1]}.${m[2] || '0'}`;
    }
    const tab = getActiveTab();
    if (tab && tab.inspection) {
      tab.inspection.detected_tomcat_path = clean;
    }
    renderFooterUI(tab);
  };
  document.getElementById('btn-browse-tomcat').addEventListener('click', pickTomcatFolder);
  document.getElementById('footer-tomcat-btn').addEventListener('click', pickTomcatFolder);

  document.getElementById('preview-tabs-bar').addEventListener('click', async (e) => {
    const btn = e.target.closest ? e.target.closest('.preview-tab') : e.target;
    if (!btn || !btn.dataset || !btn.dataset.key) return;
    const tab = getActiveTab();
    if (tab) await loadPreviewFileForTab(tab, btn.dataset.key);
  });

  document.getElementById('btn-toggle-theme').addEventListener('click', () => {
    darkTheme = !darkTheme;
    document.getElementById('code-viewer-container').classList.toggle('theme-dark', darkTheme);
    document.getElementById('btn-toggle-theme').textContent = darkTheme ? 'Light' : 'Dark';
  });

  document.getElementById('btn-open-active-file').addEventListener('click', async () => {
    const btn = document.getElementById('btn-open-active-file');
    if (btn && btn.dataset.filePath) {
      await invoke('open_file_in_text_editor', { path: btn.dataset.filePath });
    }
  });

  // Database Modal
  const closeDbModal = () => {
    document.getElementById('modal-db').style.display = 'none';
  };
  document.getElementById('footer-db-btn').addEventListener('click', async () => {
    const tab = getActiveTab();
    dbPasswordVisible = false;
    if (tab && tab.projectPath) {
      tab.dbInfo = await invoke('inspect_database_config', { projectPath: tab.projectPath }).catch(() => tab.dbInfo);
    }
    renderDatabaseModal(tab ? tab.dbInfo : null, tab);
    document.getElementById('modal-db').style.display = 'flex';
  });
  document.getElementById('btn-close-modal-db').addEventListener('click', closeDbModal);
  document.getElementById('modal-btn-close-db').addEventListener('click', closeDbModal);
  document.getElementById('modal-btn-toggle-db-pwd').addEventListener('click', () => {
    dbPasswordVisible = !dbPasswordVisible;
    const tab = getActiveTab();
    renderDatabaseModal(tab ? tab.dbInfo : null, tab);
  });
  document.getElementById('modal-btn-open-db-prop').addEventListener('click', async () => {
    const tab = getActiveTab();
    if (tab && tab.dbInfo && tab.dbInfo.properties_file) {
      await invoke('open_file_in_text_editor', { path: tab.dbInfo.properties_file });
    }
  });
  document.getElementById('modal-btn-test-db').addEventListener('click', async () => {
    const tab = getActiveTab();
    if (!tab || !tab.projectPath) return;
    const btn = document.getElementById('modal-btn-test-db');
    btn.disabled = true;
    btn.textContent = 'Testing...';
    await autoTestDatabaseForTab(tab);
    renderDatabaseModal(tab.dbInfo, tab);
    btn.disabled = false;
    btn.textContent = 'Test Connection';
  });

  // Load persisted history & tabs
  try {
    const settings = await invoke('get_settings');
    historyListCache = (settings && settings.history) || [];
    const savedTabs = (settings && settings.open_tabs) || [];
    if (savedTabs.length > 0) {
      projectTabs = savedTabs.map((p) => createTabState(p));
      const idx = Math.min(settings.active_tab_index || 0, projectTabs.length - 1);
      activeTabId = projectTabs[idx].id;
      renderTabsBar();
      syncUIToActiveTab();
      await inspectWebProjectForTab(projectTabs[idx], projectTabs[idx].projectPath);
    } else if (settings && settings.last_project) {
      await openOrSwitchProject(settings.last_project);
    } else {
      syncUIToActiveTab();
    }
  } catch (err) {
    console.error('Failed to load initial settings:', err);
    syncUIToActiveTab();
  }
});
