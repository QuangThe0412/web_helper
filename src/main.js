import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

let projectTabs = [];
let activeTabId = null;
let tabCounter = 0;
let historyListCache = [];
let darkTheme = false;
let dbPasswordVisible = false;
let tomcatPasswordVisible = false;
let globalJavaInfo = null;
let lastTomcatInspection = null;
let lastPublicIpPreview = null;
let cmdPanelVisible = false;
let tomcatRunningState = { running: false, pid: null, url: null, tomcat_path: null };
let cmdLogLines = [];
const MAX_CMD_LINES_UI = 1500;
let cmdRenderScheduled = false;
let cmdForceScrollBottom = false;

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
    javaInfo: globalJavaInfo,
    dbConnStatus: 'idle',
    dbConnMessage: '',
    dbConnDurationMs: null,
    dbConnSeq: 0,
    activePreviewKey: 'database_properties',
    previewContent: '',
    previewFilePath: '',
    previewOriginalContent: '',
    previewDraftContent: '',
    previewEditable: false,
    previewDirty: false,
    previewTruncatedInfo: '',
    activityLogs: [],
    footerStatus: 'Ready',
    runMode: 'dev',
    antScan: null,
    selectedTarget: '',
    isBuilding: false,
    buildStatus: 'READY',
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
      closeBtn.innerHTML =
        '<svg width="9" height="9" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><line x1="2.5" y1="2.5" x2="9.5" y2="9.5"></line><line x1="9.5" y1="2.5" x2="2.5" y2="9.5"></line></svg>';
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

function getFileBadgeClass(st) {
  if (!st || !st.found) return 'badge-red';
  return st.needs_fix ? 'badge-yellow' : 'badge-green';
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
  const log4jNote = document.getElementById('log4j-detail-note');
  const webxmlPropDir = document.getElementById('input-webxml-property-dir');
  const proplocPath = document.getElementById('input-proploc-path');
  const tomcatRoot = document.getElementById('input-tomcat-root');
  const tomcatRuntime = document.getElementById('input-tomcat-runtime');
  const webLibsNote = document.getElementById('web-libs-note');
  const libBadge = document.getElementById('web-lib-summary-badge');

  if (!insp || !insp.is_valid_directory) {
    if (logDir) logDir.value = '';
    if (log4jNote) log4jNote.textContent = 'Select a valid Web project directory.';
    if (webxmlPropDir) webxmlPropDir.value = '';
    if (proplocPath) proplocPath.value = '';
    if (webLibsNote) webLibsNote.textContent = 'Select a valid Web project directory.';
    setStatusBadge(libBadge, 'WEB-INF/lib: 0 JARs', 'badge-gray');
    setStatusBadge(document.getElementById('cfg-status-db'), 'N/A', 'badge-gray');
    setStatusBadge(document.getElementById('cfg-status-sso'), 'N/A', 'badge-gray');
    setStatusBadge(document.getElementById('cfg-status-log4j'), 'N/A', 'badge-gray');
    setStatusBadge(document.getElementById('cfg-status-webxml'), 'N/A', 'badge-gray');
    setStatusBadge(document.getElementById('cfg-status-proploc'), 'N/A', 'badge-gray');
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
  if (log4jNote) {
    log4jNote.textContent = insp.stcliblog4j_properties.detail || '-';
    log4jNote.title = insp.stcliblog4j_properties.detail || '';
  }
  if (webxmlPropDir) webxmlPropDir.value = insp.expected_properties_dir || '';
  if (proplocPath) {
    proplocPath.value = (insp.expected_properties_dir || '').replace(/\//g, '\\');
  }
  if (tomcatRoot && insp.detected_tomcat_path) {
    tomcatRoot.value = insp.detected_tomcat_path;
  }
  if (tomcatRuntime) {
    tomcatRuntime.value = insp.derived_tomcat_runtime || 'Apache Tomcat v11.0';
  }

  const jarCount = insp.web_lib_jar_count || 0;
  const missingList = insp.missing_lib_jars || [];
  if (webLibsNote) {
    if (jarCount === 0) {
      webLibsNote.textContent = 'No JARs in WEB-INF/lib';
    } else if (insp.has_web_app_container) {
      webLibsNote.textContent = `${jarCount} JAR(s) (Web App Libraries container active)`;
    } else if (missingList.length === 0) {
      webLibsNote.textContent = `${jarCount} JAR(s) (all in .classpath)`;
    } else {
      webLibsNote.textContent = `${jarCount} JAR(s) (${missingList.length} not in explicit kind="lib")`;
    }
    webLibsNote.title =
      missingList.length > 0
        ? `Not explicitly listed as kind="lib":\n${missingList.join('\n')}`
        : webLibsNote.textContent;
  }
  if (libBadge) {
    setStatusBadge(
      libBadge,
      `WEB-INF/lib: ${jarCount} JARs`,
      insp.has_web_app_container || missingList.length === 0 ? 'badge-green' : 'badge-gray'
    );
  }

  const dbSt = insp.database_properties;
  setStatusBadge(document.getElementById('cfg-status-db'), dbSt.status, getFileBadgeClass(dbSt));

  const ssoSt = insp.ssoclient_properties;
  setStatusBadge(document.getElementById('cfg-status-sso'), ssoSt.status, getFileBadgeClass(ssoSt));

  const log4jSt = insp.stcliblog4j_properties;
  setStatusBadge(document.getElementById('cfg-status-log4j'), log4jSt.status, getFileBadgeClass(log4jSt));

  const webxmlSt = insp.web_xml;
  setStatusBadge(document.getElementById('cfg-status-webxml'), webxmlSt.status, getFileBadgeClass(webxmlSt));

  const proplocSt = insp.propertie_location;
  setStatusBadge(document.getElementById('cfg-status-proploc'), proplocSt.status, getFileBadgeClass(proplocSt));

  const cpSt = insp.classpath_file;
  setStatusBadge(document.getElementById('cfg-status-classpath'), cpSt.status, getFileBadgeClass(cpSt));
}

function setFooterPillState(el, state) {
  if (!el) return;
  el.classList.remove('footer-state-ok', 'footer-state-warn', 'footer-state-err');
  if (state) {
    el.classList.add(`footer-state-${state}`);
  }
}

function renderFooterUI(tab) {
  const javaBtn = document.getElementById('footer-java-btn');
  const javaVal = document.getElementById('footer-java-val');
  const tomcatBtn = document.getElementById('footer-tomcat-btn');
  const tomcatVal = document.getElementById('footer-tomcat-val');
  const dbVal = document.getElementById('footer-db-val');
  const dbBtn = document.getElementById('footer-db-btn');
  const statusEl = document.getElementById('footer-status-text');

  const javaInfo = (tab && tab.javaInfo) || globalJavaInfo;
  if (javaVal) {
    if (!javaInfo) {
      javaVal.textContent = 'Detecting...';
      setFooterPillState(javaBtn, 'warn');
      if (javaBtn) javaBtn.title = 'Click to inspect Java / JDK environment';
    } else if (!javaInfo.found) {
      javaVal.textContent = 'Not found';
      setFooterPillState(javaBtn, 'err');
      if (javaBtn) javaBtn.title = 'Java not found in PATH, JAVA_HOME, or standard JDK folders';
    } else {
      javaVal.textContent = javaInfo.summary_label || javaInfo.path_version || 'Detected';
      setFooterPillState(javaBtn, 'ok');
      if (javaBtn) {
        javaBtn.title = [
          `Active java: ${javaInfo.path_version || 'N/A'}`,
          `java.exe: ${javaInfo.java_exe || 'N/A'}`,
          `JAVA_HOME: ${javaInfo.java_home || 'N/A'}`,
          `JAVA_HOME Ver: ${javaInfo.java_home_version || 'N/A'}`,
          `.classpath JRE: ${javaInfo.classpath_jre || 'N/A'}`,
        ].join('\n');
      }
    }
  }

  const insp = tab && tab.inspection;
  const tcPath =
    (insp && insp.detected_tomcat_path) ||
    (document.getElementById('input-tomcat-root') &&
      document.getElementById('input-tomcat-root').value.trim()) ||
    '';
  if (tomcatVal) {
    if (!tcPath) {
      tomcatVal.textContent = 'Not found';
      setFooterPillState(tomcatBtn, 'err');
      if (tomcatBtn) tomcatBtn.title = 'Apache Tomcat not found ? click to select folder';
    } else {
      tomcatVal.textContent = tcPath;
      setFooterPillState(tomcatBtn, 'ok');
      if (tomcatBtn) tomcatBtn.title = tcPath;
    }
  }

  const dbInfo = tab && tab.dbInfo;
  if (dbVal) {
    const hasValidProject = !!(tab && tab.projectPath && insp && insp.is_valid_directory);
    if (!hasValidProject) {
      dbVal.textContent = 'N/A';
      setFooterPillState(dbBtn, 'err');
      if (dbBtn) {
        dbBtn.title = 'No valid Web project opened ? cannot test Database connection';
      }
    } else if (!dbInfo || !dbInfo.found || !dbInfo.effective_server) {
      dbVal.textContent =
        dbInfo && dbInfo.summary_label && dbInfo.summary_label !== 'N/A'
          ? dbInfo.summary_label
          : 'Not found';
      setFooterPillState(dbBtn, 'err');
      if (dbBtn) {
        dbBtn.title =
          (dbInfo && dbInfo.warning_message) ||
          tab.dbConnMessage ||
          'Database configuration missing or incomplete ? cannot test connection';
      }
    } else {
      const st = (tab && tab.dbConnStatus) || 'idle';
      if (st === 'ok') {
        dbVal.textContent = dbInfo.summary_label || 'Connected';
        setFooterPillState(dbBtn, 'ok');
      } else if (st === 'testing') {
        dbVal.textContent = `${dbInfo.summary_label || 'Testing'} (...)`;
        setFooterPillState(dbBtn, 'warn');
      } else {
        dbVal.textContent = dbInfo.summary_label || 'Failed';
        setFooterPillState(dbBtn, 'err');
      }
      if (dbBtn) {
        dbBtn.title = [
          `Server: ${dbInfo.effective_server || '-'}`,
          `Database: ${dbInfo.database || '-'}`,
          `User: ${dbInfo.user || '-'}`,
          `Connection: ${st.toUpperCase()}${tab.dbConnMessage ? ` - ${tab.dbConnMessage}` : ''}`,
        ].join('\n');
      }
    }
  }

  if (statusEl) {
    statusEl.textContent = (tab && tab.footerStatus) || 'Ready';
  }
}

async function loadPreviewFileForTab(tab, key) {
  if (!tab) return;
  tab.activePreviewKey = key || 'database_properties';
  tab.previewDirty = false;
  tab.previewTruncatedInfo = '';

  if (tab.activePreviewKey === 'activity_log') {
    tab.previewFilePath = '';
    tab.previewEditable = false;
    tab.previewOriginalContent = '';
    tab.previewDraftContent = '';
    if (tab.id === activeTabId) renderPreviewPane(tab);
    return;
  }

  const insp = tab.inspection;
  const st = insp ? insp[tab.activePreviewKey] : null;
  if (!st || !st.found || !st.path) {
    tab.previewFilePath = '';
    tab.previewEditable = false;
    tab.previewOriginalContent = st
      ? `File does not exist on disk.\nSearched path: ${st.expected_path}`
      : 'Select a Web project directory to inspect files.';
    tab.previewDraftContent = tab.previewOriginalContent;
    tab.previewContent = tab.previewOriginalContent;
    if (tab.id === activeTabId) renderPreviewPane(tab);
    return;
  }

  tab.previewFilePath = st.path;

  if (tab.activePreviewKey === 'stclib_app_log') {
    try {
      const logRes = await invoke('read_log_file', { path: st.path });
      const text = (logRes && logRes.content) || '';
      tab.previewOriginalContent = text;
      tab.previewDraftContent = text;
      tab.previewContent = text;
      tab.previewEditable = !(logRes && logRes.truncated);
      if (logRes && logRes.truncated) {
        const mb = (logRes.total_bytes / (1024 * 1024)).toFixed(2);
        tab.previewTruncatedInfo = ` [Tail 1 MB of ${mb} MB - Read Only]`;
      }
    } catch (err) {
      tab.previewEditable = false;
      tab.previewOriginalContent = `Failed to read log file:\n${err}`;
      tab.previewDraftContent = tab.previewOriginalContent;
      tab.previewContent = tab.previewOriginalContent;
    }
    if (tab.id === activeTabId) renderPreviewPane(tab, { scrollToBottom: true });
    return;
  }

  try {
    const content = await invoke('read_text_file', { path: st.path });
    tab.previewOriginalContent = content;
    tab.previewDraftContent = content;
    tab.previewContent = content;
    tab.previewEditable = true;
  } catch (err) {
    tab.previewEditable = false;
    tab.previewOriginalContent = `Failed to read file:\n${err}`;
    tab.previewDraftContent = tab.previewOriginalContent;
    tab.previewContent = tab.previewOriginalContent;
  }
  if (tab.id === activeTabId) {
    renderPreviewPane(tab);
  }
}

function updateSaveReloadButtonsState(tab) {
  const titleEl = document.getElementById('preview-pane-title');
  const saveBtn = document.getElementById('btn-save-active-file');
  const openLogBtn = document.getElementById('btn-open-stc-applog');
  const reloadBtn = document.getElementById('btn-reload-active-file');
  const key = (tab && tab.activePreviewKey) || 'database_properties';
  const canReload = !!(tab && key !== 'activity_log' && tab.previewFilePath);
  const canSave = !!(tab && tab.previewEditable && tab.previewFilePath && tab.previewDirty);
  const insp = tab && tab.inspection;
  const logSt = insp ? insp.stclib_app_log : null;

  if (titleEl) {
    titleEl.textContent = tab && tab.previewDirty ? 'File Preview *' : 'File Preview';
  }
  if (saveBtn) {
    saveBtn.disabled = !canSave;
    saveBtn.classList.toggle('btn-dirty', !!(tab && tab.previewDirty && tab.previewEditable));
  }
  if (openLogBtn) {
    openLogBtn.disabled = !(insp && insp.is_valid_directory);
    openLogBtn.classList.toggle('btn-active-log', key === 'stclib_app_log');
    if (logSt && logSt.found && logSt.path) {
      openLogBtn.title = `Open stclibApp.log (${logSt.path})`;
    } else if (logSt && logSt.expected_path) {
      openLogBtn.title = `stclibApp.log [Missing]: ${logSt.expected_path}`;
    } else {
      openLogBtn.title = 'Open stclibApp.log (resolved from stcliblog4j.properties)';
    }
  }
  if (reloadBtn) {
    reloadBtn.disabled = !canReload;
  }
}

function renderPreviewPane(tab, options = {}) {
  const pathBar = document.getElementById('preview-file-path-bar');
  const editorEl = document.getElementById('code-editor-textarea');
  const openActiveBtn = document.getElementById('btn-open-active-file');

  const key = (tab && tab.activePreviewKey) || 'database_properties';

  document.querySelectorAll('#left-config-pane .cfg-section[data-preview-key]').forEach((sec) => {
    sec.classList.toggle('cfg-section-active', sec.dataset.previewKey === key);
  });

  if (key === 'activity_log') {
    if (pathBar) pathBar.textContent = 'Web Helper - Auto Config Activity Log';
    if (openActiveBtn) {
      openActiveBtn.disabled = true;
      openActiveBtn.dataset.filePath = '';
    }
    if (editorEl) {
      editorEl.readOnly = true;
      editorEl.value =
        tab && tab.activityLogs && tab.activityLogs.length > 0
          ? tab.activityLogs.join('\n')
          : 'No activity logged yet.';
      editorEl.scrollTop = editorEl.scrollHeight;
    }
    updateSaveReloadButtonsState(tab);
    return;
  }

  const insp = tab && tab.inspection;
  const st = insp ? insp[key] : null;
  if (pathBar) {
    pathBar.textContent = st
      ? `${st.path || `${st.expected_path} [Missing]`}${(tab && tab.previewTruncatedInfo) || ''}`
      : 'No project selected.';
  }
  if (openActiveBtn) {
    openActiveBtn.disabled = !(st && st.found && st.path);
    openActiveBtn.dataset.filePath = (st && st.path) || '';
  }
  if (editorEl) {
    editorEl.readOnly = !(tab && tab.previewEditable);
    const hasLoaded =
      tab && (tab.previewFilePath || tab.previewOriginalContent || tab.previewDirty);
    const val = hasLoaded
      ? tab.previewDraftContent
      : 'Select a Web project directory above to inspect and edit configuration files.';
    if (editorEl.value !== val) {
      editorEl.value = val;
    }
    if (options.scrollToBottom) {
      editorEl.scrollTop = editorEl.scrollHeight;
    }
  }
  updateSaveReloadButtonsState(tab);
}

async function switchPreviewKeyWithGuard(tab, key) {
  if (!tab || !key) return;
  if (tab.activePreviewKey === key && tab.previewFilePath) return;
  if (tab.previewDirty && tab.activePreviewKey !== key) {
    const ok = window.confirm(
      'You have unsaved edits in the current file. Discard changes and switch?'
    );
    if (!ok) return;
  }
  await loadPreviewFileForTab(tab, key);
}

async function saveActivePreviewFile() {
  const tab = getActiveTab();
  if (!tab || !tab.previewEditable || !tab.previewFilePath) return;

  const editorEl = document.getElementById('code-editor-textarea');
  const content = editorEl ? editorEl.value : tab.previewDraftContent;
  const saveBtn = document.getElementById('btn-save-active-file');

  try {
    if (saveBtn) {
      saveBtn.disabled = true;
      saveBtn.textContent = 'Saving...';
    }
    await invoke('save_text_file', { path: tab.previewFilePath, content });
    tab.previewOriginalContent = content;
    tab.previewDraftContent = content;
    tab.previewContent = content;
    tab.previewDirty = false;

    const leaf = getFolderLeafName(tab.previewFilePath);
    tab.footerStatus = `Saved ${leaf} (${formatCurrentTime()})`;
    appendTabLog(tab, `Saved file directly: ${tab.previewFilePath}`);

    const savedKey = tab.activePreviewKey;
    if (tab.projectPath) {
      const [inspection, dbInfo] = await Promise.all([
        invoke('inspect_web_project', { projectPath: tab.projectPath }),
        invoke('inspect_database_config', { projectPath: tab.projectPath }).catch(() => null),
      ]);
      tab.inspection = inspection;
      tab.dbInfo = dbInfo;
      syncUIToActiveTab();
      if (savedKey === 'database_properties') {
        if (dbInfo && dbInfo.found && dbInfo.effective_server) {
          void autoTestDatabaseForTab(tab);
        } else {
          tab.dbConnStatus = 'failed';
          tab.dbConnMessage =
            (dbInfo && dbInfo.warning_message) ||
            'database.properties incomplete ? cannot test DB connection.';
          renderFooterUI(tab);
        }
      } else if (savedKey === 'classpath_file') {
        void detectJavaForTab(tab);
      }
    } else {
      updateSaveReloadButtonsState(tab);
      renderFooterUI(tab);
    }
  } catch (err) {
    appendTabLog(tab, `Save Error: ${err}`);
    showAlert('Save File Error', escapeHtml(String(err)), '[X]');
  } finally {
    if (saveBtn) {
      saveBtn.textContent = 'Save';
    }
    updateSaveReloadButtonsState(tab);
  }
}

async function reloadActivePreviewFile() {
  const tab = getActiveTab();
  if (!tab || !tab.activePreviewKey || tab.activePreviewKey === 'activity_log') return;
  if (tab.previewDirty) {
    const ok = window.confirm('Discard unsaved edits and reload from disk?');
    if (!ok) return;
  }
  await loadPreviewFileForTab(tab, tab.activePreviewKey);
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

  syncProductionModeUI(tab);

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

async function detectJavaForTab(tab) {
  try {
    const info = await invoke('detect_java_env', {
      projectPath: (tab && tab.projectPath) || null,
    });
    globalJavaInfo = info;
    if (tab) tab.javaInfo = info;
  } catch (err) {
    console.error('detect_java_env error:', err);
    const fallback = {
      found: false,
      summary_label: 'Not found',
      raw_version_output: String(err),
    };
    globalJavaInfo = fallback;
    if (tab) tab.javaInfo = fallback;
  }
  if (!tab || tab.id === activeTabId) {
    renderFooterUI(tab || getActiveTab());
  }
}

async function autoTestDatabaseForTab(tab) {
  if (!tab || !tab.projectPath || !tab.dbInfo || !tab.dbInfo.found || !tab.dbInfo.effective_server) {
    if (tab) {
      tab.dbConnStatus = tab.projectPath && tab.inspection && tab.inspection.is_valid_directory ? 'failed' : 'idle';
      tab.dbConnMessage =
        (tab.dbInfo && tab.dbInfo.warning_message) ||
        (tab.dbConnStatus === 'failed'
          ? 'database.properties missing or incomplete ? cannot test DB connection.'
          : '');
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
    if (tab.runMode === 'prod' && inspection && inspection.is_valid_directory) {
      await inspectAntProjectForTab(tab);
    }
    if (tab.id === activeTabId) {
      syncUIToActiveTab();
      await loadPreviewFileForTab(tab, tab.activePreviewKey);
    }
    void detectJavaForTab(tab);
    if (inspection && inspection.is_valid_directory) {
      if (dbInfo && dbInfo.found && dbInfo.effective_server) {
        void autoTestDatabaseForTab(tab);
      } else {
        tab.dbConnStatus = 'failed';
        tab.dbConnMessage =
          (dbInfo && dbInfo.warning_message) ||
          'database.properties missing or incomplete ? cannot test DB connection.';
        if (tab.id === activeTabId) renderFooterUI(tab);
      }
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
  } catch (_) { }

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
  } catch (_) { }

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
      log_dir: (document.getElementById('input-log-dir')?.value || '').trim() || null,
      property_dir: (document.getElementById('input-webxml-property-dir')?.value || '').trim() || null,
      propertie_location_dir: (document.getElementById('input-proploc-path')?.value || '').trim() || null,
      sync_web_lib_jars: !!document.getElementById('chk-sync-web-libs')?.checked,
    };

    const res = await invoke('run_web_auto_config', { req });
    let combinedMsg = res.message || 'Auto Config complete.';
    if (tab.runMode === 'prod') {
      const antRes = await invoke('run_web_ant_auto_config', {
        projectPath: tab.projectPath,
        target: tab.selectedTarget || '',
        tomcatRoot: req.tomcat_root,
        contextPath: req.portal_context_path,
      }).catch((e) => ({ message: `Production Ant config warning: ${e}` }));
      if (antRes && antRes.message) {
        combinedMsg = `${combinedMsg}\n${antRes.message}`;
      }
      await inspectAntProjectForTab(tab);
    }
    tab.inspection = res.inspection;
    tab.footerStatus = `Auto Config Complete (${formatCurrentTime()})`;
    appendTabLog(tab, combinedMsg);

    const dbInfo = await invoke('inspect_database_config', { projectPath: tab.projectPath }).catch(() => null);
    tab.dbInfo = dbInfo;

    syncUIToActiveTab();
    await loadPreviewFileForTab(tab, tab.activePreviewKey);
    void detectJavaForTab(tab);
    if (dbInfo && dbInfo.found && dbInfo.effective_server) {
      void autoTestDatabaseForTab(tab);
    } else {
      tab.dbConnStatus = 'failed';
      tab.dbConnMessage =
        (dbInfo && dbInfo.warning_message) ||
        'database.properties missing or incomplete ? cannot test DB connection.';
      renderFooterUI(tab);
    }

    showAlert(
      'Web Auto Config Complete',
      escapeHtml(combinedMsg).replace(/\n/g, '<br>'),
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

function renderJavaModal(info) {
  const statusEl = document.getElementById('modal-java-status');
  const verEl = document.getElementById('modal-java-version');
  const exeEl = document.getElementById('modal-java-exe');
  const homeEl = document.getElementById('modal-java-home');
  const homeVerEl = document.getElementById('modal-java-home-ver');
  const cpJreEl = document.getElementById('modal-java-cp-jre');
  const rawEl = document.getElementById('modal-java-raw');

  if (statusEl) {
    statusEl.innerHTML =
      info && info.found
        ? '<span class="badge badge-green">DETECTED</span>'
        : '<span class="badge badge-red">NOT FOUND</span>';
  }
  if (verEl) verEl.textContent = (info && info.path_version) || '-';
  if (exeEl) exeEl.textContent = (info && info.java_exe) || '-';
  if (homeEl) homeEl.textContent = (info && info.java_home) || '(not set)';
  if (homeVerEl) homeVerEl.textContent = (info && info.java_home_version) || '-';
  if (cpJreEl) cpJreEl.textContent = (info && info.classpath_jre) || '-';
  if (rawEl) {
    if (info && info.raw_version_output) {
      rawEl.style.display = 'block';
      rawEl.textContent = info.raw_version_output;
    } else {
      rawEl.style.display = 'none';
    }
  }
}

function renderTomcatModal(info, noticeText = '') {
  lastTomcatInspection = info || null;
  const emptyBox = document.getElementById('modal-tomcat-empty-box');
  const emptyMsg = document.getElementById('modal-tomcat-empty-msg');
  const detailsWrap = document.getElementById('modal-tomcat-details');
  const noticeEl = document.getElementById('modal-tomcat-notice');
  const statusEl = document.getElementById('modal-tomcat-status');
  const pathEl = document.getElementById('modal-tomcat-path');
  const serverSummaryEl = document.getElementById('modal-tomcat-server-summary');
  const urlEl = document.getElementById('modal-tomcat-url');
  const mgrLink = document.getElementById('link-tomcat-manager');
  const hostMgrLink = document.getElementById('link-tomcat-host-manager');
  const projCtxEl = document.getElementById('modal-tomcat-project-ctx');
  const ssoRuleEl = document.getElementById('modal-tomcat-sso-rule');
  const rolesEl = document.getElementById('modal-tomcat-roles');
  const usersBody = document.getElementById('modal-tomcat-users-body');
  const activateUsersBtn = document.getElementById('modal-btn-activate-tc-users');
  const togglePwdBtn = document.getElementById('modal-btn-toggle-tc-pwd');
  const ctxCountBadge = document.getElementById('modal-tomcat-ctx-count');
  const ctxBody = document.getElementById('modal-tomcat-contexts-body');
  const runModalBtn = document.getElementById('modal-btn-run-tomcat');
  const openServerBtn = document.getElementById('modal-btn-open-server-xml');
  const openUsersBtn = document.getElementById('modal-btn-open-tomcat-users');

  const isValid = !!(info && info.path_selected && info.valid_tomcat_dir);
  if (runModalBtn) runModalBtn.disabled = !isValid;
  if (openServerBtn) {
    openServerBtn.disabled = !(info && info.server_xml_path);
    openServerBtn.dataset.filePath = (info && info.server_xml_path) || '';
  }
  if (openUsersBtn) {
    openUsersBtn.disabled = !(info && info.tomcat_users_path);
    openUsersBtn.dataset.filePath = (info && info.tomcat_users_path) || '';
  }

  if (!isValid) {
    if (emptyBox) emptyBox.style.display = 'flex';
    if (detailsWrap) detailsWrap.style.display = 'none';
    if (noticeEl) noticeEl.style.display = 'none';
    if (emptyMsg) {
      emptyMsg.textContent =
        (info && info.error_message) ||
        'No Apache Tomcat folder has been selected yet. Please select your local Tomcat directory to inspect users, roles, URL, contexts, and SSO mapping.';
    }
    return;
  }

  if (emptyBox) emptyBox.style.display = 'none';
  if (detailsWrap) detailsWrap.style.display = 'flex';
  if (noticeEl) {
    if (noticeText) {
      noticeEl.style.display = 'block';
      noticeEl.textContent = noticeText;
    } else {
      noticeEl.style.display = 'none';
      noticeEl.textContent = '';
    }
  }

  if (statusEl) {
    statusEl.innerHTML = `<span class="badge badge-green">DETECTED</span> <span class="text-mono">${escapeHtml(info.runtime_name || 'Apache Tomcat')}</span>`;
  }
  if (pathEl) {
    pathEl.textContent = info.tomcat_path || '-';
  }
  if (serverSummaryEl) {
    const proto = info.http_protocol || 'HTTP/1.1';
    const port = info.http_port || '-';
    const redir = info.https_redirect_port || '-';
    const host = info.host_name || 'localhost';
    serverSummaryEl.innerHTML = [
      `<span class="tomcat-chip"><b>${escapeHtml(proto)}:</b> ${escapeHtml(port)}</span>`,
      `<span class="tomcat-chip"><b>HTTPS redirect:</b> ${escapeHtml(redir)}</span>`,
      `<span class="tomcat-chip"><b>Host name:</b> ${escapeHtml(host)}</span>`,
    ].join('');
  }
  if (urlEl) {
    const connList = (info.connectors || []).map((c) => `${c.url} (${c.protocol})`).join(' | ');
    urlEl.textContent = info.configured_url || 'No HTTP/HTTPS connector found in server.xml';
    urlEl.title = connList || urlEl.textContent;
  }

  const updateAdminLink = (el, url, fallbackLabel) => {
    if (!el) return;
    if (url) {
      el.dataset.url = url;
      el.href = url;
      el.textContent = url;
      el.classList.remove('is-disabled');
      el.title = `Open ${url} in browser`;
    } else {
      el.dataset.url = '';
      el.href = '#';
      el.textContent = fallbackLabel;
      el.classList.add('is-disabled');
      el.title = 'Unavailable';
    }
  };
  updateAdminLink(mgrLink, info.manager_url, 'Manager App (unavailable)');
  updateAdminLink(hostMgrLink, info.host_manager_url, 'Host Manager (unavailable)');

  if (projCtxEl) {
    if (info.project_loaded_in_context) {
      const ctxUrl = info.project_context_url || info.matched_context_path || '/';
      const src = info.matched_context_source || '-';
      projCtxEl.innerHTML = `<span class="badge badge-green">LOADED</span> <span class="text-mono">${escapeHtml(ctxUrl)}</span> <span class="sso-rule-detail">Source: ${escapeHtml(src)}${info.matched_context_doc_base ? ` | docBase: ${escapeHtml(info.matched_context_doc_base)}` : ''}</span>`;
    } else {
      projCtxEl.innerHTML = `<span class="badge badge-red">NOT LOADED</span> <span class="sso-rule-detail">Current project is not mapped in server.xml, conf/Catalina/${escapeHtml(info.host_name || 'localhost')}/, or ${escapeHtml(info.app_base || 'webapps')}.</span>`;
    }
  }

  if (ssoRuleEl) {
    const badgeClass =
      info.sso_mapping_status === 'OK'
        ? 'badge-green'
        : info.sso_mapping_status === 'MISMATCH'
          ? 'badge-red'
          : 'badge-yellow';
    const badgeLabel =
      info.sso_mapping_status === 'OK'
        ? 'IP MATCHED'
        : info.sso_mapping_status === 'MISMATCH'
          ? 'IP MISMATCH'
          : 'NOT CONFIGURED';
    ssoRuleEl.innerHTML = `<span class="badge ${badgeClass}">${badgeLabel}</span> <div class="sso-rule-detail text-mono">${escapeHtml(info.sso_mapping_detail || '-')}</div>`;
  }

  const roles = info.roles || [];
  if (rolesEl) {
    rolesEl.innerHTML =
      roles.length > 0
        ? roles.map((r) => `<span class="badge badge-gray">${escapeHtml(r)}</span>`).join('')
        : '<span class="text-mono">(No active roles in tomcat-users.xml)</span>';
  }

  const users = info.users || [];
  if (activateUsersBtn) {
    const needsActivate = users.length === 0 || roles.length === 0;
    activateUsersBtn.style.display = needsActivate ? 'inline-block' : 'none';
    activateUsersBtn.title = info.has_commented_users_or_roles
      ? `Uncomment ${info.commented_roles_count || 0} role(s) and ${info.commented_users_count || 0} user(s) in tomcat-users.xml`
      : 'Enable default manager-gui / admin-gui roles and admin user in tomcat-users.xml';
  }
  if (togglePwdBtn) {
    togglePwdBtn.style.display = users.length > 0 ? 'inline-block' : 'none';
    togglePwdBtn.textContent = tomcatPasswordVisible ? 'Hide Passwords' : 'Show Passwords';
  }
  if (usersBody) {
    if (users.length === 0) {
      usersBody.innerHTML = '<tr><td colspan="3">(No active users in conf/tomcat-users.xml)</td></tr>';
    } else {
      usersBody.innerHTML = users
        .map((u) => {
          const pwd = u.password
            ? tomcatPasswordVisible
              ? u.password
              : '*'.repeat(Math.min(Math.max(u.password.length, 6), 12))
            : '(empty)';
          const rStr = (u.roles || []).join(', ') || '-';
          return `<tr><td class="text-mono">${escapeHtml(u.username)}</td><td class="text-mono">${escapeHtml(pwd)}</td><td class="text-mono">${escapeHtml(rStr)}</td></tr>`;
        })
        .join('');
    }
  }

  const contexts = info.contexts || [];
  if (ctxCountBadge) {
    ctxCountBadge.textContent = String(contexts.length);
    ctxCountBadge.className = `badge ${info.project_loaded_in_context ? 'badge-green' : 'badge-gray'}`;
  }
  if (ctxBody) {
    if (contexts.length === 0) {
      ctxBody.innerHTML = '<tr><td colspan="3">(No Context entries found)</td></tr>';
    } else {
      ctxBody.innerHTML = contexts
        .map((c) => {
          const cls = c.matches_project ? ' class="tomcat-row-matched"' : '';
          return `<tr${cls}><td class="text-mono">${escapeHtml(c.path)}</td><td class="text-mono">${escapeHtml(c.source)}</td><td class="text-mono">${escapeHtml(c.doc_base || '-')}</td></tr>`;
        })
        .join('');
    }
  }
}

async function refreshTomcatModal(explicitTomcatPath = null, allowAutoActivate = false) {
  const tab = getActiveTab();
  const tcPath =
    explicitTomcatPath ||
    (document.getElementById('input-tomcat-root') &&
      document.getElementById('input-tomcat-root').value.trim()) ||
    (tab && tab.inspection && tab.inspection.detected_tomcat_path) ||
    null;

  try {
    let info = await invoke('inspect_tomcat_config', {
      tomcatPath: tcPath || null,
      projectPath: (tab && tab.projectPath) || null,
    });
    let notice = '';
    if (
      allowAutoActivate &&
      info &&
      info.valid_tomcat_dir &&
      info.tomcat_path &&
      (info.users || []).length === 0 &&
      (info.roles || []).length === 0 &&
      info.has_commented_users_or_roles
    ) {
      try {
        notice = await invoke('activate_tomcat_users', { tomcatPath: info.tomcat_path });
        info = await invoke('inspect_tomcat_config', {
          tomcatPath: info.tomcat_path,
          projectPath: (tab && tab.projectPath) || null,
        });
        if (tab) appendTabLog(tab, notice);
      } catch (actErr) {
        notice = `Could not auto-activate tomcat-users.xml: ${actErr}`;
      }
    }
    renderTomcatModal(info, notice);
  } catch (err) {
    renderTomcatModal({
      path_selected: false,
      valid_tomcat_dir: false,
      error_message: `Failed to inspect Tomcat: ${err}`,
    });
  }
}

async function openTomcatModal() {
  tomcatPasswordVisible = false;
  await refreshTomcatModal(null, true);
  const modal = document.getElementById('modal-tomcat');
  if (modal) modal.style.display = 'flex';
}

function getCurrentTomcatPathForAction() {
  const tab = getActiveTab();
  return (
    (document.getElementById('input-tomcat-root') &&
      document.getElementById('input-tomcat-root').value.trim()) ||
    (tab && tab.inspection && tab.inspection.detected_tomcat_path) ||
    (lastTomcatInspection && lastTomcatInspection.tomcat_path) ||
    null
  );
}

function setCmdPanelVisible(visible) {
  cmdPanelVisible = !!visible;
  const panel = document.getElementById('tomcat-cmd-panel');
  const resizer = document.getElementById('cmd-panel-resizer');
  const toggleBtn = document.getElementById('btn-toggle-cmd');
  if (panel) panel.style.display = cmdPanelVisible ? 'flex' : 'none';
  if (resizer) resizer.style.display = cmdPanelVisible ? 'block' : 'none';
  if (toggleBtn) {
    toggleBtn.textContent = cmdPanelVisible ? 'Hide CMD' : 'Show CMD';
    toggleBtn.classList.toggle('btn-cmd-open', cmdPanelVisible);
  }
  if (cmdPanelVisible) {
    renderCmdOutput(true);
  }
}

function renderCmdOutput(forceScrollBottom = false) {
  const outEl = document.getElementById('tomcat-cmd-output');
  if (!outEl) return;
  const nearBottom = outEl.scrollHeight - outEl.scrollTop - outEl.clientHeight < 48;
  outEl.textContent =
    cmdLogLines.length > 0
      ? cmdLogLines.join('\n')
      : 'Tomcat CMD is ready. Click "Run Tomcat" to start in background.';
  if (forceScrollBottom || nearBottom) {
    outEl.scrollTop = outEl.scrollHeight;
  }
}

function scheduleCmdRender(forceScrollBottom = false) {
  if (forceScrollBottom) {
    cmdForceScrollBottom = true;
  }
  if (cmdRenderScheduled) return;
  cmdRenderScheduled = true;
  requestAnimationFrame(() => {
    cmdRenderScheduled = false;
    const force = cmdForceScrollBottom;
    cmdForceScrollBottom = false;
    renderCmdOutput(force);
  });
}

function appendCmdLogLine(line) {
  cmdLogLines.push(String(line ?? ''));
  if (cmdLogLines.length > MAX_CMD_LINES_UI) {
    cmdLogLines = cmdLogLines.slice(cmdLogLines.length - MAX_CMD_LINES_UI);
  }
  scheduleCmdRender(false);
}

function updateTomcatCmdUI(status) {
  if (!status) return;
  tomcatRunningState = {
    running: !!status.running,
    pid: status.pid || null,
    url: status.url || null,
    tomcat_path: status.tomcat_path || null,
  };
  if (Array.isArray(status.logs)) {
    cmdLogLines = status.logs.slice(-MAX_CMD_LINES_UI);
    scheduleCmdRender(false);
  }

  const running = tomcatRunningState.running;
  const badge = document.getElementById('cmd-status-badge');
  const hint = document.getElementById('cmd-url-hint');
  const startStopBtn = document.getElementById('btn-cmd-start-stop');
  const toolbarRunBtn = document.getElementById('btn-run-tomcat');
  const modalRunBtn = document.getElementById('modal-btn-run-tomcat');

  if (badge) {
    setStatusBadge(
      badge,
      running ? `RUNNING (PID ${tomcatRunningState.pid || '?'})` : 'STOPPED',
      running ? 'badge-green' : 'badge-gray'
    );
  }
  if (hint) {
    hint.textContent = tomcatRunningState.url ? `URL: ${tomcatRunningState.url}` : '';
  }
  if (startStopBtn) {
    startStopBtn.textContent = running ? 'Stop' : 'Run';
  }
  if (toolbarRunBtn) {
    toolbarRunBtn.textContent = running ? 'Stop Tomcat' : 'Run Tomcat';
    toolbarRunBtn.classList.toggle('btn-tomcat-running', running);
  }
  if (modalRunBtn) {
    modalRunBtn.textContent = running ? 'Stop Tomcat' : 'Run Tomcat';
    modalRunBtn.classList.toggle('btn-tomcat-running', running);
  }
  const cmdOpenUrlBtn = document.getElementById('btn-cmd-open-url');
  if (cmdOpenUrlBtn) {
    cmdOpenUrlBtn.style.display = running ? 'inline-block' : 'none';
  }
}

async function inspectAntProjectForTab(tab) {
  if (!tab || !tab.projectPath) return null;
  try {
    const scan = await invoke('scan_web_ant_project', { projectPath: tab.projectPath });
    tab.antScan = scan;
    if (scan && Array.isArray(scan.ant_targets) && scan.ant_targets.length > 0) {
      if (!tab.selectedTarget || !scan.ant_targets.includes(tab.selectedTarget)) {
        tab.selectedTarget =
          (scan.default_target && scan.ant_targets.includes(scan.default_target)
            ? scan.default_target
            : scan.ant_targets[0]) || '';
      }
    } else {
      tab.selectedTarget = '';
    }
    if (tab.id === activeTabId) syncProductionModeUI(tab);
    return scan;
  } catch (err) {
    console.error('scan_web_ant_project failed:', err);
    return null;
  }
}

function syncProductionModeUI(tab) {
  const modeSelect = document.getElementById('select-run-mode');
  const prodControls = document.getElementById('prod-ant-controls');
  const prodInfoBar = document.getElementById('prod-ant-info-bar');
  const targetSelect = document.getElementById('select-ant-target');
  const showCfgBtn = document.getElementById('btn-show-ant-config');
  const buildBtn = document.getElementById('btn-run-ant-build');
  const cancelBtn = document.getElementById('btn-cancel-ant-build');
  const xmlPathEl = document.getElementById('prod-build-xml-path');
  const filterPathEl = document.getElementById('prod-filter-path');
  const antBadge = document.getElementById('prod-ant-status-badge');

  const isProd = !!(tab && tab.runMode === 'prod');
  if (modeSelect) modeSelect.value = isProd ? 'prod' : 'dev';
  if (prodControls) prodControls.style.display = isProd ? 'inline-flex' : 'none';
  if (prodInfoBar) prodInfoBar.style.display = isProd ? 'flex' : 'none';
  if (!isProd) return;

  const scan = tab && tab.antScan;
  const targets = (scan && scan.ant_targets) || [];
  if (targetSelect) {
    targetSelect.innerHTML = '';
    if (targets.length === 0) {
      const opt = document.createElement('option');
      opt.value = '';
      opt.textContent = scan && scan.build_xml_found ? '(No targets found)' : '(build.xml not found)';
      targetSelect.appendChild(opt);
    } else {
      targets.forEach((t) => {
        const opt = document.createElement('option');
        opt.value = t;
        opt.textContent = t;
        if (t === tab.selectedTarget) opt.selected = true;
        targetSelect.appendChild(opt);
      });
    }
    targetSelect.disabled = !!tab.isBuilding || targets.length === 0;
  }

  const hasTarget = targets.length > 0 && !!(tab && tab.selectedTarget);
  if (showCfgBtn) showCfgBtn.disabled = !hasTarget;
  if (buildBtn) {
    buildBtn.disabled = !hasTarget || !!tab.isBuilding;
    buildBtn.textContent = tab.isBuilding ? 'Building...' : 'Build (Ant)';
  }
  if (cancelBtn) cancelBtn.style.display = tab.isBuilding ? 'inline-flex' : 'none';

  if (xmlPathEl) {
    xmlPathEl.textContent = (scan && scan.build_xml_path) || '(Not found)';
    xmlPathEl.title = (scan && scan.build_xml_path) || '';
  }
  if (filterPathEl) {
    const fList = (scan && scan.filter_files) || [];
    const fText =
      scan && scan.filter_folder_path
        ? `${scan.filter_folder_path} (${fList.length} file(s))`
        : '(Not found)';
    filterPathEl.textContent = fText;
    filterPathEl.title = fList.join(', ') || fText;
  }
  if (antBadge) {
    if (!scan) {
      setStatusBadge(antBadge, 'Ant: Scanning...', 'badge-gray');
    } else if (!scan.ant_available) {
      setStatusBadge(antBadge, 'Ant: NOT FOUND in PATH', 'badge-red');
    } else {
      setStatusBadge(antBadge, scan.ant_version || 'Ant Ready', 'badge-green');
    }
  }
}

async function handleRunAntBuild() {
  const tab = getActiveTab();
  if (!tab || !tab.projectPath || !tab.selectedTarget) return;
  tab.isBuilding = true;
  tab.buildStatus = 'BUILDING';
  syncProductionModeUI(tab);
  setCmdPanelVisible(true);
  tab.footerStatus = `Building '${tab.selectedTarget}'...`;
  renderFooterUI(tab);

  try {
    const res = await invoke('run_web_ant_build', {
      tabId: tab.id,
      projectPath: tab.projectPath,
      target: tab.selectedTarget,
    });
    tab.buildStatus = res && res.success ? 'SUCCESS' : res && res.cancelled ? 'CANCELLED' : 'FAILED';
    tab.footerStatus = (res && res.message) || tab.buildStatus;
    appendTabLog(tab, (res && res.message) || 'Ant build finished.');
    renderFooterUI(tab);
    if (res && !res.success && !res.cancelled) {
      showAlert('Ant Build Failed', escapeHtml(res.message || 'Build failed. Check CMD console.'), '[X]');
    }
  } catch (err) {
    tab.buildStatus = 'FAILED';
    tab.footerStatus = `Build Error: ${err}`;
    appendTabLog(tab, `Ant Build Error: ${err}`);
    renderFooterUI(tab);
    showAlert('Ant Build Error', escapeHtml(String(err)), '[X]');
  } finally {
    tab.isBuilding = false;
    syncProductionModeUI(tab);
  }
}

function buildProjectLaunchUrls(baseUrlOverride = null) {
  const tab = getActiveTab();
  const baseRaw =
    baseUrlOverride ||
    tomcatRunningState.url ||
    (lastTomcatInspection && lastTomcatInspection.configured_url) ||
    'http://localhost:8080';
  const base = String(baseRaw).trim().replace(/\/+$/, '');

  const rawCtx =
    (lastTomcatInspection && lastTomcatInspection.matched_context_path) ||
    (document.getElementById('input-sso-context') &&
      document.getElementById('input-sso-context').value.trim()) ||
    (tab && tab.inspection && tab.inspection.project_name
      ? `/${tab.inspection.project_name}`
      : '');
  const cleanCtx = rawCtx ? (rawCtx.startsWith('/') ? rawCtx : `/${rawCtx}`).replace(/\/+$/, '') : '';

  const links = [];
  if (cleanCtx) {
    links.push({
      label: 'Project SubSystem Menu (.do)',
      url: `${base}${cleanCtx}/testSubSystemMenu.do`,
    });
    links.push({
      label: 'Project Context Root',
      url: `${base}${cleanCtx}/`,
    });
  } else {
    links.push({
      label: 'Tomcat Base URL',
      url: `${base}/`,
    });
  }
  return links;
}

function openTomcatReadyModal(baseUrlOverride = null) {
  const modal = document.getElementById('modal-tomcat-ready');
  const listEl = document.getElementById('tc-ready-links-list');
  const subEl = document.getElementById('tc-ready-subtitle');
  if (!modal || !listEl) return;

  const links = buildProjectLaunchUrls(baseUrlOverride);
  if (subEl) {
    subEl.textContent = `Apache Tomcat is running (${tomcatRunningState.url || baseUrlOverride || 'ready'}). Click a link to open:`;
  }
  listEl.innerHTML = links
    .map(
      (item) => `
      <div class="tc-ready-link-row">
        <div class="tc-ready-link-label">${escapeHtml(item.label)}</div>
        <div class="tc-ready-link-actions">
          <a href="#" class="tc-ready-link text-mono" data-url="${escapeHtml(item.url)}">${escapeHtml(item.url)}</a>
          <button type="button" class="win95-btn btn-xs btn-copy-tc-url" data-url="${escapeHtml(item.url)}">Copy</button>
        </div>
      </div>`
    )
    .join('');

  modal.style.display = 'flex';
}

async function handleRunTomcat(fromModal = false) {
  const tab = getActiveTab();
  const tcPath = getCurrentTomcatPathForAction();
  const btn = document.getElementById(fromModal ? 'modal-btn-run-tomcat' : 'btn-run-tomcat');
  const cmdBtn = document.getElementById('btn-cmd-start-stop');
  const wasRunning = !!tomcatRunningState.running;

  try {
    if (btn) {
      btn.disabled = true;
      btn.textContent = wasRunning ? 'Stopping...' : 'Starting...';
    }
    if (cmdBtn) cmdBtn.disabled = true;

    let status;
    if (wasRunning) {
      status = await invoke('stop_tomcat');
    } else {
      setCmdPanelVisible(true);
      status = await invoke('run_tomcat', { tomcatPath: tcPath || null });
    }
    updateTomcatCmdUI(status);

    const msg = (status && status.message) || (wasRunning ? 'Tomcat stopped.' : 'Tomcat started.');
    if (tab) {
      tab.footerStatus = msg;
      appendTabLog(tab, msg);
      renderFooterUI(tab);
    }
    if (fromModal) {
      await refreshTomcatModal(tcPath, false);
      const noticeEl = document.getElementById('modal-tomcat-notice');
      if (noticeEl) {
        noticeEl.style.display = 'block';
        noticeEl.textContent = msg;
      }
    }
  } catch (err) {
    setCmdPanelVisible(true);
    if (tab) appendTabLog(tab, `Tomcat CMD Error: ${err}`);
    showAlert('Tomcat Error', escapeHtml(String(err)), '[X]');
  } finally {
    if (btn) btn.disabled = false;
    if (cmdBtn) cmdBtn.disabled = false;
    updateTomcatCmdUI(tomcatRunningState);
  }
}

function formatPreviewUrlForIp(scheme, ip, port) {
  const cleanIp = (ip || '').trim();
  if (!cleanIp) return '-';
  const s = scheme === 'https' ? 'https' : 'http';
  const p = String(port || '').trim();
  if (!p || (s === 'http' && p === '80') || (s === 'https' && p === '443')) {
    return `${s}://${cleanIp}`;
  }
  return `${s}://${cleanIp}:${p}`;
}

function renderPublicIpModalPreview(preview, targetIpOverride = null) {
  if (!preview) return;
  lastPublicIpPreview = preview;

  const targetInput = document.getElementById('modal-pubip-target');
  const chipsWrap = document.getElementById('modal-pubip-chips');
  const activeTarget =
    (targetIpOverride !== null
      ? targetIpOverride
      : targetInput && targetInput.value.trim()) ||
    preview.detected_ip ||
    '';

  if (targetInput && targetIpOverride !== null) {
    targetInput.value = activeTarget;
  }

  if (chipsWrap) {
    const ifaces = preview.interfaces || [];
    if (ifaces.length > 0) {
      chipsWrap.innerHTML = ifaces
        .map((iface) => {
          const activeCls = iface.ip === activeTarget ? ' is-active' : '';
          const virtCls = iface.is_virtual ? ' is-virtual' : '';
          const openCls = iface.port_reachable ? ' is-open' : '';
          const prefix = iface.is_virtual ? '[Virtual] ' : '';
          const openSuffix = iface.port_reachable ? ' [OPEN]' : '';
          const label =
            iface.ip === 'localhost'
              ? `localhost${openSuffix}`
              : `${prefix}${iface.interface_name}: ${iface.ip}${openSuffix}`;
          return `<button type="button" class="win95-btn btn-xs pubip-chip-btn${activeCls}${virtCls}${openCls}" data-ip="${escapeHtml(iface.ip)}" title="${escapeHtml(iface.interface_name)} (${escapeHtml(iface.ip)})">${escapeHtml(label)}</button>`;
        })
        .join('');
    } else {
      const ips = preview.available_ips || [];
      chipsWrap.innerHTML = ips
        .map((ip) => {
          const cls = ip === activeTarget ? ' is-active' : '';
          return `<button type="button" class="win95-btn btn-xs pubip-chip-btn${cls}" data-ip="${escapeHtml(ip)}">${escapeHtml(ip)}</button>`;
        })
        .join('');
    }
  }

  const newUrl = formatPreviewUrlForIp(preview.http_scheme, activeTarget, preview.http_port);

  const setOldNewPair = (oldId, newId, oldVal, newVal, available = true) => {
    const oldEl = document.getElementById(oldId);
    const newEl = document.getElementById(newId);
    if (!available) {
      if (oldEl) {
        oldEl.textContent = '(Not found)';
        oldEl.className = 'text-mono pubip-same-val';
      }
      if (newEl) {
        newEl.textContent = '(Not changed)';
        newEl.className = 'text-mono pubip-same-val';
      }
      return;
    }
    const same =
      String(oldVal || '').trim().toLowerCase() === String(newVal || '').trim().toLowerCase();
    if (oldEl) {
      oldEl.textContent = oldVal || '(empty)';
      oldEl.className = `text-mono ${same ? 'pubip-same-val' : 'pubip-old-val'}`;
    }
    if (newEl) {
      newEl.textContent = newVal || '-';
      newEl.className = `text-mono ${same ? 'pubip-same-val' : 'pubip-new-val'}`;
    }
  };

  setOldNewPair(
    'pubip-old-tc-host',
    'pubip-new-tc-host',
    preview.tomcat_old_host,
    activeTarget,
    !!preview.tomcat_found
  );
  setOldNewPair(
    'pubip-old-tc-url',
    'pubip-new-tc-url',
    preview.tomcat_old_url,
    newUrl,
    !!preview.tomcat_found
  );
  setOldNewPair(
    'pubip-old-sso-ip',
    'pubip-new-sso-ip',
    preview.sso_old_ip,
    activeTarget,
    !!preview.sso_found
  );
  setOldNewPair(
    'pubip-old-sso-domain',
    'pubip-new-sso-domain',
    preview.sso_old_domain,
    newUrl,
    !!preview.sso_found
  );

  // Port listen, active Open IPs, Windows Firewall, and portproxy state
  const ps = preview.port_status || {};
  const portNum = ps.port || Number(preview.http_port) || 8080;
  const openIpsEl = document.getElementById('pubip-open-ips-status');
  const copyExtBtn = document.getElementById('modal-btn-copy-ext-url');
  const listenEl = document.getElementById('pubip-port-listen-status');
  const fwEl = document.getElementById('pubip-fw-status');
  const fwPortIn = document.getElementById('pubip-fw-port');
  const openPortBtn = document.getElementById('modal-btn-open-port');
  const closePortBtn = document.getElementById('modal-btn-close-port');
  const pfListenIn = document.getElementById('pubip-pf-listen-port');
  const pfTargetPortIn = document.getElementById('pubip-pf-target-port');
  const pfBody = document.getElementById('modal-pubip-pf-body');

  const openExtIps = Array.isArray(ps.open_external_ips) ? ps.open_external_ips : [];
  if (openIpsEl) {
    let extBadgeCls = 'badge-red';
    let extBadgeTxt = 'UNREACHABLE';
    let extMsg = `Port ${portNum} is bound (${(ps.bind_addresses || []).join(', ')}), but external IP probe did not respond.`;
    if (openExtIps.length > 0 && ps.firewall_rule_open) {
      extBadgeCls = 'badge-green';
      extBadgeTxt = 'READY';
      extMsg = openExtIps.map((ip) => `${ip}:${portNum}`).join(', ');
    } else if (openExtIps.length > 0 && !ps.firewall_rule_open) {
      extBadgeCls = 'badge-yellow';
      extBadgeTxt = 'FIREWALL CLOSED';
      extMsg = `Open locally on ${openExtIps.map((ip) => `${ip}:${portNum}`).join(', ')} - click "Open Port ${portNum}" to allow external PCs`;
    } else if (!ps.is_listening) {
      extBadgeCls = 'badge-yellow';
      extBadgeTxt = 'NOT LISTENING';
      extMsg = `No TCP listener on port ${portNum}. Start Tomcat or add a Port Forward.`;
    } else if (!ps.bound_external) {
      extBadgeCls = 'badge-red';
      extBadgeTxt = 'LOCALHOST ONLY';
      extMsg = `Only 127.0.0.1:${portNum} is listening - add Port Forward (0.0.0.0:${portNum} -> 127.0.0.1:${portNum}) or Apply Public IP.`;
    }
    openIpsEl.innerHTML = `<span class="badge ${extBadgeCls}">${extBadgeTxt}</span> <span class="text-mono">${escapeHtml(extMsg)}</span>`;
  }
  if (copyExtBtn) {
    const extTarget =
      activeTarget && activeTarget !== 'localhost' && !activeTarget.startsWith('127.')
        ? activeTarget
        : openExtIps[0] || (preview.detected_ip !== 'localhost' ? preview.detected_ip : '');
    if (extTarget) {
      const extUrl = formatPreviewUrlForIp(preview.http_scheme, extTarget, portNum);
      copyExtBtn.dataset.url = extUrl;
      copyExtBtn.title = `Copy ${extUrl}`;
      copyExtBtn.style.display = 'inline-block';
    } else {
      copyExtBtn.style.display = 'none';
    }
  }

  if (listenEl) {
    const badgeCls = !ps.is_listening
      ? 'badge-yellow'
      : ps.bound_external
        ? 'badge-green'
        : 'badge-red';
    const badgeTxt = !ps.is_listening
      ? 'NOT LISTENING'
      : ps.bound_external
        ? 'EXTERNAL OK'
        : 'LOCALHOST ONLY';
    listenEl.innerHTML = `<span class="badge ${badgeCls}">${badgeTxt}</span> <span class="text-mono">${escapeHtml(ps.listening_detail || `Port ${portNum}`)}</span>`;
  }

  if (fwEl) {
    const fwOpen = !!ps.firewall_rule_open;
    fwEl.innerHTML = `<span class="badge ${fwOpen ? 'badge-green' : 'badge-red'}">${fwOpen ? 'OPEN' : 'CLOSED'}</span> <span class="text-mono">${escapeHtml(ps.firewall_detail || '')}</span>`;
  }
  if (fwPortIn && (!fwPortIn.value || targetIpOverride === preview.detected_ip || targetIpOverride === null)) {
    fwPortIn.value = String(portNum);
  }
  if (openPortBtn) {
    openPortBtn.textContent = ps.managed_firewall_rule_open
      ? `Re-open Port ${portNum}`
      : `Open Port ${portNum}`;
    openPortBtn.dataset.port = String(portNum);
  }
  if (closePortBtn) {
    closePortBtn.style.display = ps.managed_firewall_rule_open ? 'inline-block' : 'none';
    closePortBtn.textContent = `Close Port ${portNum}`;
    closePortBtn.dataset.port = String(portNum);
  }

  if (pfListenIn && (!pfListenIn.value || targetIpOverride === null || targetIpOverride === preview.detected_ip)) {
    pfListenIn.value = String(portNum);
  }
  if (pfTargetPortIn && (!pfTargetPortIn.value || targetIpOverride === preview.detected_ip)) {
    pfTargetPortIn.value = String(Number(preview.http_port) || portNum);
  }

  const pfList = ps.port_forwards || [];
  if (pfBody) {
    if (pfList.length === 0) {
      pfBody.innerHTML = '<tr><td colspan="4">(No active port forward rules)</td></tr>';
    } else {
      pfBody.innerHTML = pfList
        .map(
          (r) =>
            `<tr><td class="text-mono">${escapeHtml(r.listen_address)}:${escapeHtml(r.listen_port)}</td><td class="text-mono">${escapeHtml(r.connect_address)}:${escapeHtml(r.connect_port)}</td><td><span class="badge ${String(r.mode || '').includes('No Admin') ? 'badge-green' : 'badge-gray'}">${escapeHtml(r.mode || 'netsh (Admin)')}</span></td><td><button type="button" class="win95-btn btn-xs btn-del-pf" data-addr="${escapeHtml(r.listen_address)}" data-port="${escapeHtml(r.listen_port)}" data-mode="${escapeHtml(r.mode || '')}">Remove</button></td></tr>`
        )
        .join('');
    }
  }
}

function setPublicIpModalLoading(isLoading, text = '') {
  const bar = document.getElementById('modal-pubip-loading');
  const txt = document.getElementById('modal-pubip-loading-text');
  const applyBtn = document.getElementById('modal-btn-apply-pubip');
  const redetectBtn = document.getElementById('modal-btn-redetect-pubip');
  const targetInput = document.getElementById('modal-pubip-target');
  const fwPortIn = document.getElementById('pubip-fw-port');
  const checkPortBtn = document.getElementById('modal-btn-check-port');
  const openPortBtn = document.getElementById('modal-btn-open-port');
  const closePortBtn = document.getElementById('modal-btn-close-port');
  const pfModeSel = document.getElementById('pubip-pf-mode');
  const addPfBtn = document.getElementById('modal-btn-add-pf');
  const copyExtBtn = document.getElementById('modal-btn-copy-ext-url');

  if (bar) bar.style.display = isLoading ? 'flex' : 'none';
  if (txt && text) txt.textContent = text;
  if (applyBtn) applyBtn.disabled = !!isLoading;
  if (redetectBtn) redetectBtn.disabled = !!isLoading;
  if (targetInput) targetInput.disabled = !!isLoading;
  if (fwPortIn) fwPortIn.disabled = !!isLoading;
  if (checkPortBtn) checkPortBtn.disabled = !!isLoading;
  if (openPortBtn) openPortBtn.disabled = !!isLoading;
  if (closePortBtn) closePortBtn.disabled = !!isLoading;
  if (pfModeSel) pfModeSel.disabled = !!isLoading;
  if (addPfBtn) addPfBtn.disabled = !!isLoading;
  if (copyExtBtn) copyExtBtn.disabled = !!isLoading;
  document
    .querySelectorAll('#modal-pubip-chips .pubip-chip-btn, #modal-pubip-pf-body .btn-del-pf')
    .forEach((b) => {
      b.disabled = !!isLoading;
    });
}

async function openPublicIpModal(resetResult = true) {
  const tab = getActiveTab();
  const tcPath = getCurrentTomcatPathForAction();
  const modal = document.getElementById('modal-public-ip');
  const resultEl = document.getElementById('modal-pubip-result');
  if (resetResult && resultEl) {
    resultEl.style.display = 'none';
    resultEl.textContent = '';
  }

  // Show modal immediately so user sees instant feedback + loading bar
  if (modal) modal.style.display = 'flex';
  if (!lastPublicIpPreview) {
    const targetInput = document.getElementById('modal-pubip-target');
    if (targetInput) targetInput.value = '';
    ['pubip-old-tc-host', 'pubip-new-tc-host', 'pubip-old-tc-url', 'pubip-new-tc-url', 'pubip-old-sso-ip', 'pubip-new-sso-ip', 'pubip-old-sso-domain', 'pubip-new-sso-domain'].forEach((id) => {
      const el = document.getElementById(id);
      if (el) {
        el.textContent = 'Detecting...';
        el.className = 'text-mono pubip-same-val';
      }
    });
  }
  setPublicIpModalLoading(true, 'Detecting machine IP & inspecting Tomcat / SSO configs...');

  try {
    const preview = await invoke('preview_public_ip', {
      projectPath: (tab && tab.projectPath) || null,
      tomcatPath: tcPath || null,
    });
    renderPublicIpModalPreview(preview, preview.detected_ip);
  } catch (err) {
    if (resultEl) {
      resultEl.style.display = 'block';
      resultEl.innerHTML = `<span class="badge badge-red">ERROR</span> ${escapeHtml(String(err))}`;
    } else {
      showAlert('Public IP Error', escapeHtml(String(err)), '[X]');
    }
  } finally {
    setPublicIpModalLoading(false);
  }
}

async function applyPublicIpFromModal() {
  const tab = getActiveTab();
  const tcPath = getCurrentTomcatPathForAction();
  const targetInput = document.getElementById('modal-pubip-target');
  const targetIp = targetInput ? targetInput.value.trim() : '';
  if (!targetIp) {
    showAlert('Public IP', 'Please enter or select a Target IP / Host.', '[!]');
    return;
  }

  const applyBtn = document.getElementById('modal-btn-apply-pubip');
  const resultEl = document.getElementById('modal-pubip-result');
  setPublicIpModalLoading(true, `Applying Public IP (${targetIp}) & refreshing configs...`);
  try {
    if (applyBtn) {
      applyBtn.textContent = 'Applying...';
    }
    const res = await invoke('apply_public_ip', {
      projectPath: (tab && tab.projectPath) || null,
      tomcatPath: tcPath || null,
      targetIp,
    });

    const ssoDomEl = document.getElementById('input-sso-domain');
    if (ssoDomEl && res && res.target_url) {
      ssoDomEl.value = res.target_url;
    }
    if (tab) {
      tab.footerStatus = `Public IP -> ${res.ip} (${formatCurrentTime()})`;
      appendTabLog(tab, res.message || `Applied Public IP ${res.ip}`);
      if (tab.projectPath) {
        await inspectWebProjectForTab(tab, tab.projectPath);
      } else {
        renderFooterUI(tab);
      }
    }
    const tcModal = document.getElementById('modal-tomcat');
    if (tcModal && tcModal.style.display === 'flex') {
      await refreshTomcatModal(tcPath, false);
    }

    const updatedPreview = await invoke('preview_public_ip', {
      projectPath: (tab && tab.projectPath) || null,
      tomcatPath: tcPath || null,
    }).catch(() => null);
    if (updatedPreview) {
      renderPublicIpModalPreview(updatedPreview, res.ip);
    }
    if (resultEl) {
      resultEl.style.display = 'block';
      resultEl.innerHTML = `<span class="badge badge-green">APPLIED</span> ${escapeHtml(
        res.message || `Updated to ${res.target_url}`
      ).replace(/\n/g, '<br>')}`;
    }
  } catch (err) {
    if (tab) appendTabLog(tab, `Public IP Error: ${err}`);
    if (resultEl) {
      resultEl.style.display = 'block';
      resultEl.innerHTML = `<span class="badge badge-red">ERROR</span> ${escapeHtml(String(err))}`;
    }
  } finally {
    if (applyBtn) {
      applyBtn.textContent = 'Apply IP';
    }
    setPublicIpModalLoading(false);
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
  document.getElementById('btn-run-tomcat').addEventListener('click', () => {
    void handleRunTomcat(false);
  });
  document.getElementById('btn-public-ip').addEventListener('click', () => {
    void openPublicIpModal(true);
  });
  document.getElementById('btn-toggle-cmd').addEventListener('click', () => {
    setCmdPanelVisible(!cmdPanelVisible);
  });
  document.getElementById('btn-cmd-hide').addEventListener('click', () => {
    setCmdPanelVisible(false);
  });
  document.getElementById('btn-cmd-start-stop').addEventListener('click', () => {
    void handleRunTomcat(false);
  });
  document.getElementById('btn-cmd-clear').addEventListener('click', async () => {
    cmdLogLines = [];
    renderCmdOutput();
    await invoke('clear_tomcat_cmd_logs').catch(() => { });
  });

  // CMD panel vertical drag resizer
  const cmdResizer = document.getElementById('cmd-panel-resizer');
  const cmdPanel = document.getElementById('tomcat-cmd-panel');
  if (cmdResizer && cmdPanel) {
    cmdResizer.addEventListener('mousedown', (e) => {
      e.preventDefault();
      const startY = e.clientY;
      const startH = cmdPanel.getBoundingClientRect().height;
      cmdResizer.classList.add('dragging');
      const onMove = (ev) => {
        const delta = startY - ev.clientY;
        const nextH = Math.max(110, Math.min(window.innerHeight * 0.55, startH + delta));
        cmdPanel.style.height = `${nextH}px`;
      };
      const onUp = () => {
        cmdResizer.classList.remove('dragging');
        document.removeEventListener('mousemove', onMove);
        document.removeEventListener('mouseup', onUp);
      };
      document.addEventListener('mousemove', onMove);
      document.addEventListener('mouseup', onUp);
    });
  }

  // Public IP Modal handlers
  const closePublicIpModal = () => {
    document.getElementById('modal-public-ip').style.display = 'none';
  };
  document.getElementById('btn-close-modal-pubip').addEventListener('click', closePublicIpModal);
  document.getElementById('modal-btn-close-pubip').addEventListener('click', closePublicIpModal);
  document.getElementById('modal-btn-apply-pubip').addEventListener('click', () => {
    void applyPublicIpFromModal();
  });
  document.getElementById('modal-btn-redetect-pubip').addEventListener('click', () => {
    void openPublicIpModal(false);
  });
  document.getElementById('modal-pubip-target').addEventListener('input', (e) => {
    if (lastPublicIpPreview) {
      renderPublicIpModalPreview(lastPublicIpPreview, e.target.value);
    }
  });
  document.getElementById('modal-pubip-chips').addEventListener('click', (e) => {
    const chip = e.target.closest ? e.target.closest('.pubip-chip-btn') : null;
    if (!chip || !chip.dataset.ip || !lastPublicIpPreview) return;
    renderPublicIpModalPreview(lastPublicIpPreview, chip.dataset.ip);
  });

  const runNetworkHelperAction = async (loadingText, fn, checkPortAfter = null) => {
    const resultEl = document.getElementById('modal-pubip-result');
    setPublicIpModalLoading(true, loadingText);
    try {
      const msg = await fn();
      const tab = getActiveTab();
      const tcPath = getCurrentTomcatPathForAction();
      const effectivePort =
        checkPortAfter || Number(document.getElementById('pubip-fw-port')?.value || 0) || null;
      const updatedPreview = await invoke('preview_public_ip', {
        projectPath: (tab && tab.projectPath) || null,
        tomcatPath: tcPath || null,
        checkPort: effectivePort,
      }).catch(() => null);
      if (updatedPreview) {
        renderPublicIpModalPreview(updatedPreview, null);
      }
      if (resultEl && msg !== null && msg !== undefined && String(msg).trim() !== '') {
        resultEl.style.display = 'block';
        resultEl.innerHTML = `<span class="badge badge-green">OK</span> ${escapeHtml(String(msg))}`;
      }
      if (tab && msg) appendTabLog(tab, String(msg));
    } catch (err) {
      if (resultEl) {
        resultEl.style.display = 'block';
        resultEl.innerHTML = `<span class="badge badge-red">ERROR</span> ${escapeHtml(String(err))}`;
      }
    } finally {
      setPublicIpModalLoading(false);
    }
  };

  document.getElementById('modal-btn-copy-ext-url').addEventListener('click', async () => {
    const btn = document.getElementById('modal-btn-copy-ext-url');
    const url = btn?.dataset.url || '';
    if (!url) return;
    try {
      await navigator.clipboard.writeText(url);
      const resultEl = document.getElementById('modal-pubip-result');
      if (resultEl) {
        resultEl.style.display = 'block';
        resultEl.innerHTML = `<span class="badge badge-green">COPIED</span> External URL copied: <code>${escapeHtml(url)}</code>`;
      }
    } catch (err) {
      showAlert('Copy URL', `External URL: ${url}`, '[i]');
    }
  });

  document.getElementById('modal-btn-check-port').addEventListener('click', () => {
    const fwPortIn = document.getElementById('pubip-fw-port');
    const port = Number(fwPortIn?.value || 0);
    if (!port || port < 1 || port > 65535) {
      showAlert('Check Port', 'Please enter a valid TCP port (1-65535).', '[!]');
      return;
    }
    void runNetworkHelperAction(
      `Probing open IPs, TCP listener & Firewall for port ${port}...`,
      async () => `Checked TCP port ${port} across local machine interfaces.`,
      port
    );
  });

  document.getElementById('modal-btn-open-port').addEventListener('click', () => {
    const btn = document.getElementById('modal-btn-open-port');
    const port = Number(
      document.getElementById('pubip-fw-port')?.value ||
        btn?.dataset.port ||
        document.getElementById('pubip-pf-listen-port')?.value ||
        8080
    );
    if (!port || port < 1 || port > 65535) {
      showAlert('Open Port', 'Please enter a valid TCP port (1-65535).', '[!]');
      return;
    }
    void runNetworkHelperAction(
      `Opening Windows Firewall TCP port ${port} (Approve UAC prompt if shown)...`,
      () => invoke('open_firewall_port', { port }),
      port
    );
  });
  document.getElementById('modal-btn-close-port').addEventListener('click', () => {
    const btn = document.getElementById('modal-btn-close-port');
    const port = Number(
      document.getElementById('pubip-fw-port')?.value ||
        btn?.dataset.port ||
        document.getElementById('pubip-pf-listen-port')?.value ||
        8080
    );
    if (!port || port < 1 || port > 65535) {
      showAlert('Close Port', 'Please enter a valid TCP port (1-65535).', '[!]');
      return;
    }
    void runNetworkHelperAction(
      `Closing Windows Firewall rule for TCP port ${port} (Approve UAC prompt if shown)...`,
      () => invoke('close_firewall_port', { port }),
      port
    );
  });
  document.getElementById('modal-btn-add-pf').addEventListener('click', () => {
    const listenPort = Number(document.getElementById('pubip-pf-listen-port')?.value || 0);
    const connectAddress = (document.getElementById('pubip-pf-target-ip')?.value || '127.0.0.1').trim();
    const connectPort = Number(document.getElementById('pubip-pf-target-port')?.value || 0);
    const mode = document.getElementById('pubip-pf-mode')?.value || 'netsh';
    if (!listenPort || !connectPort) {
      showAlert('Port Forward', 'Please enter valid Listen and Target ports (1-65535).', '[!]');
      return;
    }
    const isNetsh = mode === 'netsh';
    const loadingMsg = isNetsh
      ? `Configuring Windows netsh portproxy 0.0.0.0:${listenPort} -> ${connectAddress}:${connectPort} & opening Firewall (Approve UAC)...`
      : `Starting User-Space Port Forward :${listenPort} -> ${connectAddress}:${connectPort} (No Admin)...`;
    void runNetworkHelperAction(
      loadingMsg,
      () =>
        invoke('add_port_forward', {
          listenPort,
          connectAddress,
          connectPort,
          mode,
          openFirewall: isNetsh,
        }),
      listenPort
    );
  });
  document.getElementById('modal-pubip-pf-body').addEventListener('click', (e) => {
    const delBtn = e.target.closest ? e.target.closest('.btn-del-pf') : null;
    if (!delBtn) return;
    const listenAddress = delBtn.dataset.addr || '0.0.0.0';
    const listenPort = Number(delBtn.dataset.port || 0);
    const mode = delBtn.dataset.mode || '';
    if (!listenPort) return;
    const isUserProxy = mode.includes('No Admin');
    void runNetworkHelperAction(
      isUserProxy
        ? `Stopping user-space Port Forward ${listenAddress}:${listenPort}...`
        : `Removing netsh Port Forward ${listenAddress}:${listenPort} (Approve UAC)...`,
      () => invoke('remove_port_forward', { listenAddress, listenPort }),
      listenPort
    );
  });

  // Subscribe to live Tomcat CMD events and sync initial state
  void listen('tomcat-cmd-log', (event) => {
    appendCmdLogLine(event && event.payload !== undefined ? event.payload : '');
  });
  void listen('tomcat-cmd-status', (event) => {
    if (event && event.payload) updateTomcatCmdUI(event.payload);
  });
  void listen('tomcat-started-ready', (event) => {
    const url = event && event.payload ? event.payload.url : null;
    openTomcatReadyModal(url);
  });
  void invoke('get_tomcat_cmd_state')
    .then((st) => updateTomcatCmdUI(st))
    .catch(() => { });

  // Production Ant Mode & Tomcat Ready Modal handlers
  document.getElementById('select-run-mode').addEventListener('change', async (e) => {
    const tab = getActiveTab();
    if (!tab) return;
    tab.runMode = e.target.value === 'prod' ? 'prod' : 'dev';
    if (tab.runMode === 'prod' && tab.projectPath) {
      await inspectAntProjectForTab(tab);
    }
    syncProductionModeUI(tab);
  });
  document.getElementById('select-ant-target').addEventListener('change', (e) => {
    const tab = getActiveTab();
    if (!tab) return;
    tab.selectedTarget = e.target.value;
    syncProductionModeUI(tab);
  });
  document.getElementById('btn-show-ant-config').addEventListener('click', async () => {
    const tab = getActiveTab();
    if (!tab || !tab.projectPath || !tab.selectedTarget) return;
    const propPath = await invoke('find_web_ant_target_properties', {
      projectPath: tab.projectPath,
      target: tab.selectedTarget,
    });
    if (propPath) {
      await invoke('open_file_in_text_editor', { path: propPath });
    } else {
      showAlert('Show Config', `No .properties file found for target '${escapeHtml(tab.selectedTarget)}'.`, '[!]');
    }
  });
  document.getElementById('btn-run-ant-build').addEventListener('click', () => {
    void handleRunAntBuild();
  });
  document.getElementById('btn-cancel-ant-build').addEventListener('click', async () => {
    const tab = getActiveTab();
    if (tab) await invoke('cancel_web_ant_build', { tabId: tab.id }).catch(() => { });
  });
  document.getElementById('btn-cmd-open-url').addEventListener('click', () => {
    openTomcatReadyModal(tomcatRunningState.url);
  });
  document.getElementById('modal-btn-update-context').addEventListener('click', async () => {
    const tab = getActiveTab();
    const tcPath = getCurrentTomcatPathForAction();
    if (!tcPath || !tab || !tab.projectPath) {
      showAlert('Update Context', 'Please select both a Web project and a Tomcat directory first.', '[!]');
      return;
    }
    try {
      const ctxPath = document.getElementById('input-sso-context')?.value?.trim() || null;
      const msg = await invoke('update_tomcat_context', {
        tomcatPath: tcPath,
        projectPath: tab.projectPath,
        contextPath: ctxPath,
      });
      appendTabLog(tab, msg);
      await refreshTomcatModal(tcPath, false);
      const noticeEl = document.getElementById('modal-tomcat-notice');
      if (noticeEl) {
        noticeEl.style.display = 'block';
        noticeEl.textContent = msg;
      }
    } catch (err) {
      showAlert('Update Context Error', escapeHtml(String(err)), '[X]');
    }
  });
  const closeTcReadyModal = () => {
    document.getElementById('modal-tomcat-ready').style.display = 'none';
  };
  document.getElementById('btn-close-modal-tc-ready').addEventListener('click', closeTcReadyModal);
  document.getElementById('modal-btn-close-tc-ready').addEventListener('click', closeTcReadyModal);
  document.getElementById('tc-ready-links-list').addEventListener('click', async (e) => {
    const link = e.target.closest ? e.target.closest('.tc-ready-link') : null;
    if (link && link.dataset.url) {
      e.preventDefault();
      await invoke('open_url_in_browser', { url: link.dataset.url }).catch((err) => {
        showAlert('Open Browser Error', escapeHtml(String(err)), '[X]');
      });
      return;
    }
    const copyBtn = e.target.closest ? e.target.closest('.btn-copy-tc-url') : null;
    if (copyBtn && copyBtn.dataset.url) {
      await navigator.clipboard?.writeText(copyBtn.dataset.url).catch(() => { });
      copyBtn.textContent = 'Copied!';
      setTimeout(() => { copyBtn.textContent = 'Copy'; }, 1200);
    }
  });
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

  const pickTomcatFolder = async (refreshModalAfter = false) => {
    const folder = await invoke('pick_folder');
    if (!folder) return;
    const clean = String(folder).trim().replace(/\\/g, '/').replace(/\/+$/, '');
    document.getElementById('input-tomcat-root').value = clean;
    const m = clean.toLowerCase().match(/tomcat[^\d]*(\d+)(?:\.(\d+))?/);
    const derivedRuntime = m
      ? `Apache Tomcat v${m[1]}.${m[2] || '0'}`
      : (document.getElementById('input-tomcat-runtime')?.value || 'Apache Tomcat v11.0').trim();
    document.getElementById('input-tomcat-runtime').value = derivedRuntime;
    const tab = getActiveTab();
    if (tab && tab.inspection) {
      tab.inspection.detected_tomcat_path = clean;
    }
    await invoke('save_web_defaults', {
      tomcatRoot: clean,
      tomcatRuntimeName: derivedRuntime,
    }).catch(() => { });
    renderFooterUI(tab);
    if (tab && tab.projectPath) {
      await inspectWebProjectForTab(tab, tab.projectPath);
    }
    const modal = document.getElementById('modal-tomcat');
    if (refreshModalAfter || (modal && modal.style.display === 'flex')) {
      await refreshTomcatModal(clean, true);
    }
  };
  document.getElementById('btn-browse-tomcat').addEventListener('click', () => {
    void pickTomcatFolder(false);
  });
  document.getElementById('footer-tomcat-btn').addEventListener('click', () => {
    void openTomcatModal();
  });

  // Tomcat Modal handlers
  const closeTomcatModal = () => {
    document.getElementById('modal-tomcat').style.display = 'none';
  };
  document.getElementById('btn-close-modal-tomcat').addEventListener('click', closeTomcatModal);
  document.getElementById('modal-btn-close-tomcat').addEventListener('click', closeTomcatModal);
  document.getElementById('modal-btn-pick-tomcat-empty').addEventListener('click', () => {
    void pickTomcatFolder(true);
  });
  document.getElementById('modal-btn-browse-tomcat-inline').addEventListener('click', () => {
    void pickTomcatFolder(true);
  });
  document.getElementById('modal-btn-browse-tomcat').addEventListener('click', () => {
    void pickTomcatFolder(true);
  });
  document.getElementById('modal-btn-rescan-tomcat').addEventListener('click', () => {
    void refreshTomcatModal(null, false);
  });
  document.getElementById('modal-btn-run-tomcat').addEventListener('click', () => {
    void handleRunTomcat(true);
  });
  document.getElementById('modal-btn-activate-tc-users').addEventListener('click', async () => {
    if (!lastTomcatInspection || !lastTomcatInspection.tomcat_path) return;
    try {
      const msg = await invoke('activate_tomcat_users', {
        tomcatPath: lastTomcatInspection.tomcat_path,
      });
      await refreshTomcatModal(lastTomcatInspection.tomcat_path, false);
      const noticeEl = document.getElementById('modal-tomcat-notice');
      if (noticeEl) {
        noticeEl.style.display = 'block';
        noticeEl.textContent = msg;
      }
    } catch (err) {
      showAlert('Activate Users/Roles Error', escapeHtml(String(err)), '[X]');
    }
  });
  ['link-tomcat-manager', 'link-tomcat-host-manager'].forEach((id) => {
    const link = document.getElementById(id);
    if (link) {
      link.addEventListener('click', async (e) => {
        e.preventDefault();
        if (link.dataset.url) {
          await invoke('open_url_in_browser', { url: link.dataset.url }).catch((err) => {
            showAlert('Open Browser Error', escapeHtml(String(err)), '[X]');
          });
        }
      });
    }
  });
  document.getElementById('modal-btn-toggle-tc-pwd').addEventListener('click', () => {
    tomcatPasswordVisible = !tomcatPasswordVisible;
    if (lastTomcatInspection) renderTomcatModal(lastTomcatInspection);
  });
  document.getElementById('modal-btn-open-server-xml').addEventListener('click', async () => {
    const btn = document.getElementById('modal-btn-open-server-xml');
    if (btn && btn.dataset.filePath) {
      await invoke('open_file_in_text_editor', { path: btn.dataset.filePath });
    }
  });
  document.getElementById('modal-btn-open-tomcat-users').addEventListener('click', async () => {
    const btn = document.getElementById('modal-btn-open-tomcat-users');
    if (btn && btn.dataset.filePath) {
      await invoke('open_file_in_text_editor', { path: btn.dataset.filePath });
    }
  });

  document.getElementById('btn-open-stc-applog').addEventListener('click', () => {
    const tab = getActiveTab();
    if (!tab) return;
    if (tab.activePreviewKey === 'stclib_app_log') {
      void loadPreviewFileForTab(tab, 'stclib_app_log');
    } else {
      void switchPreviewKeyWithGuard(tab, 'stclib_app_log');
    }
  });

  // Clicking or focusing any Auto Config section switches File Preview to that full file
  const leftConfigPane = document.getElementById('left-config-pane');
  if (leftConfigPane) {
    const handleSectionSelect = (e) => {
      const sec = e.target.closest ? e.target.closest('.cfg-section[data-preview-key]') : null;
      if (!sec) return;
      const key = sec.dataset.previewKey;
      const tab = getActiveTab();
      if (tab && key && tab.activePreviewKey !== key) {
        void switchPreviewKeyWithGuard(tab, key);
      }
    };
    leftConfigPane.addEventListener('click', handleSectionSelect);
    leftConfigPane.addEventListener('focusin', handleSectionSelect);
  }

  // Clicking top file path inputs also focuses that file in File Preview
  [
    ['path-db', 'database_properties'],
    ['path-sso', 'ssoclient_properties'],
    ['path-log4j', 'stcliblog4j_properties'],
    ['path-webxml', 'web_xml'],
    ['path-proploc', 'propertie_location'],
    ['path-classpath', 'classpath_file'],
  ].forEach(([elId, key]) => {
    const el = document.getElementById(elId);
    if (el) {
      el.addEventListener('click', () => {
        const tab = getActiveTab();
        if (tab && tab.activePreviewKey !== key) {
          void switchPreviewKeyWithGuard(tab, key);
        }
      });
    }
  });

  // Inline File Editor events & direct Save
  const codeEditor = document.getElementById('code-editor-textarea');
  if (codeEditor) {
    codeEditor.addEventListener('input', () => {
      const tab = getActiveTab();
      if (!tab || !tab.previewEditable) return;
      tab.previewDraftContent = codeEditor.value;
      tab.previewDirty = codeEditor.value !== tab.previewOriginalContent;
      updateSaveReloadButtonsState(tab);
    });
    codeEditor.addEventListener('keydown', (e) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
        e.preventDefault();
        void saveActivePreviewFile();
      }
    });
  }

  document.getElementById('btn-save-active-file').addEventListener('click', () => {
    void saveActivePreviewFile();
  });
  document.getElementById('btn-reload-active-file').addEventListener('click', () => {
    void reloadActivePreviewFile();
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

  // Java Modal
  const closeJavaModal = () => {
    document.getElementById('modal-java').style.display = 'none';
  };
  document.getElementById('footer-java-btn').addEventListener('click', async () => {
    const tab = getActiveTab();
    await detectJavaForTab(tab);
    renderJavaModal((tab && tab.javaInfo) || globalJavaInfo);
    document.getElementById('modal-java').style.display = 'flex';
  });
  document.getElementById('btn-close-modal-java').addEventListener('click', closeJavaModal);
  document.getElementById('modal-btn-close-java').addEventListener('click', closeJavaModal);
  document.getElementById('modal-btn-redetect-java').addEventListener('click', async () => {
    const tab = getActiveTab();
    await detectJavaForTab(tab);
    renderJavaModal((tab && tab.javaInfo) || globalJavaInfo);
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
  void detectJavaForTab(getActiveTab());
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
