import { setupPreviewFont } from './preview-font.js';
import { needsPortalJavaPrompt, requestPortalJavaSource, setupPortalJavaModal, closePortalJavaModal } from './portal-java-modal.js';
import { configurationFileState, javaSourceConfigState, describeConfigStatus, configStatusEntries, renderConfigChecklist, configResultMessage, setupConfigChecklist } from './config-status.js';
import { renderEditorHighlights, setupEditorHighlights } from './editor-highlights.js';
import { openFileDiff, setupDiffModal, captureConfigBaselines, rememberOriginalContent, originalContent, resetConfigFile, resetAllConfigFiles } from './file-diff.js';
import { setupEnvironmentModals } from './environment-modals.js';
import { invoke } from './modal-loading.js';
import { listen } from '@tauri-apps/api/event';

const configHelp = {
  "database_properties": "Thi\u1ebft l\u1eadp k\u1ebft n\u1ed1i c\u01a1 s\u1edf d\u1eef li\u1ec7u c\u1ee7a project, g\u1ed3m server, database, user v\u00e0 m\u1eadt kh\u1ea9u.",
  "ssoclient_properties": "Thi\u1ebft l\u1eadp PortalDomain \u0111\u1ec3 \u1ee9ng d\u1ee5ng k\u1ebft n\u1ed1i SSO. Config gi\u1eef nguy\u00ean PortalContextPath. Ch\u1ecdn file \u0111\u1ec3 ch\u1ec9nh n\u1ed9i dung trong editor b\u00ean ph\u1ea3i.",
  "stcliblog4j_properties": "\u0110\u01b0a \u0111\u01b0\u1eddng d\u1eabn c\u00e1c file log v\u1ec1 th\u01b0 m\u1ee5c log \u0111\u01b0\u1ee3c ch\u1ecdn cho project.",
  "web_xml": "Thi\u1ebft l\u1eadp property-dir \u0111\u1ec3 \u1ee9ng d\u1ee5ng \u0111\u1ecdc \u0111\u00fang th\u01b0 m\u1ee5c properties tr\u00ean m\u00e1y hi\u1ec7n t\u1ea1i.",
  "propertie_location": "C\u1eadp nh\u1eadt v\u1ecb tr\u00ed th\u01b0 m\u1ee5c properties m\u00e0 th\u01b0 vi\u1ec7n \u1ee9ng d\u1ee5ng s\u1eed d\u1ee5ng.",
  "classpath_file": "Thi\u1ebft l\u1eadp Tomcat runtime v\u00e0 \u0111\u1ed3ng b\u1ed9 th\u01b0 vi\u1ec7n WEB-INF/lib v\u00e0o Eclipse classpath.",
  ".project": "B\u1ed5 sung JavaScript nature cho project portal trong Eclipse.",
  "ssoserver.properties": "C\u1eadp nh\u1eadt SsoServerUrl theo PortalDomain. Gi\u1eef c\u1ea5u h\u00ecnh PDA hi\u1ec7n c\u00f3.",
  "FunctionGroupDao.java": "\u0110\u1ed5i \u0111\u1ecba ch\u1ec9 ngu\u1ed3n trong URL nh\u00f3m ch\u1ee9c n\u0103ng sang host v\u00e0 port c\u1ee7a PortalDomain.",
  "BizmenuAction.java": "\u0110\u1ed5i \u0111\u1ecba ch\u1ec9 ngu\u1ed3n trong c\u00e1c link menu nghi\u1ec7p v\u1ee5 sang host v\u00e0 port c\u1ee7a PortalDomain.",
  "PortalmainAction.java": "\u0110\u1ed5i \u0111\u1ecba ch\u1ec9 ngu\u1ed3n trong c\u00e1c link menu ch\u00ednh c\u1ee7a portal sang host v\u00e0 port c\u1ee7a PortalDomain.",
  "PortalMainDao.java": "\u0110\u1ed5i \u0111\u1ecba ch\u1ec9 ngu\u1ed3n trong URL_TX c\u1ee7a portal sang host v\u00e0 port c\u1ee7a PortalDomain.",
  "CreateUserAllUrlDao.java": "\u0110\u1ed3ng b\u1ed9 host v\u00e0 port trong DOMAIN_URL_TX \u0111\u1ec3 \u0111\u1ed1i chi\u1ebfu URL v\u00e0 quy\u1ec1n truy c\u1eadp SSO."
};

let projectTabs = [];
let activeTabId = null;
let tabCounter = 0;
let draggingTabId = null;
const WORKSPACE_STORAGE_KEY = 'web-helper.workspaces.v1';
let workspacesState = { activeWorkspaceId: 'ws_default', workspaces: [] };
let historyListCache = [];
let globalJavaInfo = null;
let globalAntInfo = null;
let lastTomcatInspection = null;
let selectedTomcatPath = null;
let tomcatUrlDirty = false;
let tomcatSavedTab = null;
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
    antInfo: globalAntInfo,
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
    previewEncoding: null,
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

function getActiveWorkspace() {
  if (!workspacesState.workspaces.length) return null;
  return (
    workspacesState.workspaces.find((ws) => ws.id === workspacesState.activeWorkspaceId) ||
    workspacesState.workspaces[0]
  );
}

function saveWorkspacesToStorage() {
  try {
    localStorage.setItem(WORKSPACE_STORAGE_KEY, JSON.stringify(workspacesState));
  } catch (err) {
    console.error('Failed to save workspaces:', err);
  }
}

function loadWorkspacesFromStorage(fallbackTabs = [], fallbackActiveIdx = 0) {
  try {
    const raw = localStorage.getItem(WORKSPACE_STORAGE_KEY);
    if (raw) {
      const parsed = JSON.parse(raw);
      if (parsed && Array.isArray(parsed.workspaces) && parsed.workspaces.length > 0) {
        const sanitized = parsed.workspaces
          .filter((ws) => ws && typeof ws.id === 'string' && typeof ws.name === 'string' && ws.name.trim())
          .map((ws) => ({
            id: ws.id,
            name: ws.name.trim(),
            openTabs: Array.isArray(ws.openTabs) ? ws.openTabs.filter((p) => typeof p === 'string' && p.trim()) : [],
            activeTabIndex: Number.isInteger(ws.activeTabIndex) && ws.activeTabIndex >= 0 ? ws.activeTabIndex : 0,
          }));
        if (sanitized.length > 0) {
          const activeExists = sanitized.some((ws) => ws.id === parsed.activeWorkspaceId);
          workspacesState = {
            activeWorkspaceId: activeExists ? parsed.activeWorkspaceId : sanitized[0].id,
            workspaces: sanitized,
          };
          return;
        }
      }
    }
  } catch (err) {
    console.error('Failed to load workspaces:', err);
  }
  const cleanFallback = Array.isArray(fallbackTabs) ? fallbackTabs.filter((p) => typeof p === 'string' && p.trim()) : [];
  const safeIdx = cleanFallback.length ? Math.min(Math.max(0, fallbackActiveIdx || 0), cleanFallback.length - 1) : 0;
  workspacesState = {
    activeWorkspaceId: 'ws_default',
    workspaces: [
      {
        id: 'ws_default',
        name: 'Default',
        openTabs: cleanFallback,
        activeTabIndex: safeIdx,
      },
    ],
  };
  saveWorkspacesToStorage();
}

function renderWorkspaceButton() {
  const ws = getActiveWorkspace();
  const labelEl = document.getElementById('workspace-name-label');
  const btnEl = document.getElementById('btn-workspace-switcher');
  const name = ws ? ws.name : 'Default';
  if (labelEl) labelEl.textContent = name;
  if (btnEl) btnEl.title = `Workspace: ${name} (b\u1ea5m \u0111\u1ec3 ch\u1ecdn ho\u1eb7c t\u1ea1o m\u1edbi)`;
}

function syncCurrentTabsIntoActiveWorkspace() {
  const ws = getActiveWorkspace();
  if (!ws) return;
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
  ws.openTabs = openTabs;
  ws.activeTabIndex = activeIdx >= 0 ? activeIdx : 0;
  saveWorkspacesToStorage();
}

function renderWorkspaceModal() {
  const listEl = document.getElementById('workspace-list');
  if (!listEl) return;
  listEl.replaceChildren();
  const activeWs = getActiveWorkspace();
  const canDelete = workspacesState.workspaces.length > 1;

  workspacesState.workspaces.forEach((ws) => {
    const isActive = activeWs && ws.id === activeWs.id;
    const row = document.createElement('div');
    row.className = `workspace-item-row${isActive ? ' active' : ''}`;

    const info = document.createElement('div');
    info.className = 'workspace-item-info';

    const nameRow = document.createElement('div');
    nameRow.className = 'workspace-item-name';
    const nameText = document.createElement('span');
    nameText.textContent = ws.name;
    nameRow.appendChild(nameText);
    if (isActive) {
      const badge = document.createElement('span');
      badge.className = 'badge badge-green';
      badge.textContent = 'ACTIVE';
      nameRow.appendChild(badge);
    }

    const meta = document.createElement('div');
    meta.className = 'workspace-item-meta';
    const count = isActive
      ? projectTabs.filter((t) => (t.projectPath || '').trim()).length
      : (ws.openTabs || []).length;
    meta.textContent = `${count} tab(s)`;

    info.append(nameRow, meta);

    const actions = document.createElement('div');
    actions.className = 'workspace-item-actions';

    const selectBtn = document.createElement('button');
    selectBtn.type = 'button';
    selectBtn.className = 'win95-btn btn-xs';
    selectBtn.textContent = isActive ? 'Current' : 'Select';
    selectBtn.disabled = !!isActive;
    selectBtn.addEventListener('click', (e) => {
      e.stopPropagation();
      void switchWorkspace(ws.id);
    });

    const delBtn = document.createElement('button');
    delBtn.type = 'button';
    delBtn.className = 'win95-btn btn-xs';
    delBtn.textContent = 'Delete';
    delBtn.disabled = !canDelete;
    delBtn.title = canDelete ? `X\u00f3a workspace "${ws.name}"` : 'Kh\u00f4ng th\u1ec3 x\u00f3a workspace duy nh\u1ea5t';
    delBtn.addEventListener('click', (e) => {
      e.stopPropagation();
      void deleteWorkspace(ws.id);
    });

    actions.append(selectBtn, delBtn);
    row.append(info, actions);
    row.addEventListener('click', () => {
      void switchWorkspace(ws.id);
    });
    listEl.appendChild(row);
  });
}

function openWorkspaceModal() {
  const modal = document.getElementById('modal-workspace');
  const errEl = document.getElementById('workspace-modal-error');
  const input = document.getElementById('input-new-workspace-name');
  if (!modal) return;
  if (errEl) errEl.textContent = '';
  if (input) input.value = '';
  renderWorkspaceModal();
  modal.style.display = 'flex';
  if (input) input.focus();
}

function closeWorkspaceModal() {
  const modal = document.getElementById('modal-workspace');
  if (modal) modal.style.display = 'none';
}

async function switchWorkspace(workspaceId) {
  if (workspaceId === workspacesState.activeWorkspaceId) {
    closeWorkspaceModal();
    return;
  }
  const target = workspacesState.workspaces.find((ws) => ws.id === workspaceId);
  if (!target) return;

  if (projectTabs.some((t) => t.previewDirty)) {
    const ok = window.confirm('B\u1ea1n c\u00f3 thay \u0111\u1ed5i ch\u01b0a l\u01b0u trong workspace hi\u1ec7n t\u1ea1i. V\u1eabn chuy\u1ec3n workspace?');
    if (!ok) return;
  }

  syncCurrentTabsIntoActiveWorkspace();
  workspacesState.activeWorkspaceId = target.id;
  saveWorkspacesToStorage();

  const savedPaths = Array.isArray(target.openTabs)
    ? target.openTabs.filter((p) => typeof p === 'string' && p.trim())
    : [];
  if (savedPaths.length > 0) {
    projectTabs = savedPaths.map((p) => createTabState(p));
    const idx = Math.min(Math.max(0, target.activeTabIndex || 0), projectTabs.length - 1);
    activeTabId = projectTabs[idx].id;
  } else {
    const emptyTab = createTabState('');
    projectTabs = [emptyTab];
    activeTabId = emptyTab.id;
  }

  renderWorkspaceButton();
  renderTabsBar();
  syncUIToActiveTab();
  closeWorkspaceModal();
  void persistTabsState();

  const activeTab = getActiveTab();
  if (activeTab && activeTab.projectPath) {
    await inspectWebProjectForTab(activeTab, activeTab.projectPath);
  }
}

async function createWorkspace(rawName) {
  const errEl = document.getElementById('workspace-modal-error');
  const name = String(rawName || '').trim();
  if (!name) {
    if (errEl) errEl.textContent = 'Vui l\u00f2ng nh\u1eadp t\u00ean workspace.';
    return;
  }
  const dup = workspacesState.workspaces.some((ws) => ws.name.toLowerCase() === name.toLowerCase());
  if (dup) {
    if (errEl) errEl.textContent = `Workspace "${name}" \u0111\u00e3 t\u1ed3n t\u1ea1i.`;
    return;
  }
  if (errEl) errEl.textContent = '';

  const ws = {
    id: 'ws_' + Date.now(),
    name,
    openTabs: [],
    activeTabIndex: 0,
  };
  workspacesState.workspaces.push(ws);
  saveWorkspacesToStorage();
  await switchWorkspace(ws.id);
}

async function deleteWorkspace(workspaceId) {
  if (workspacesState.workspaces.length <= 1) return;
  const target = workspacesState.workspaces.find((ws) => ws.id === workspaceId);
  if (!target) return;
  const ok = window.confirm(`X\u00f3a workspace "${target.name}"?`);
  if (!ok) return;

  const wasActive = workspacesState.activeWorkspaceId === workspaceId;
  workspacesState.workspaces = workspacesState.workspaces.filter((ws) => ws.id !== workspaceId);
  saveWorkspacesToStorage();

  if (wasActive) {
    const nextWs = workspacesState.workspaces[0];
    workspacesState.activeWorkspaceId = '';
    await switchWorkspace(nextWs.id);
  } else {
    renderWorkspaceModal();
  }
}

async function persistTabsState() {
  try {
    syncCurrentTabsIntoActiveWorkspace();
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

function clearTabDragIndicators() {
  document.querySelectorAll('#project-tabs-list .project-tab').forEach((el) => {
    el.classList.remove('drag-over-left', 'drag-over-right');
  });
}

function renderTabsBar() {
  const listEl = document.getElementById('project-tabs-list');
  if (!listEl) return;
  listEl.innerHTML = '';

  projectTabs.forEach((tab) => {
    const hasClose = projectTabs.length > 1;
    const tabDiv = document.createElement('div');
    tabDiv.className = `project-tab${tab.id === activeTabId ? ' active' : ''}${hasClose ? ' has-close' : ''}`;
    tabDiv.title = tab.projectPath || 'Empty project tab';
    tabDiv.draggable = true;
    tabDiv.dataset.tabId = tab.id;

    const titleSpan = document.createElement('span');
    titleSpan.className = 'project-tab-title';
    titleSpan.textContent = tab.projectPath ? getFolderLeafName(tab.projectPath) : 'New Tab';
    tabDiv.appendChild(titleSpan);

    if (hasClose) {
      const closeBtn = document.createElement('button');
      closeBtn.type = 'button';
      closeBtn.className = 'project-tab-close';
      closeBtn.textContent = 'x';
      closeBtn.title = 'Close tab';
      closeBtn.draggable = false;
      closeBtn.addEventListener('click', (e) => {
        e.stopPropagation();
        closeTab(tab.id);
      });
      tabDiv.appendChild(closeBtn);
    }

    tabDiv.addEventListener('click', () => {
      switchToTab(tab.id);
    });

    tabDiv.addEventListener('dragstart', (e) => {
      if (e.target && e.target.closest && e.target.closest('.project-tab-close')) {
        e.preventDefault();
        return;
      }
      draggingTabId = tab.id;
      tabDiv.classList.add('dragging');
      if (e.dataTransfer) {
        e.dataTransfer.effectAllowed = 'move';
        e.dataTransfer.setData('text/plain', tab.id);
      }
    });

    tabDiv.addEventListener('dragover', (e) => {
      if (!draggingTabId || draggingTabId === tab.id) return;
      e.preventDefault();
      if (e.dataTransfer) e.dataTransfer.dropEffect = 'move';
      clearTabDragIndicators();
      const rect = tabDiv.getBoundingClientRect();
      const insertAfter = e.clientX > rect.left + rect.width / 2;
      tabDiv.classList.add(insertAfter ? 'drag-over-right' : 'drag-over-left');
    });

    tabDiv.addEventListener('dragleave', () => {
      tabDiv.classList.remove('drag-over-left', 'drag-over-right');
    });

    tabDiv.addEventListener('drop', (e) => {
      e.preventDefault();
      const sourceId = draggingTabId || (e.dataTransfer ? e.dataTransfer.getData('text/plain') : '');
      const rect = tabDiv.getBoundingClientRect();
      const insertAfter = e.clientX > rect.left + rect.width / 2;
      clearTabDragIndicators();
      if (!sourceId || sourceId === tab.id) return;

      const fromIdx = projectTabs.findIndex((t) => t.id === sourceId);
      if (fromIdx < 0) return;
      const [movedTab] = projectTabs.splice(fromIdx, 1);
      const targetIdx = projectTabs.findIndex((t) => t.id === tab.id);
      if (targetIdx < 0) {
        projectTabs.push(movedTab);
      } else {
        const destIdx = insertAfter ? targetIdx + 1 : targetIdx;
        projectTabs.splice(destIdx, 0, movedTab);
      }
      renderTabsBar();
      void persistTabsState();
    });

    tabDiv.addEventListener('dragend', () => {
      draggingTabId = null;
      tabDiv.classList.remove('dragging');
      clearTabDragIndicators();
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
    delBtn.setAttribute('aria-label', 'Remove from history');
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

function updateResetButtons(tab) {
  if (tab?.id !== activeTabId) return;
  document.getElementById('btn-reset-all').disabled = !tab?.inspection?.is_valid_directory || !!tab.configAction;
  document.querySelectorAll('#left-config-pane .btn-cfg-reset').forEach(button => {
    const key = button.dataset.configKey;
    const file = key.startsWith('portal_') ? tab?.inspection?.portal_files?.[Number(key.slice(7))] : tab?.inspection?.[key];
    button.disabled = !!tab?.configAction || !file?.found || originalContent(tab, file.path) === undefined;
  });
}

async function resetAllConfiguration() {
  const tab = getActiveTab();
  if (!tab?.inspection?.is_valid_directory || tab.configAction) return;
  const previewKey = tab.activePreviewKey;
  tab.configAction = true;
  document.querySelectorAll('#btn-auto-config, #btn-reset-all, #left-config-pane .btn-cfg-single, #left-config-pane .btn-cfg-sync, #left-config-pane .btn-cfg-compile, #left-config-pane .btn-cfg-reset').forEach(button => { button.disabled = true; });
  const button = document.getElementById('btn-reset-all');
  button.textContent = 'Resetting...';
  try {
    const result = await resetAllConfigFiles(tab);
    await inspectWebProjectForTab(tab, tab.projectPath);
    if (tab.id === activeTabId) await loadPreviewFileForTab(tab, previewKey);
    const lines = [
      'Restored ' + result.restored.length + ' file(s).',
      'Already original: ' + result.unchanged.length + ' file(s).',
    ];
    if (result.unavailable.length) lines.push('No original snapshot in this session: ' + result.unavailable.join(', '));
    if (result.failed.length) lines.push(...result.failed.map(file => 'Failed: ' + file.path + ' - ' + file.error));
    const message = lines.join('\n');
    appendTabLog(tab, 'Reset All: ' + message);
    tab.footerStatus = 'Reset All: ' + result.restored.length + ' restored, ' + result.failed.length + ' failed';
    showAlert('Reset All', escapeHtml(message).replace(/\n/g, '<br>'), result.failed.length ? '[!]' : '[OK]');
  } catch (error) { showAlert('Reset All', escapeHtml(String(error)), '[X]'); }
  finally {
    tab.configAction = false;
    button.textContent = 'Reset All';
    if (tab.id === activeTabId) syncUIToActiveTab();
  }
}

async function resetConfiguration(key) {
  const tab = getActiveTab();
  if (!tab || tab.configAction) return;
  tab.configAction = true;
  syncUIToActiveTab();
  try {
    await resetConfigFile(tab, key);
    await inspectWebProjectForTab(tab, tab.projectPath);
    await loadPreviewFileForTab(tab, key);
    appendTabLog(tab, 'Reset file to its original content: ' + key);
  } catch (error) {
    await inspectWebProjectForTab(tab, tab.projectPath);
    showAlert('Reset', escapeHtml(String(error)), '[X]');
  } finally {
    tab.configAction = false;
    if (tab.id === activeTabId) syncUIToActiveTab();
  }
}

function setStatusBadge(el, statusText, badgeClass) {
  if (!el) return;
  el.textContent = statusText;
  el.className = `badge ${badgeClass}`;
}

function renderFilePathRows(tab) {
  document.querySelectorAll('#left-config-pane .cfg-section[data-preview-key]').forEach(section => {
    if (!section.dataset.previewKey.startsWith('portal_')) section.title = configHelp[section.dataset.previewKey] || '';
  });
  document.querySelectorAll('#left-config-pane .cfg-section[data-preview-key^="portal_"]').forEach(section => section.remove());
  const portalPanel = document.getElementById('portal-config-files');
  const portalFiles = tab?.inspection?.portal_files || [];
  portalPanel.innerHTML = portalFiles.map((file, index) => {
    const name = (file.path || file.expected_path).split(/[\\/]/).pop();
    const key = 'portal_' + index;
    if (name.toLowerCase() === 'ssoserver.properties' && !file.found) return '';
    const isJava = name.toLowerCase().endsWith('.java');
    const helpText = configHelp[name] || Object.entries(configHelp).find(([k]) => k.toLowerCase() === name.toLowerCase())?.[1];
    const compileBtn = isJava
      ? '<button type="button" class="win95-btn btn-xs btn-cfg-compile" data-config-key="' + key + '" title="Compile ' + escapeHtml(name) + '"' + (file.found ? '' : ' disabled') + '>Compile</button>'
      : '';
    const javaCfgBadge = isJava
      ? '<span class="badge cfg-java-config-badge ' + (file.found ? (!file.needs_fix ? 'badge-green' : 'badge-yellow') : 'badge-gray') + '"' + (file.found ? '' : ' style="display:none;"') + '>' + (!file.needs_fix ? 'OK CONFIG' : 'NEED CONFIG') + '</span>'
      : '';
    return '<div class="cfg-section" data-preview-key="' + key + '" tabindex="0" title="' + escapeHtml(helpText || 'C\u1ea5u h\u00ecnh file portal theo PortalDomain hi\u1ec7n t\u1ea1i.') + '">' +
      '<div class="cfg-section-header"><span>' + escapeHtml(name) + '</span><div class="legend-actions">' +
      '<button type="button" class="win95-btn btn-xs btn-cfg-single" data-config-key="' + key + '" title="Config ' + escapeHtml(name) + '"' + (file.found ? '' : ' disabled') + '>Config</button>' +
      compileBtn +
      '<button type="button" class="win95-btn btn-xs btn-cfg-reset" data-config-key="' + key + '" title="Restore the original file content from this session">Reset</button>' +
      javaCfgBadge +
      '<span class="badge cfg-status-badge ' + getFileBadgeClass(file) + '">' + escapeHtml(file.status) + '</span></div></div>' +
      '</div>';
  }).join('');
  const serverIndex = portalFiles.findIndex(file => file.found && /[\\/]ssoserver\.properties$/i.test(file.path || file.expected_path));
  if (serverIndex >= 0) {
    const serverCard = portalPanel.querySelector('[data-preview-key="portal_' + serverIndex + '"]');
    document.querySelector('[data-preview-key="ssoclient_properties"]').after(serverCard);
  }
  const proplocSection = document.querySelector('#left-config-pane [data-preview-key="propertie_location"]');
  proplocSection.hidden = !!tab?.inspection && !tab.inspection.propertie_location?.found;
  let visibleIndex = 0;
  document.querySelectorAll('#left-config-pane .cfg-section[data-preview-key]').forEach(section => {
    if (section.hidden) return;
    const index = visibleIndex++;

    section.querySelectorAll('.cfg-file-path').forEach(path => path.remove());
    section.tabIndex = 0;
    const label = section.querySelector('.cfg-section-header > span');
    const entry = configStatusEntries(tab?.inspection).find(item => item.key === section.dataset.previewKey);
    if (label) label.textContent = (index + 1) + '. ' + (entry?.name || label.textContent.replace(/^\d+\.\s*/, ''));
  });
  document.getElementById('config-settings-title').textContent = 'Auto Config Settings (' + visibleIndex + ' Files)';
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

async function refreshConfigurationContents(tab) {
  const inspection = tab.inspection;
  const contents = await Promise.all(configStatusEntries(inspection).filter(entry => entry.file?.found && entry.file.path).map(async entry => {
    try {
      const content = await invoke('read_text_file', { path: entry.file.path });
      const original = await invoke('original_config_file', { path: entry.file.path });
      tab.configBaselines ||= new Map();
      tab.configBaselines.set(entry.file.path.replace(/\\/g, '/').toLowerCase(), original);
      return [entry.key, content];
    }
    catch { return [entry.key, undefined]; }
  }));
  if (tab.inspection === inspection) tab.configContents = Object.fromEntries(contents);
}

function renderConfigurationBadges(tab) {
  document.querySelectorAll('#left-config-pane .cfg-section[data-preview-key]').forEach(section => {
    const key = section.dataset.previewKey;
    const state = configurationFileState(tab, key);
    setStatusBadge(section.querySelector('.cfg-status-badge') || section.querySelector('.badge:last-child'), state.text, state.color);
    const javaCfgEl = section.querySelector('.cfg-java-config-badge');
    if (javaCfgEl) {
      const cfgState = javaSourceConfigState(tab, key);
      if (cfgState) {
        javaCfgEl.style.display = 'inline-block';
        setStatusBadge(javaCfgEl, cfgState.text, cfgState.color);
      } else {
        javaCfgEl.style.display = 'none';
      }
    }
  });
}

function renderDatabaseConfigStatusBadge(tab) {
  renderConfigurationBadges(tab);
  if (tab?.activePreviewKey === 'database_properties') renderConfigChecklist(tab.inspection, tab.activePreviewKey, tab.previewDraftContent, tab);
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
  if (ssoCtx) ssoCtx.value = insp.current_portal_context_path || '';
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
  if (tomcatRoot) tomcatRoot.value = selectedTomcatPath || insp.detected_tomcat_path || '';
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

  renderDatabaseConfigStatusBadge(tab);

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

function formatShortAntLabel(rawVersion) {
  if (!rawVersion) return 'Available';
  const m = String(rawVersion).match(/version\s+([^\s]+)/i);
  return m && m[1] ? `Ant ${m[1]}` : String(rawVersion);
}

function renderFooterUI(tab) {
  const gitField = document.getElementById('footer-git-field');
  const gitVal = document.getElementById('footer-git-val');
  const javaBtn = document.getElementById('footer-java-btn');
  const javaVal = document.getElementById('footer-java-val');
  const antField = document.getElementById('footer-ant-field');
  const antVal = document.getElementById('footer-ant-val');
  const tomcatBtn = document.getElementById('footer-tomcat-btn');
  const tomcatVal = document.getElementById('footer-tomcat-val');
  const dbVal = document.getElementById('footer-db-val');
  const dbBtn = document.getElementById('footer-db-btn');
  const statusEl = document.getElementById('footer-status-text');

  const insp = tab && tab.inspection;
  if (gitVal) {
    const branch = insp && insp.is_valid_directory && insp.git_branch ? insp.git_branch : '';
    gitVal.textContent = branch || '-';
    if (gitField) {
      gitField.title = branch ? `Git branch: ${branch} (read-only)` : 'No Git repository detected (read-only)';
    }
  }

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

  const antScan = tab && tab.antScan;
  const antEnv = (tab && tab.antInfo) || globalAntInfo;
  if (antVal) {
    const hasAntScan = !!(antScan && typeof antScan.ant_available === 'boolean');
    const available = hasAntScan ? antScan.ant_available : (antEnv && antEnv.available);
    const rawVer = (hasAntScan ? antScan.ant_version : null) || (antEnv && antEnv.version) || null;
    if (!antEnv && !hasAntScan) {
      antVal.textContent = 'Detecting...';
      setFooterPillState(antField, 'warn');
      if (antField) antField.title = 'Detecting Apache Ant environment...';
    } else if (!available) {
      antVal.textContent = 'Not found';
      setFooterPillState(antField, 'err');
      if (antField) antField.title = 'Apache Ant not found in PATH or ANT_HOME';
    } else {
      const label = (antEnv && antEnv.short_label) || formatShortAntLabel(rawVer);
      antVal.textContent = label;
      setFooterPillState(antField, 'ok');
      if (antField) {
        const lines = [`Apache Ant: ${rawVer || label}`];
        if (antEnv && antEnv.ant_home) lines.push(`ANT_HOME: ${antEnv.ant_home}`);
        if (antScan && antScan.build_xml_path) lines.push(`build.xml: ${antScan.build_xml_path}`);
        if (antScan && Array.isArray(antScan.ant_targets) && antScan.ant_targets.length > 0) {
          lines.push(`Targets: ${antScan.ant_targets.join(', ')}`);
        }
        antField.title = lines.join('\n');
      }
    }
  }

  const tcPath = getCurrentTomcatPathForAction() || '';
  if (tomcatVal) {
    if (!tcPath) {
      tomcatVal.textContent = 'Not found';
      setFooterPillState(tomcatBtn, 'err');
      if (tomcatBtn) tomcatBtn.title = 'Apache Tomcat not found - click to select folder';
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
        dbBtn.title = 'No valid Web project opened - cannot test Database connection';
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
          'Database configuration missing or incomplete - cannot test connection';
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
  tab.previewEncoding = null;

  if (tab.activePreviewKey === 'activity_log') {
    tab.previewFilePath = '';
    tab.previewEditable = false;
    tab.previewOriginalContent = '';
    tab.previewDraftContent = '';
    if (tab.id === activeTabId) renderPreviewPane(tab);
    return;
  }

  const insp = tab.inspection;
  const st = tab.activePreviewKey.startsWith('portal_') ? insp?.portal_files?.[Number(tab.activePreviewKey.slice(7))] : (insp ? insp[tab.activePreviewKey] : null);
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
    const detectedEncoding = await invoke('detect_file_encoding', { path: st.path }).catch(() => null);
    rememberOriginalContent(tab, st.path, content);
    updateResetButtons(tab);
    tab.configContents ||= {};
    tab.configContents[tab.activePreviewKey] = content;
    tab.previewOriginalContent = content;
    tab.previewDraftContent = content;
    tab.previewContent = content;
    tab.previewEncoding = detectedEncoding;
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

function encodingDisplayLabel(encoding) {
  if (encoding === 'utf-8') return 'UTF-8';
  if (encoding === 'shift-jis') return 'Shift-JIS';
  if (encoding === 'ms932') return 'MS932';
  return '-';
}

function renderEncodingToolbar(tab) {
  const statusEl = document.getElementById('preview-encoding-current');
  const canConvert = !!(
    tab &&
    tab.previewEditable &&
    tab.previewFilePath &&
    tab.activePreviewKey !== 'activity_log' &&
    tab.activePreviewKey !== 'stclib_app_log'
  );
  if (statusEl) {
    statusEl.textContent = canConvert
      ? `Detected: ${encodingDisplayLabel(tab.previewEncoding)}`
      : 'Detected: -';
  }
  document.querySelectorAll('#preview-encoding-buttons .btn-file-encoding').forEach((btn) => {
    const enc = btn.dataset.encoding;
    const isCurrent = canConvert && enc === tab.previewEncoding;
    btn.classList.toggle('is-current-encoding', isCurrent);
    btn.disabled = !canConvert || isCurrent || !!tab.configAction;
  });
}

async function convertActiveFileEncoding(targetEncoding, triggerBtn = null) {
  const tab = getActiveTab();
  if (
    !tab ||
    !tab.previewEditable ||
    !tab.previewFilePath ||
    tab.activePreviewKey === 'activity_log' ||
    tab.activePreviewKey === 'stclib_app_log' ||
    tab.configAction
  ) {
    return;
  }
  if (!targetEncoding || targetEncoding === tab.previewEncoding) return;

  tab.configAction = true;
  const origText = triggerBtn ? triggerBtn.textContent : encodingDisplayLabel(targetEncoding);
  renderEncodingToolbar(tab);
  try {
    if (triggerBtn) triggerBtn.textContent = 'Converting...';
    const converted = await invoke('convert_file_encoding', {
      path: tab.previewFilePath,
      targetEncoding,
      content: tab.previewDraftContent,
    });
    const label = encodingDisplayLabel(converted);
    await loadPreviewFileForTab(tab, tab.activePreviewKey);
    tab.footerStatus = `Converted to ${label} (${formatCurrentTime()})`;
    appendTabLog(tab, `Converted '${tab.previewFilePath}' to ${label}`);
    if (tab.id === activeTabId) renderFooterUI(tab);
    showAlert(
      'Convert Encoding',
      escapeHtml(`Converted file to ${label}:\n${tab.previewFilePath}`).replace(/\n/g, '<br>'),
      '[OK]'
    );
  } catch (err) {
    appendTabLog(tab, `Convert Encoding Error: ${err}`);
    showAlert('Convert Encoding Error', escapeHtml(String(err)), '[X]');
  } finally {
    if (triggerBtn) triggerBtn.textContent = origText;
    tab.configAction = false;
    if (tab.id === activeTabId) renderEncodingToolbar(tab);
  }
}

function updateSaveReloadButtonsState(tab) {
  renderConfigChecklist(tab?.inspection, tab?.activePreviewKey, tab?.previewDraftContent, tab);
  renderConfigurationBadges(tab);
  renderEditorHighlights(tab);
  renderEncodingToolbar(tab);
  const titleEl = document.getElementById('preview-pane-title');
  const saveBtn = document.getElementById('btn-save-active-file');
  const openLogBtn = document.getElementById('btn-open-stc-applog');
  const key = (tab && tab.activePreviewKey) || 'database_properties';
  document.getElementById('btn-view-diff').disabled = !(tab?.previewEditable && tab?.previewFilePath && key !== 'activity_log');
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
  const st = key.startsWith('portal_') ? insp?.portal_files?.[Number(key.slice(7))] : (insp ? insp[key] : null);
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
      await refreshConfigurationContents(tab);
      if (inspection?.is_valid_directory) await captureConfigBaselines(tab, null);
      tab.dbInfo = dbInfo;
      syncUIToActiveTab();
      if (savedKey === 'database_properties') {
        if (dbInfo && dbInfo.found && dbInfo.effective_server) {
          void autoTestDatabaseForTab(tab);
        } else {
          tab.dbConnStatus = 'failed';
          tab.dbConnMessage =
            (dbInfo && dbInfo.warning_message) ||
            'database.properties incomplete - cannot test DB connection.';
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
  if (autoBtn) autoBtn.disabled = !hasValid || !!tab.configAction;
  document.querySelectorAll('#left-config-pane .btn-cfg-single').forEach((b) => {
    const key = b.dataset.configKey;
    b.disabled = !hasValid || !!tab.configAction || (key?.startsWith('portal_') && !tab.inspection?.portal_files?.[Number(key.slice(7))]?.found);
  });
  const syncDbBtn = document.getElementById('btn-sync-db-config');
  if (syncDbBtn) syncDbBtn.disabled = !hasValid || !!tab.configAction;

  updateResetButtons(tab);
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
      i.classpath_file.needs_fix || (i.portal_files || []).some(file => file.needs_fix);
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

async function detectAntForTab(tab) {
  try {
    const info = await invoke('detect_ant_env');
    globalAntInfo = info;
    if (tab) tab.antInfo = info;
  } catch (err) {
    console.error('detect_ant_env error:', err);
    const fallback = {
      available: false,
      version: null,
      short_label: 'Not found',
      ant_home: null,
    };
    globalAntInfo = fallback;
    if (tab) tab.antInfo = fallback;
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
          ? 'database.properties missing or incomplete - cannot test DB connection.'
          : '');
      if (tab.id === activeTabId) {
        renderDatabaseConfigStatusBadge(tab);
        renderFooterUI(tab);
      }
    }
    return null;
  }

  const seq = (tab.dbConnSeq || 0) + 1;
  tab.dbConnSeq = seq;
  tab.dbConnStatus = 'testing';
  tab.dbConnMessage = 'Testing database connection...';
  if (tab.id === activeTabId) {
    renderDatabaseConfigStatusBadge(tab);
    renderFooterUI(tab);
  }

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
    if (tab.id === activeTabId) {
      renderDatabaseConfigStatusBadge(tab);
      renderFooterUI(tab);
    }
    return res;
  } catch (err) {
    if (tab.dbConnSeq !== seq) return null;
    tab.dbConnStatus = 'failed';
    tab.dbConnMessage = String(err);
    if (tab.id === activeTabId) {
      renderDatabaseConfigStatusBadge(tab);
      renderFooterUI(tab);
    }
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
  tab.checkingConfig = true;
  tab.configContents = {};
  tab.previewDirty = false;
  tab.dbConnSeq = (tab.dbConnSeq || 0) + 1;
  tab.dbConnStatus = 'idle';
  tab.dbConnMessage = '';
  if (tab.id === activeTabId) renderConfigurationBadges(tab);
  renderTabsBar();
  if (tab.id === activeTabId) renderFooterUI(tab);

  try {
    const [inspection, dbInfo] = await Promise.all([
      invoke('inspect_web_project', { projectPath: rawPath }),
      invoke('inspect_database_config', { projectPath: rawPath }).catch(() => null),
    ]);
    if (tab.requestSeq !== seq) return;

    tab.inspection = inspection;
    await refreshConfigurationContents(tab);
    if (tab.requestSeq !== seq) return;
    if (inspection && inspection.project_path) {
      tab.projectPath = inspection.project_path;
      tab.projectPathKey = normalizeProjectKeyLocal(inspection.project_path);
    }
    tab.checkingConfig = false;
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
        await autoTestDatabaseForTab(tab);
      } else {
        tab.dbConnStatus = 'failed';
        tab.dbConnMessage =
          (dbInfo && dbInfo.warning_message) ||
          'database.properties missing or incomplete - cannot test DB connection.';
        if (tab.id === activeTabId) renderFooterUI(tab);
      }
    }
  } catch (err) {
    if (tab.requestSeq !== seq) return;
    tab.checkingConfig = false;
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

async function applyAutoConfigForActiveTab(targetKey = null, triggerBtn = null) {
  const tab = getActiveTab();
  if (!tab || !tab.projectPath) {
    showAlert('Auto Config', 'Please select a Web project directory first.', '[!]');
    return;
  }

  if (tab.configAction) return;
  tab.configAction = true;
  const isSingle = !!targetKey;
  const btn = triggerBtn || document.getElementById('btn-auto-config');
  const origText = btn ? btn.textContent : '';
  document.querySelectorAll('#btn-auto-config, #btn-reset-all, #left-config-pane .btn-cfg-single, #left-config-pane .btn-cfg-sync, #left-config-pane .btn-cfg-compile, #left-config-pane .btn-cfg-reset').forEach(button => { button.disabled = true; });
  try {
    const showAutoCompile = !targetKey;
    const portalPrompt = needsPortalJavaPrompt(tab, targetKey)
      ? await requestPortalJavaSource(tab, getCurrentTomcatPathForAction(), showAutoCompile) : null;
    if (needsPortalJavaPrompt(tab, targetKey) && portalPrompt === null) return;
    if (btn) {
      btn.disabled = true;
      btn.textContent = (!isSingle && portalPrompt?.autoCompile) ? 'Config / Compile...' : (isSingle ? 'Config...' : 'Auto Config...');
    }
    const req = {
      project_path: tab.projectPath,
      db_host: (document.getElementById('input-db-host')?.value || '').trim() || null,
      db_name: (document.getElementById('input-db-name')?.value || '').trim() || null,
      db_user: (document.getElementById('input-db-user')?.value || '').trim() || null,
      db_password: (document.getElementById('input-db-password')?.value || '').trim() || null,
      portal_context_path: (document.getElementById('input-sso-context')?.value || '').trim() || null,
      portal_domain: (document.getElementById('input-sso-domain')?.value || '').trim() || null,
      tomcat_root: getCurrentTomcatPathForAction(),
      tomcat_runtime_name: (document.getElementById('input-tomcat-runtime')?.value || '').trim() || null,
      log_dir: (document.getElementById('input-log-dir')?.value || '').trim() || null,
      property_dir: (document.getElementById('input-webxml-property-dir')?.value || '').trim() || null,
      propertie_location_dir: (document.getElementById('input-proploc-path')?.value || '').trim() || null,
      sync_web_lib_jars: !!document.getElementById('chk-sync-web-libs')?.checked,
      target_key: targetKey || null,
      java_source_host: portalPrompt ? portalPrompt.source : null,
      auto_compile: portalPrompt ? portalPrompt.autoCompile : null,
    };

    await captureConfigBaselines(tab, targetKey);
    const res = await invoke('run_web_auto_config', { req });
    let combinedMsg = configResultMessage(res, targetKey);
    if (!isSingle && tab.runMode === 'prod') {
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
    await refreshConfigurationContents(tab);
    tab.footerStatus = `${isSingle ? 'Config' : 'Auto Config'} Complete (${formatCurrentTime()})`;
    appendTabLog(tab, combinedMsg);

    const shouldRefreshDb = !isSingle || targetKey === 'database_properties';
    const dbInfo = shouldRefreshDb
      ? await invoke('inspect_database_config', { projectPath: tab.projectPath }).catch(() => null)
      : tab.dbInfo;
    if (shouldRefreshDb) tab.dbInfo = dbInfo;

    if (isSingle) {
      tab.activePreviewKey = targetKey;
    }
    syncUIToActiveTab();
    await loadPreviewFileForTab(tab, tab.activePreviewKey);
    if (!isSingle || targetKey === 'classpath_file') {
      void detectJavaForTab(tab);
    }
    if (shouldRefreshDb) {
      if (dbInfo && dbInfo.found && dbInfo.effective_server) {
        await autoTestDatabaseForTab(tab);
      } else {
        tab.dbConnStatus = 'failed';
        tab.dbConnMessage =
          (dbInfo && dbInfo.warning_message) ||
          'database.properties missing or incomplete - cannot test DB connection.';
        renderFooterUI(tab);
      }
    }

    const remaining = configStatusEntries(res.inspection).filter(entry => {
      if (isSingle && entry.key !== targetKey) return false;
      const st = configurationFileState(tab, entry.key).text;
      const javaCfg = entry.name.toLowerCase().endsWith('.java') ? javaSourceConfigState(tab, entry.key)?.text : null;
      return ['MISSING', 'NEEDS FIX', 'NEED CONFIG', 'NEED COMPILE', 'ERROR'].includes(st) || javaCfg === 'NEED CONFIG';
    });
    if (remaining.length) {
      tab.footerStatus = 'Needs attention: ' + remaining.length + ' file(s)';
      combinedMsg += '\n\nStatus:\n' + remaining.map(entry => '- ' + entry.name + ': ' + describeConfigStatus(tab, entry.key)).join('\n');
    } else if (isSingle) {
      const singleEntry = configStatusEntries(res.inspection).find(entry => entry.key === targetKey);
      if (singleEntry) {
        combinedMsg += '\n\nStatus: ' + singleEntry.name + ' -> ' + describeConfigStatus(tab, targetKey);
      }
    }
    showAlert(
      remaining.length || res.success === false ? 'Configuration Status' : isSingle ? 'Config Complete' : 'Web Auto Config Complete',
      escapeHtml(combinedMsg).replace(/\n/g, '<br>'),
      remaining.length || res.success === false ? '[!]' : '[OK]'
    );
  } catch (err) {
    appendTabLog(tab, `Auto Config Error: ${err}`);
    showAlert('Auto Config Error', escapeHtml(String(err)), '[X]');
  } finally {
    if (btn) {
      btn.disabled = !(tab && tab.inspection && tab.inspection.is_valid_directory);
      btn.textContent = origText || (isSingle ? 'Config' : 'Auto Config');
    }
    tab.configAction = false;
    if (tab.id === activeTabId) syncUIToActiveTab();
  }
}

async function compileSingleJavaFile(targetKey, triggerBtn = null) {
  const tab = getActiveTab();
  if (!tab || !tab.projectPath || !targetKey || tab.configAction) return;

  tab.configAction = true;
  const btn = triggerBtn;
  const origText = btn ? btn.textContent : 'Compile';
  document.querySelectorAll('#btn-auto-config, #btn-reset-all, #left-config-pane .btn-cfg-single, #left-config-pane .btn-cfg-sync, #left-config-pane .btn-cfg-compile, #left-config-pane .btn-cfg-reset').forEach(button => { button.disabled = true; });
  try {
    if (btn) btn.textContent = 'Compiling...';
    const res = await invoke('compile_portal_java_file', {
      projectPath: tab.projectPath,
      targetKey,
      tomcatRoot: getCurrentTomcatPathForAction(),
    });
    tab.inspection = res.inspection;
    await refreshConfigurationContents(tab);
    const msg = configResultMessage(res, targetKey);
    const statusLine = describeConfigStatus(tab, targetKey);
    const fullMsg = `${msg}\n\nStatus: ${statusLine}`;
    tab.footerStatus = res.success ? `OK COMPILE (${formatCurrentTime()})` : `NEED COMPILE (${formatCurrentTime()})`;
    appendTabLog(tab, fullMsg);
    tab.activePreviewKey = targetKey;
    syncUIToActiveTab();
    await loadPreviewFileForTab(tab, targetKey);
    showAlert(
      res.success ? 'OK COMPILE' : 'NEED COMPILE',
      escapeHtml(fullMsg).replace(/\n/g, '<br>'),
      res.success ? '[OK]' : '[X]'
    );
  } catch (err) {
    appendTabLog(tab, `Compile Error: ${err}`);
    showAlert('Compile Error', escapeHtml(String(err)), '[X]');
  } finally {
    if (btn) btn.textContent = origText || 'Compile';
    tab.configAction = false;
    if (tab.id === activeTabId) syncUIToActiveTab();
  }
}

async function syncDatabaseConfigToOpenTabs(triggerBtn = null) {
  const activeTab = getActiveTab();
  if (!activeTab || !activeTab.projectPath || activeTab.configAction) return;

  activeTab.configAction = true;
  const btn = triggerBtn || document.getElementById('btn-sync-db-config');
  const origText = btn ? btn.textContent : 'Sync Config';
  document.querySelectorAll('#btn-auto-config, #btn-reset-all, #left-config-pane .btn-cfg-single, #left-config-pane .btn-cfg-sync, #left-config-pane .btn-cfg-compile, #left-config-pane .btn-cfg-reset').forEach(button => { button.disabled = true; });

  try {
    if (btn) btn.textContent = 'Syncing...';
    const srcDb = await invoke('inspect_database_config', { projectPath: activeTab.projectPath }).catch(() => activeTab.dbInfo);
    const dbHost = String(
      srcDb?.effective_server ||
      document.getElementById('input-db-host')?.value ||
      activeTab.inspection?.default_db_host ||
      ''
    ).trim();
    const dbName = String(
      srcDb?.database ||
      document.getElementById('input-db-name')?.value ||
      activeTab.inspection?.default_db_name ||
      ''
    ).trim();
    const dbUser = String(
      srcDb?.user ||
      document.getElementById('input-db-user')?.value ||
      activeTab.inspection?.default_db_user ||
      ''
    ).trim();
    const dbPassword = (srcDb?.password !== undefined && srcDb?.password !== null)
      ? String(srcDb.password)
      : (document.getElementById('input-db-password')?.value ?? activeTab.inspection?.default_db_password ?? '');

    if (!dbHost || !dbName || !dbUser) {
      showAlert(
        'Sync Database Config',
        'Project hi\u1ec7n t\u1ea1i thi\u1ebfu th\u00f4ng tin Server, Database ho\u1eb7c User \u0111\u1ec3 \u0111\u1ed3ng b\u1ed9 sang c\u00e1c project kh\u00e1c.',
        '[!]'
      );
      return;
    }

    const openTabs = projectTabs.filter((t) => t && (t.projectPath || '').trim());
    const results = [];
    let hasError = false;

    for (const targetTab of openTabs) {
      const label = getFolderLeafName(targetTab.projectPath) || targetTab.projectPath;
      try {
        if (targetTab.inspection) {
          await captureConfigBaselines(targetTab, 'database_properties');
        }
        const res = await invoke('run_web_auto_config', {
          req: {
            project_path: targetTab.projectPath,
            target_key: 'database_properties',
            db_host: dbHost,
            db_name: dbName,
            db_user: dbUser,
            db_password: dbPassword,
          },
        });
        targetTab.inspection = res.inspection;
        await refreshConfigurationContents(targetTab);
        targetTab.dbInfo = await invoke('inspect_database_config', { projectPath: targetTab.projectPath }).catch(() => targetTab.dbInfo);
        targetTab.dbConnSeq = (targetTab.dbConnSeq || 0) + 1;
        targetTab.dbConnStatus = 'idle';
        targetTab.dbConnMessage = '';
        if (!res.inspection?.database_properties?.found) {
          results.push(`- ${label}: Missing database.properties`);
          hasError = true;
        } else if (res.success === false) {
          results.push(`- ${label}: ${res.message || 'Failed'}`);
          hasError = true;
        } else {
          results.push(`- ${label}: OK (${dbHost} / ${dbName} / ${dbUser})`);
        }
      } catch (err) {
        hasError = true;
        results.push(`- ${label}: Error - ${err}`);
      }
    }

    if (activeTab.id === activeTabId) {
      syncUIToActiveTab();
      if (activeTab.activePreviewKey === 'database_properties') {
        await loadPreviewFileForTab(activeTab, 'database_properties');
      }
    }
    if (activeTab.dbInfo && activeTab.dbInfo.found && activeTab.dbInfo.effective_server) {
      await autoTestDatabaseForTab(activeTab);
    }

    const summary = `\u0110\u00e3 \u0111\u1ed3ng b\u1ed9 database.properties (${dbHost} / ${dbName} / ${dbUser}) sang ${openTabs.length} project \u0111ang m\u1edf:\n${results.join('\n')}`;
    activeTab.footerStatus = `Sync DB Complete (${openTabs.length} tab, ${formatCurrentTime()})`;
    appendTabLog(activeTab, summary);
    if (activeTab.id === activeTabId) renderFooterUI(activeTab);
    showAlert(
      'Sync Database Config',
      escapeHtml(summary).replace(/\n/g, '<br>'),
      hasError ? '[!]' : '[OK]'
    );
  } catch (err) {
    appendTabLog(activeTab, `Sync DB Error: ${err}`);
    showAlert('Sync Database Config Error', escapeHtml(String(err)), '[X]');
  } finally {
    if (btn) btn.textContent = origText || 'Sync Config';
    activeTab.configAction = false;
    if (activeTab.id === activeTabId) syncUIToActiveTab();
  }
}

async function saveDatabaseModal(testAfterSave) {
  const tab = getActiveTab();
  if (!tab?.dbInfo?.found || tab.configAction) return;
  const host = document.getElementById('modal-db-server').value.trim();
  const database = document.getElementById('modal-db-name').value.trim();
  const user = document.getElementById('modal-db-user').value.trim();
  const password = document.getElementById('modal-db-password').value;
  const result = document.getElementById('modal-db-test-result');
  result.style.display = 'block';
  if (!host || !database || !user) {
    result.textContent = 'Enter Server, Database and User before saving.';
    return;
  }
  tab.configAction = true;
  result.textContent = 'Saving database.properties...';
  try {
    await captureConfigBaselines(tab, 'database_properties');
    const saved = await invoke('run_web_auto_config', {
      req: {
        project_path: tab.projectPath, target_key: 'database_properties',
        db_host: host, db_name: database, db_user: user, db_password: password,
      }
    });
    tab.inspection = saved.inspection;
    await refreshConfigurationContents(tab);
    tab.dbInfo = await invoke('inspect_database_config', { projectPath: tab.projectPath });
    tab.dbConnSeq = (tab.dbConnSeq || 0) + 1;
    tab.dbConnStatus = 'idle';
    tab.dbConnMessage = '';
    if (tab.id === activeTabId) {
      syncUIToActiveTab();
      if (tab.activePreviewKey === 'database_properties') await loadPreviewFileForTab(tab, 'database_properties');
    }
    result.textContent = 'Saved. Testing connection...';
    await autoTestDatabaseForTab(tab);
    if (tab.id === activeTabId) {
      renderDatabaseModal(tab.dbInfo, tab);
      if (!testAfterSave && tab.dbConnStatus === 'ok') { result.style.display = 'block'; result.textContent = 'Saved database.properties. Connection OK.'; }
    }
  } catch (error) {
    result.style.display = 'block';
    result.textContent = 'Save / test failed: ' + String(error);
  } finally {
    tab.configAction = false;
    if (tab.id === activeTabId) syncUIToActiveTab();
  }
}

function renderDatabaseModal(info, tab) {
  const statusEl = document.getElementById('modal-db-status');
  const driverEl = document.getElementById('modal-db-driver');
  const serverEl = document.getElementById('modal-db-server');
  const nameEl = document.getElementById('modal-db-name');
  const userEl = document.getElementById('modal-db-user');
  const pwdEl = document.getElementById('modal-db-password');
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
  if (serverEl) serverEl.value = info?.effective_server || '';
  if (nameEl) nameEl.value = info?.database || '';
  if (userEl) userEl.value = info?.user || '';

  document.getElementById('modal-db-port').textContent = info?.port_or_instance || '-';
  document.getElementById('modal-db-pool').textContent = info ? (info.init_pool || '-') + ' / ' + (info.max_pool || '-') : '-';
  const warning = document.getElementById('modal-db-warning');
  warning.textContent = info?.warning_message || '';
  warning.style.display = info?.warning_message ? 'block' : 'none';
  if (pwdEl) pwdEl.value = info?.password ?? '';

  if (urlEl) urlEl.textContent = (info && info.jdbc_url) || '-';
  const searchedDb = (tab && tab.inspection && tab.inspection.database_properties.expected_path) || '';
  if (propEl) {
    propEl.textContent = (info && info.properties_file) || (searchedDb ? `${searchedDb} [Missing]` : '-');
  }
  if (testBtn) testBtn.disabled = !(tab && tab.projectPath && hasConfig);
  document.getElementById('modal-btn-save-db').disabled = !(tab && tab.projectPath && hasConfig);
  document.querySelectorAll('#modal-db .db-quick-input').forEach(input => { input.disabled = !hasConfig; });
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

let tomcatCtxEditState = { mode: 'add', oldPath: '', oldSource: '' };

function hideTomcatContextEditor() {
  const box = document.getElementById('modal-tomcat-ctx-editor');
  if (box) box.style.display = 'none';
}

function openTomcatContextEditor(mode = 'add', path = '', docBase = '', source = '') {
  tomcatCtxEditState = { mode, oldPath: path, oldSource: source };
  const box = document.getElementById('modal-tomcat-ctx-editor');
  const pathIn = document.getElementById('tc-ctx-edit-path');
  const docIn = document.getElementById('tc-ctx-edit-docbase');
  const tab = getActiveTab();
  const insp = tab && tab.inspection;

  let nextPath = path;
  let nextDoc = docBase;
  if (mode === 'add' && !nextPath && insp && insp.is_valid_directory) {
    nextPath = insp.current_portal_context_path || '';
  }
  if (!nextDoc && insp && insp.is_valid_directory && insp.project_path) {
    nextDoc = `${insp.project_path.replace(/\\/g, '/')}/WebContent`;
  }

  if (pathIn) pathIn.value = nextPath;
  if (docIn) docIn.value = nextDoc;
  if (box) box.style.display = 'flex';
  if (pathIn) pathIn.focus();
}

function renderTomcatModal(info) {
  lastTomcatInspection = info || null;
  const emptyBox = document.getElementById('modal-tomcat-empty-box');
  const emptyMsg = document.getElementById('modal-tomcat-empty-msg');
  const detailsWrap = document.getElementById('modal-tomcat-details');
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
  const ctxCountBadge = document.getElementById('modal-tomcat-ctx-count');
  const ctxBody = document.getElementById('modal-tomcat-contexts-body');
  const openServerBtn = document.getElementById('modal-btn-open-server-xml');
  const openUsersBtn = document.getElementById('modal-btn-open-tomcat-users');

  const isValid = !!(info && info.path_selected && info.valid_tomcat_dir);
  if (openServerBtn) {
    openServerBtn.disabled = !(info && info.server_xml_path);
    openServerBtn.dataset.filePath = (info && info.server_xml_path) || '';
  }
  if (openUsersBtn) {
    openUsersBtn.disabled = !(info && info.tomcat_users_path);
    openUsersBtn.dataset.filePath = (info && info.tomcat_users_path) || '';
  }

  document.getElementById('tomcat-url-auto').disabled = !isValid;
  document.getElementById('tomcat-url-save').disabled = !isValid;
  if (!isValid) {
    if (emptyBox) emptyBox.style.display = 'flex';
    if (detailsWrap) detailsWrap.style.display = 'none';
    if (emptyMsg) {
      emptyMsg.textContent =
        (info && info.error_message) ||
        'No Apache Tomcat folder has been selected yet. Please select your local Tomcat directory to inspect users, roles, URL, contexts, and SSO mapping.';
    }
    return;
  }

  if (emptyBox) emptyBox.style.display = 'none';
  if (detailsWrap) detailsWrap.style.display = 'flex';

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
    if (!tomcatUrlDirty) urlEl.value = info.configured_url || '';
    urlEl.title = connList || urlEl.value;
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
  if (usersBody) {
    if (users.length === 0) {
      usersBody.innerHTML = '<tr><td colspan="3">(No active users in conf/tomcat-users.xml)</td></tr>';
    } else {
      usersBody.innerHTML = users
        .map((u) => {
          const pwd = u.password || '(empty)';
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
      ctxBody.innerHTML = '<tr><td colspan="4">(No Context entries found)</td></tr>';
    } else {
      ctxBody.innerHTML = contexts
        .map((c) => {
          const cls = c.matches_project ? ' class="tomcat-row-matched"' : '';
          return `<tr${cls}><td class="text-mono">${escapeHtml(c.path)}</td><td class="text-mono">${escapeHtml(c.source)}</td><td class="text-mono">${escapeHtml(c.doc_base || '-')}</td><td><div class="legend-actions"><button type="button" class="win95-btn btn-xs btn-ctx-update" data-path="${escapeHtml(c.path)}" data-source="${escapeHtml(c.source)}" data-docbase="${escapeHtml(c.doc_base || '')}">Update</button><button type="button" class="win95-btn btn-xs btn-ctx-remove" data-path="${escapeHtml(c.path)}" data-source="${escapeHtml(c.source)}">Remove</button></div></td></tr>`;
        })
        .join('');
    }
  }
}

async function refreshTomcatModal(explicitTomcatPath = null, allowAutoActivate = false) {
  const tab = getActiveTab();
  const tcPath = selectedTomcatPath || explicitTomcatPath || getCurrentTomcatPathForAction();

  try {
    let info = await invoke('inspect_tomcat_config', {
      tomcatPath: tcPath || null,
      projectPath: (tab && tab.projectPath) || null,
    });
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
        const notice = await invoke('activate_tomcat_users', { tomcatPath: info.tomcat_path });
        info = await invoke('inspect_tomcat_config', {
          tomcatPath: info.tomcat_path,
          projectPath: (tab && tab.projectPath) || null,
        });
        if (tab) appendTabLog(tab, notice);
      } catch (actErr) {
        if (tab) appendTabLog(tab, `Could not auto-activate tomcat-users.xml: ${actErr}`);
      }
    }
    renderTomcatModal(info);
  } catch (err) {
    renderTomcatModal({
      path_selected: false,
      valid_tomcat_dir: false,
      error_message: `Failed to inspect Tomcat: ${err}`,
    });
  }
}

async function openTomcatModal() {
  tomcatUrlDirty = false;
  document.getElementById('tomcat-url-save-status').textContent = '';
  hideTomcatContextEditor();
  const modal = document.getElementById('modal-tomcat');
  if (modal) modal.style.display = 'flex';
  await refreshTomcatModal(null, false);
}

function getCurrentTomcatPathForAction() {
  return selectedTomcatPath || getActiveTab()?.inspection?.detected_tomcat_path || null;
}

function setCmdPanelVisible(visible) {
  cmdPanelVisible = !!visible;
  const panel = document.getElementById('tomcat-cmd-panel');
  const resizer = document.getElementById('cmd-panel-resizer');
  if (panel) panel.style.display = cmdPanelVisible ? 'flex' : 'none';
  if (resizer) resizer.style.display = cmdPanelVisible ? 'block' : 'none';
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
    state: status.state || (status.running ? 'pending' : 'stopped'),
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
  const state = tomcatRunningState.state;
  const label = state === 'running' ? 'RUNNING' : state === 'error' ? 'ERROR' : state === 'stopped' ? 'STOPPED' : 'PENDING';
  const color = state === 'running' ? 'badge-green' : ['pending', 'stopping'].includes(state) ? 'badge-yellow' : 'badge-red';
  setStatusBadge(document.getElementById('tc-links-status'), label, color);
  const linksBtn = document.getElementById('footer-links-btn');
  if (linksBtn) {
    linksBtn.hidden = false;
    linksBtn.textContent = running ? 'List links' : 'Recommend links';
  }
  const badge = document.getElementById('cmd-status-badge');
  const hint = document.getElementById('cmd-url-hint');
  const startStopBtn = document.getElementById('btn-cmd-start-stop');
  const toolbarRunBtn = document.getElementById('btn-run-tomcat');
  const modalRunBtn = document.getElementById('modal-btn-run-tomcat');

  if (badge) {
    setStatusBadge(
      badge,
      label + (running ? ' (PID ' + (tomcatRunningState.pid || '?') + ')' : ''),
      color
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
    if (tab.id === activeTabId) {
      syncProductionModeUI(tab);
      renderFooterUI(tab);
    }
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

function projectLaunchEndpoint(contextPath, hint = '') {
  const combined = String(contextPath || '') + ' ' + String(hint || '');
  if (/portal/i.test(combined)) return 'portalMain.do';
  if (/master/i.test(combined)) return 'testmenu.jsp';
  return 'testSubSystemMenu.do';
}

function buildProjectLaunchUrls(baseUrlOverride = null) {
  const tomcatBase = (lastTomcatInspection?.configured_url || baseUrlOverride || tomcatRunningState.url || 'http://localhost:8080').replace(/\/+$/, '');
  const links = [];
  const seenUrls = new Set();
  const pushLink = (label, url) => {
    if (!url || seenUrls.has(url)) return;
    seenUrls.add(url);
    links.push({ label, url });
  };

  if (tomcatRunningState.running) {
    for (const context of lastTomcatInspection?.contexts || []) {
      const path = '/' + String(context.path || '').replace(/^\/+|\/+$/g, '');
      if (['/', '/docs', '/examples', '/manager', '/host-manager'].includes(path.toLowerCase())) continue;
      const endpoint = projectLaunchEndpoint(path, context.doc_base || '');
      pushLink(path, tomcatBase + (path === '/' ? '' : path) + '/' + endpoint);
    }
  } else {
    const validTabs = projectTabs.filter(tab => tab && tab.projectPath && tab.inspection?.is_valid_directory);
    for (const tab of validTabs) {
      const tabBase = (tab.inspection?.current_portal_domain || tab.inspection?.default_portal_domain || tomcatBase).replace(/\/+$/, '');
      const projPath = String(tab.projectPath || '').replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase();
      const matchedCtx = (lastTomcatInspection?.contexts || []).find(ctx => {
        const docBase = String(ctx.doc_base || '').replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase();
        return projPath && docBase && (docBase === projPath || docBase.startsWith(projPath + '/'));
      });
      const rawCtx = matchedCtx?.path || tab.inspection?.current_portal_context_path || tab.inspection?.default_portal_context_path || tab.inspection?.project_name || tab.name || '';
      const path = '/' + String(rawCtx).replace(/^\/+|\/+$/g, '');
      if (!path || path === '/') continue;
      const endpoint = projectLaunchEndpoint(path, (tab.inspection?.project_name || tab.name || '') + ' ' + (tab.projectPath || ''));
      pushLink(tab.inspection?.project_name || tab.name || path, tabBase + path + '/' + endpoint);
    }
    if (!links.length) {
      for (const context of lastTomcatInspection?.contexts || []) {
        const path = '/' + String(context.path || '').replace(/^\/+|\/+$/g, '');
        if (['/', '/docs', '/examples', '/manager', '/host-manager'].includes(path.toLowerCase())) continue;
        const endpoint = projectLaunchEndpoint(path, context.doc_base || '');
        pushLink(path, tomcatBase + (path === '/' ? '' : path) + '/' + endpoint);
      }
    }
  }

  pushLink('Tomcat Manager', tomcatBase + '/manager/html');
  return links;
}

async function openTomcatReadyModal(baseUrlOverride = null) {
  const readyModal = document.getElementById('modal-tomcat-ready');
  if (readyModal) readyModal.style.display = 'flex';
  document.getElementById('tc-ready-links-list').replaceChildren();
  document.getElementById('tc-ready-subtitle').textContent = 'Loading Tomcat contexts...';
  setStatusBadge(document.getElementById('tc-links-status'), 'CHECKING...', 'badge-gray');
  try {
    updateTomcatCmdUI(await invoke('get_tomcat_cmd_state'));
  } catch (error) {
    setStatusBadge(document.getElementById('tc-links-status'), 'UNKNOWN', 'badge-yellow');
    console.error('Cannot read Tomcat status', error);
  }
  try {
    lastTomcatInspection = await invoke('inspect_tomcat_config', {
      tomcatPath: getCurrentTomcatPathForAction(),
      projectPath: null,
    });
  } catch (error) { lastTomcatInspection = null; document.getElementById('tc-ready-subtitle').textContent = 'Cannot load Tomcat contexts: ' + String(error); return; }

  const modal = document.getElementById('modal-tomcat-ready');
  const listEl = document.getElementById('tc-ready-links-list');
  const subEl = document.getElementById('tc-ready-subtitle');
  if (!modal || !listEl) return;

  const titleEl = document.getElementById('modal-tc-ready-title');
  if (titleEl) {
    titleEl.textContent = tomcatRunningState.running ? 'Project Links' : 'Recommend Links';
  }
  const links = buildProjectLaunchUrls(baseUrlOverride);
  if (subEl) {
    const linkCount = Math.max(0, links.length - 1);
    subEl.textContent = tomcatRunningState.running
      ? 'Tomcat: ' + (lastTomcatInspection?.tomcat_path || '(unavailable)') + ' - ' + linkCount + ' configured context(s). Check LOG for deployment errors.'
      : 'Tomcat is stopped - Recommended links from open project tabs (' + linkCount + '):';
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
      updateTomcatCmdUI({ ...tomcatRunningState, state: 'pending' });
      status = await invoke('run_tomcat', { tomcatPath: tcPath || null });
    }
    updateTomcatCmdUI(await invoke('get_tomcat_cmd_state'));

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
    updateTomcatCmdUI({ ...tomcatRunningState, state: 'error' });
    if (tab) appendTabLog(tab, `Tomcat CMD Error: ${err}`);
    showAlert('Tomcat Error', escapeHtml(String(err)), '[X]');
  } finally {
    if (btn) btn.disabled = false;
    if (cmdBtn) cmdBtn.disabled = false;
    updateTomcatCmdUI(tomcatRunningState);
  }
}

let publicIpTomcatEndpoint = null;
let publicIpLoading = false;
function updatePortForwardLink() {
  const port = Number(document.getElementById('pubip-pf-listen-port').value);
  const valid = Number.isInteger(port) && port >= 1 && port <= 65535;
  const link = document.getElementById('pubip-pf-external-link');
  const endpoint = publicIpTomcatEndpoint;
  const url = endpoint && valid ? endpoint.protocol + '//' + endpoint.hostname + ':' + port : '';
  link.textContent = url || (endpoint ? 'Nh\u1eadp c\u1ed5ng nh\u1eadn h\u1ee3p l\u1ec7 (1-65535)' : 'Ch\u01b0a c\u00f3 th\u00f4ng tin Tomcat');
  link.dataset.url = url;
  link.setAttribute('aria-disabled', String(!url || publicIpLoading));
  document.getElementById('modal-btn-add-pf').disabled = publicIpLoading || !url || port === Number(endpoint?.port);
}

function renderPublicIpModalPreview(preview) {
  if (!preview) return;
  publicIpTomcatEndpoint = null;
  if (preview.tomcat_found && preview.tomcat_old_url) {
    try {
      const url = new URL(preview.tomcat_old_url);
      publicIpTomcatEndpoint = { protocol: url.protocol, hostname: url.hostname, port: Number(preview.http_port) || Number(url.port) || (url.protocol === 'https:' ? 443 : 80) };
    } catch { /* Keep forwarding unavailable until a valid Tomcat URL is configured. */ }
  }
  const targetIp = document.getElementById('pubip-pf-target-ip');
  targetIp.value = publicIpTomcatEndpoint?.hostname || '';
  targetIp.disabled = true;

  const chipsWrap = document.getElementById('modal-pubip-chips');
  if (chipsWrap) {
    chipsWrap.textContent = preview.tomcat_found ? (preview.tomcat_old_url || preview.tomcat_old_host || '-') : 'Tomcat not configured';
  }

  const ps = preview.port_status || {};
  const portNum = ps.port || Number(preview.http_port) || 8080;
  const openIpsEl = document.getElementById('pubip-open-ips-status');
  const listenEl = document.getElementById('pubip-port-listen-status');
  const fwEl = document.getElementById('pubip-fw-status');
  const fwPortIn = document.getElementById('pubip-fw-port');
  const openPortBtn = document.getElementById('modal-btn-open-port');
  const pfListenIn = document.getElementById('pubip-pf-listen-port');
  const pfTargetPortIn = document.getElementById('pubip-pf-target-port');
  const pfBody = document.getElementById('modal-pubip-pf-body');

  const openExtIps = Array.isArray(ps.open_external_ips) ? ps.open_external_ips : [];
  if (openIpsEl) {
    let extBadgeCls = 'badge-red';
    let extBadgeTxt = 'UNREACHABLE';
    let extMsg = `Port ${portNum} (${(ps.bind_addresses || []).join(', ') || 'not reachable'})`;
    if (openExtIps.length > 0 && ps.firewall_rule_open) {
      extBadgeCls = 'badge-green';
      extBadgeTxt = 'READY';
      extMsg = openExtIps.map((ip) => `${ip}:${portNum}`).join(', ');
    } else if (openExtIps.length > 0 && !ps.firewall_rule_open) {
      extBadgeCls = 'badge-yellow';
      extBadgeTxt = 'FIREWALL CLOSED';
      extMsg = `${openExtIps.map((ip) => `${ip}:${portNum}`).join(', ')} (click Open Port)`;
    } else if (!ps.is_listening) {
      extBadgeCls = 'badge-yellow';
      extBadgeTxt = 'NOT LISTENING';
      extMsg = `Port ${portNum} stopped`;
    } else if (!ps.bound_external) {
      extBadgeCls = 'badge-red';
      extBadgeTxt = 'LOCALHOST ONLY';
      extMsg = `127.0.0.1:${portNum} only - click Forward`;
    }
    openIpsEl.innerHTML = `<span class="badge ${extBadgeCls}">${extBadgeTxt}</span> <span class="text-mono">${escapeHtml(extMsg)}</span>`;
  }

  if (listenEl) {
    const badgeCls = !ps.is_listening
      ? 'badge-yellow'
      : ps.bound_external
        ? 'badge-green'
        : 'badge-red';
    const badgeTxt = !ps.is_listening
      ? 'STOPPED'
      : ps.bound_external
        ? 'EXTERNAL OK'
        : 'LOCALHOST ONLY';
    const bindTxt = (ps.bind_addresses || []).length > 0
      ? `${(ps.bind_addresses || []).join(', ')}:${portNum}`
      : `Port ${portNum}`;
    listenEl.innerHTML = `<span class="badge ${badgeCls}">${badgeTxt}</span> <span class="text-mono">${escapeHtml(bindTxt)}</span>`;
  }

  if (fwEl) {
    const fwOpen = !!ps.firewall_rule_open;
    fwEl.innerHTML = `<span class="badge ${fwOpen ? 'badge-green' : 'badge-red'}">${fwOpen ? 'OPEN' : 'CLOSED'}</span>`;
  }
  if (fwPortIn && !fwPortIn.value) {
    fwPortIn.value = String(portNum);
  }
  if (openPortBtn) {
    openPortBtn.textContent = 'Open Port';
    openPortBtn.dataset.port = String(portNum);
  }

  if (pfListenIn && !pfListenIn.value) {
    pfListenIn.value = String(portNum);
  }
  if (pfTargetPortIn) {
    pfTargetPortIn.value = publicIpTomcatEndpoint ? String(publicIpTomcatEndpoint.port) : '';
    pfTargetPortIn.disabled = true;
  }
  updatePortForwardLink();

  const pfList = ps.port_forwards || [];
  if (pfBody) {
    if (pfList.length === 0) {
      pfBody.innerHTML = '<tr><td colspan="3">(No active port forwards)</td></tr>';
    } else {
      pfBody.innerHTML = pfList
        .map(
          (r) =>
            `<tr><td class="text-mono">Port ${escapeHtml(r.listen_port)} (${escapeHtml(r.listen_address)})</td><td class="text-mono">${escapeHtml(r.connect_address)}:${escapeHtml(r.connect_port)}</td><td><button type="button" class="win95-btn btn-xs btn-del-pf" data-addr="${escapeHtml(r.listen_address)}" data-port="${escapeHtml(r.listen_port)}" data-mode="${escapeHtml(r.mode || '')}">Remove</button></td></tr>`
        )
        .join('');
    }
  }
}

function setPublicIpModalLoading(isLoading, text = '') {
  publicIpLoading = isLoading;
  const bar = document.getElementById('modal-pubip-loading');
  const txt = document.getElementById('modal-pubip-loading-text');
  const fwPortIn = document.getElementById('pubip-fw-port');
  const openPortBtn = document.getElementById('modal-btn-open-port');
  const pfListenIn = document.getElementById('pubip-pf-listen-port');
  const pfTargetIpIn = document.getElementById('pubip-pf-target-ip');
  const pfTargetPortIn = document.getElementById('pubip-pf-target-port');
  const addPfBtn = document.getElementById('modal-btn-add-pf');

  if (bar) bar.style.display = isLoading ? 'flex' : 'none';
  if (txt && text) txt.textContent = text;
  if (fwPortIn) fwPortIn.disabled = !!isLoading;
  if (openPortBtn) openPortBtn.disabled = !!isLoading;
  if (pfListenIn) pfListenIn.disabled = !!isLoading;
  if (pfTargetIpIn) pfTargetIpIn.disabled = true;
  if (pfTargetPortIn) pfTargetPortIn.disabled = true;
  updatePortForwardLink();
  document
    .querySelectorAll('#modal-pubip-pf-body .btn-del-pf')
    .forEach((b) => {
      b.disabled = !!isLoading;
    });
}

async function openPublicIpModal(resetResult = true) {
  const tab = getActiveTab();
  const tcPath = getCurrentTomcatPathForAction();
  const modal = document.getElementById('modal-public-ip');
  const resultEl = document.getElementById('modal-pubip-result');
  publicIpTomcatEndpoint = null;
  document.getElementById('pubip-pf-target-ip').value = '';
  document.getElementById('pubip-pf-target-port').value = '';
  if (resetResult && resultEl) {
    resultEl.style.display = 'none';
    resultEl.textContent = '';
  }

  if (modal) modal.style.display = 'flex';
  setPublicIpModalLoading(true, 'Detecting current IP & open ports...');

  try {
    const checkPort = Number(document.getElementById('pubip-fw-port')?.value || 0) || null;
    const preview = await invoke('preview_public_ip', {
      projectPath: (tab && tab.projectPath) || null,
      tomcatPath: tcPath || null,
      checkPort,
    });
    renderPublicIpModalPreview(preview);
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

  document.getElementById('btn-auto-config').addEventListener('click', () => {
    void applyAutoConfigForActiveTab(null);
  });
  document.getElementById('left-config-pane').addEventListener('click', (e) => {
    const resetBtn = e.target.closest ? e.target.closest('.btn-cfg-reset') : null;
    if (resetBtn) {
      e.stopPropagation();
      void resetConfiguration(resetBtn.dataset.configKey);
      return;
    }
    const compileBtn = e.target.closest ? e.target.closest('.btn-cfg-compile') : null;
    if (compileBtn) {
      e.stopPropagation();
      const key = compileBtn.dataset.configKey;
      if (key) void compileSingleJavaFile(key, compileBtn);
      return;
    }
    const syncBtn = e.target.closest ? e.target.closest('.btn-cfg-sync') : null;
    if (syncBtn) {
      e.stopPropagation();
      void syncDatabaseConfigToOpenTabs(syncBtn);
      return;
    }
    const cfgBtn = e.target.closest ? e.target.closest('.btn-cfg-single') : null;
    if (!cfgBtn) return;
    e.stopPropagation();
    const key = cfgBtn.dataset.configKey;
    if (key) void applyAutoConfigForActiveTab(key, cfgBtn);
  });
  document.getElementById('btn-run-tomcat').addEventListener('click', () => {
    void handleRunTomcat(false);
  });
  document.getElementById('btn-public-ip').addEventListener('click', () => {
    void openPublicIpModal(true);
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
        renderPublicIpModalPreview(updatedPreview);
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

  document.getElementById('pubip-pf-listen-port').addEventListener('input', updatePortForwardLink);
  document.getElementById('pubip-pf-external-link').addEventListener('click', async event => {
    event.preventDefault();
    const url = event.currentTarget.dataset.url;
    if (url && !publicIpLoading) await invoke('open_url_in_browser', { url }).catch(error => showAlert('Open Link', escapeHtml(String(error)), '[X]'));
  });
  document.getElementById('pubip-fw-port').addEventListener('change', () => {
    const port = Number(document.getElementById('pubip-fw-port')?.value || 0);
    if (port >= 1 && port <= 65535) {
      void runNetworkHelperAction(
        `Checking port ${port} status...`,
        async () => null,
        port
      );
    }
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
  document.getElementById('modal-btn-add-pf').addEventListener('click', () => {
    const listenPort = Number(document.getElementById('pubip-pf-listen-port')?.value || 0);
    const connectAddress = publicIpTomcatEndpoint?.hostname || '';
    const connectPort = Number(publicIpTomcatEndpoint?.port || 0);
    if (!connectAddress || !Number.isInteger(listenPort) || listenPort < 1 || listenPort > 65535 || !connectPort || listenPort === connectPort) {
      showAlert('Port Forward', 'Ch\u1ecdn c\u1ed5ng nh\u1eadn h\u1ee3p l\u1ec7 (1-65535) kh\u00e1c c\u1ed5ng Tomcat; IP v\u00e0 c\u1ed5ng \u0111\u00edch l\u1ea5y t\u1eeb Apache Tomcat.', '[!]');
      return;
    }
    void runNetworkHelperAction(
      `Forwarding Public Port ${listenPort} -> ${connectAddress}:${connectPort} & opening Firewall (Approve UAC)...`,
      () =>
        invoke('add_port_forward', {
          listenPort,
          connectAddress,
          connectPort,
          mode: 'netsh',
          openFirewall: true,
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
  document.getElementById('footer-links-btn').addEventListener('click', () => { void openTomcatReadyModal(); });
  document.getElementById('btn-cmd-open-url').addEventListener('click', () => {
    openTomcatReadyModal(tomcatRunningState.url);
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
  document.addEventListener('keydown', async (event) => {
    if (event.key !== 'F5') return;
    event.preventDefault();
    const tab = getActiveTab();
    if (event.repeat || !tab?.projectPath || tab.configAction || tab.rescanning) return;
    if (tab.previewDirty && !window.confirm('Discard unsaved edits and re-scan the project?')) return;
    tab.rescanning = true;
    try { await inspectWebProjectForTab(tab, tab.projectPath); }
    finally { tab.rescanning = false; }
  });

  document.getElementById('btn-reset-all').addEventListener('click', () => { void resetAllConfiguration(); });

  const pickTomcatFolder = async (refreshModalAfter = false) => {
    const folder = await invoke('pick_folder');
    if (!folder) return;
    const clean = String(folder).trim().replace(/\\/g, '/').replace(/\/+$/, '');

    const m = clean.toLowerCase().match(/tomcat[^\d]*(\d+)(?:\.(\d+))?/);
    const derivedRuntime = getActiveTab()?.inspection?.current_tomcat_runtime || (m
      ? `Apache Tomcat v${m[1]}.${m[2] || '0'}`
      : (document.getElementById('input-tomcat-runtime')?.value || 'Apache Tomcat v11.0').trim());
    document.getElementById('input-tomcat-runtime').value = derivedRuntime;
    const tab = getActiveTab();
    await invoke('save_web_defaults', {
      tomcatRoot: clean,
      tomcatRuntimeName: derivedRuntime,
    });
    selectedTomcatPath = clean;
    document.getElementById('input-tomcat-root').value = clean;
    lastTomcatInspection = null;
    for (const projectTab of projectTabs) {
      if (projectTab.id !== tab?.id) projectTab.inspection = null;
      else if (projectTab.inspection) projectTab.inspection.detected_tomcat_path = clean;
    }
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
  const refreshAfterTomcatSave = async () => {
    const savedTab = tomcatSavedTab;
    tomcatSavedTab = null;
    if (savedTab?.projectPath) await inspectWebProjectForTab(savedTab, savedTab.projectPath);
  };
  const closeTomcatModal = () => {
    hideTomcatContextEditor();
    document.getElementById('modal-tomcat').style.display = 'none';
    void refreshAfterTomcatSave();
  };
  document.getElementById('tomcat-url-close').addEventListener('click', closeTomcatModal);
  document.getElementById('modal-tomcat-url').addEventListener('input', () => {
    tomcatUrlDirty = true;
    document.getElementById('tomcat-url-save-status').textContent = 'Unsaved URL changes.';
  });
  document.getElementById('tomcat-url-auto').addEventListener('click', async () => {
    const status = document.getElementById('tomcat-url-save-status');
    try {
      const ip = await invoke('detect_tomcat_machine_ip');
      const input = document.getElementById('modal-tomcat-url');
      const draft = new URL(input.value || lastTomcatInspection?.configured_url || 'http://localhost:8080');
      draft.hostname = ip;
      input.value = draft.origin;
      tomcatUrlDirty = true;
      status.textContent = 'Draft URL updated to ' + draft.origin + '. Click Save to write changes.';
    } catch (error) { status.textContent = String(error); }
  });
  document.getElementById('tomcat-url-save').addEventListener('click', async () => {
    const tab = getActiveTab();
    const status = document.getElementById('tomcat-url-save-status');
    const input = document.getElementById('modal-tomcat-url');
    const path = getCurrentTomcatPathForAction();
    if (!path) { status.textContent = 'Select a Tomcat directory.'; return; }
    if (tab?.configAction) return;
    if (tab) tab.configAction = true;
    status.textContent = 'Saving Tomcat URL and project IP configuration...';
    try {
      if (tab?.inspection) await captureConfigBaselines(tab, null);
      const message = await invoke('save_tomcat_url', { tomcatPath: path, projectPath: tab?.projectPath || null, targetUrl: input.value.trim() });
      tomcatUrlDirty = false;
      tomcatSavedTab = tab;
      await refreshTomcatModal(path, false);
      status.textContent = message;
      if (document.getElementById('modal-tomcat').style.display === 'none') await refreshAfterTomcatSave();
    } catch (error) { status.textContent = String(error); }
    finally { if (tab) tab.configAction = false; }
  });
  document.getElementById('btn-close-modal-tomcat').addEventListener('click', closeTomcatModal);
  document.getElementById('modal-btn-pick-tomcat-empty').addEventListener('click', () => {
    void pickTomcatFolder(true);
  });
  document.getElementById('modal-btn-browse-tomcat-inline').addEventListener('click', () => {
    void pickTomcatFolder(true);
  });
  document.getElementById('modal-btn-rescan-tomcat').addEventListener('click', () => {
    void refreshTomcatModal(null, false);
  });
  document.getElementById('modal-btn-add-context').addEventListener('click', () => {
    openTomcatContextEditor('add');
  });
  document.getElementById('tc-ctx-edit-cancel').addEventListener('click', hideTomcatContextEditor);
  document.getElementById('tc-ctx-edit-use-proj').addEventListener('click', () => {
    const tab = getActiveTab();
    const insp = tab && tab.inspection;
    if (!insp || !insp.is_valid_directory) return;
    const pathIn = document.getElementById('tc-ctx-edit-path');
    const docIn = document.getElementById('tc-ctx-edit-docbase');
    if (pathIn) {
      pathIn.value = insp.current_portal_context_path || '';
    }
    if (docIn) {
      docIn.value = `${insp.project_path.replace(/\\/g, '/')}/WebContent`;
    }
  });
  document.getElementById('tc-ctx-edit-save').addEventListener('click', async () => {
    const tcPath = getCurrentTomcatPathForAction();
    const ctxPath = document.getElementById('tc-ctx-edit-path')?.value?.trim() || '';
    const docBase = document.getElementById('tc-ctx-edit-docbase')?.value?.trim() || '';
    if (!tcPath || !ctxPath || !docBase) {
      showAlert('Tomcat Context', 'Please enter both Context Path and docBase.', '[!]');
      return;
    }
    try {
      const msg = await invoke('save_tomcat_context', {
        tomcatPath: tcPath,
        contextPath: ctxPath,
        docBase,
        oldContextPath: tomcatCtxEditState.mode === 'update' ? tomcatCtxEditState.oldPath : null,
        oldSource: tomcatCtxEditState.mode === 'update' ? tomcatCtxEditState.oldSource : null,
      });
      const tab = getActiveTab();
      if (tab) appendTabLog(tab, msg);
      hideTomcatContextEditor();
      await refreshTomcatModal(tcPath, false);
    } catch (err) {
      showAlert('Save Context Error', escapeHtml(String(err)), '[X]');
    }
  });
  document.getElementById('modal-tomcat-contexts-body').addEventListener('click', async (e) => {
    const tcPath = getCurrentTomcatPathForAction();
    if (!tcPath) return;
    const updBtn = e.target.closest ? e.target.closest('.btn-ctx-update') : null;
    if (updBtn) {
      openTomcatContextEditor(
        'update',
        updBtn.dataset.path || '',
        updBtn.dataset.docbase || '',
        updBtn.dataset.source || ''
      );
      return;
    }
    const remBtn = e.target.closest ? e.target.closest('.btn-ctx-remove') : null;
    if (remBtn) {
      const ctxPath = remBtn.dataset.path || '';
      const source = remBtn.dataset.source || '';
      if (!ctxPath || !source) return;
      const ok = window.confirm(`Remove Tomcat context "${ctxPath}" (${source})?`);
      if (!ok) return;
      try {
        const msg = await invoke('remove_tomcat_context', {
          tomcatPath: tcPath,
          contextPath: ctxPath,
          source,
        });
        const tab = getActiveTab();
        if (tab) appendTabLog(tab, msg);
        await refreshTomcatModal(tcPath, false);
      } catch (err) {
        showAlert('Remove Context Error', escapeHtml(String(err)), '[X]');
      }
    }
  });
  document.getElementById('modal-btn-activate-tc-users').addEventListener('click', async () => {
    const path = getCurrentTomcatPathForAction();
    if (!path) return;
    try {
      const msg = await invoke('activate_tomcat_users', {
        tomcatPath: path,
      });
      const tab = getActiveTab();
      if (tab) appendTabLog(tab, msg);
      await refreshTomcatModal(path, false);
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

  setupEditorHighlights(getActiveTab);
  setupPreviewFont(() => renderEditorHighlights(getActiveTab()));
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

  setupDiffModal();
  setupPortalJavaModal();
  setupConfigChecklist();
  document.getElementById('btn-view-diff').addEventListener('click', () => { void openFileDiff(getActiveTab()); });
  document.getElementById('btn-save-active-file').addEventListener('click', () => {
    void saveActivePreviewFile();
  });


  document.getElementById('btn-open-active-file').addEventListener('click', async () => {
    const btn = document.getElementById('btn-open-active-file');
    if (btn && btn.dataset.filePath) {
      await invoke('open_file_in_text_editor', { path: btn.dataset.filePath });
    }
  });

  const openEnvironmentModal = setupEnvironmentModals({
    showAlert, escapeHtml,
    refreshEnvironment: async () => {
      const tab = getActiveTab();
      await Promise.all([detectJavaForTab(tab), detectAntForTab(tab)]);
      if (tab?.projectPath) await inspectAntProjectForTab(tab);
      renderFooterUI(tab);
    },
  });
  document.getElementById('footer-java-btn').addEventListener('click', () => { void openEnvironmentModal('java'); });
  document.getElementById('footer-ant-field').addEventListener('click', () => { void openEnvironmentModal('ant'); });


  document.getElementById('modal-btn-refresh-db').addEventListener('click', async (event) => {
    const tab = getActiveTab();
    if (!tab?.projectPath) return;
    event.currentTarget.disabled = true;
    try {
      tab.dbInfo = await invoke('inspect_database_config', { projectPath: tab.projectPath });
      renderDatabaseModal(tab.dbInfo, tab);
    } catch (error) { showAlert('Database', escapeHtml(String(error)), '[X]'); }
    finally { document.getElementById('modal-btn-refresh-db').disabled = false; }
  });
  // Database Modal
  const closeDbModal = () => {
    document.getElementById('modal-db').style.display = 'none';
  };
  document.getElementById('footer-db-btn').addEventListener('click', async () => {
    document.getElementById('modal-db').style.display = 'flex';
    const tab = getActiveTab();
    if (tab && tab.projectPath) {
      tab.dbInfo = await invoke('inspect_database_config', { projectPath: tab.projectPath }).catch(() => tab.dbInfo);
    }
    renderDatabaseModal(tab ? tab.dbInfo : null, tab);
  });
  document.getElementById('btn-close-modal-db').addEventListener('click', closeDbModal);
  document.getElementById('modal-btn-close-db').addEventListener('click', closeDbModal);
  document.getElementById('modal-btn-open-db-prop').addEventListener('click', async () => {
    const tab = getActiveTab();
    if (tab && tab.dbInfo && tab.dbInfo.properties_file) {
      await invoke('open_file_in_text_editor', { path: tab.dbInfo.properties_file });
    }
  });
  document.getElementById('modal-btn-save-db').addEventListener('click', () => { void saveDatabaseModal(false); });
  document.getElementById('modal-btn-test-db').addEventListener('click', () => { void saveDatabaseModal(true); });
  document.querySelectorAll('#modal-db .db-quick-input').forEach(input => {
    input.addEventListener('input', () => {
      const result = document.getElementById('modal-db-test-result');
      result.style.display = 'block';
      result.textContent = 'Unsaved changes. Save & Test will save these values before connecting.';
    });
  });

  // ESC closes any open modal
  document.addEventListener('keydown', (e) => {
    if (e.key !== 'Escape') return;
    if (closePortalJavaModal()) return;
    const alertModal = document.getElementById('alert-modal');
    if (alertModal && alertModal.style.display !== 'none') {
      closeAlert();
      return;
    }
    if (document.getElementById('modal-tomcat').style.display !== 'none') {
      closeTomcatModal();
      return;
    }
    document.querySelectorAll('.win95-modal-backdrop').forEach((m) => {
      if (m.style.display !== 'none') {
        m.style.display = 'none';
      }
    });
  });

  // Encoding convert buttons listeners
  const encBtnsWrap = document.getElementById('preview-encoding-buttons');
  if (encBtnsWrap) {
    encBtnsWrap.addEventListener('click', (e) => {
      const btn = e.target.closest ? e.target.closest('.btn-file-encoding') : null;
      if (!btn || btn.disabled) return;
      const enc = btn.dataset.encoding;
      if (enc) void convertActiveFileEncoding(enc, btn);
    });
  }

  // Workspace modal listeners
  const wsBtn = document.getElementById('btn-workspace-switcher');
  if (wsBtn) wsBtn.addEventListener('click', openWorkspaceModal);
  const wsCloseX = document.getElementById('btn-close-modal-workspace');
  if (wsCloseX) wsCloseX.addEventListener('click', closeWorkspaceModal);
  const wsCloseBtn = document.getElementById('modal-btn-close-workspace');
  if (wsCloseBtn) wsCloseBtn.addEventListener('click', closeWorkspaceModal);
  const wsCreateBtn = document.getElementById('btn-create-workspace');
  const wsInput = document.getElementById('input-new-workspace-name');
  if (wsCreateBtn && wsInput) {
    wsCreateBtn.addEventListener('click', () => {
      void createWorkspace(wsInput.value);
    });
    wsInput.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') {
        e.preventDefault();
        void createWorkspace(wsInput.value);
      }
    });
  }

  // Load persisted history, workspaces & tabs
  void detectJavaForTab(getActiveTab());
  void detectAntForTab(getActiveTab());
  try {
    const settings = await invoke('get_settings');
    selectedTomcatPath = settings?.tomcat_root || null;
    historyListCache = (settings && settings.history) || [];
    const savedTabs = (settings && settings.open_tabs) || [];
    const fallbackTabs = savedTabs.length > 0
      ? savedTabs
      : (settings && settings.last_project ? [settings.last_project] : []);
    loadWorkspacesFromStorage(fallbackTabs, settings?.active_tab_index || 0);
    renderWorkspaceButton();
    const activeWs = getActiveWorkspace();
    const wsTabs = (activeWs && Array.isArray(activeWs.openTabs) ? activeWs.openTabs : []).filter((p) => p && p.trim());
    if (wsTabs.length > 0) {
      projectTabs = wsTabs.map((p) => createTabState(p));
      const idx = Math.min(Math.max(0, activeWs?.activeTabIndex || 0), projectTabs.length - 1);
      activeTabId = projectTabs[idx].id;
      renderTabsBar();
      syncUIToActiveTab();
      await inspectWebProjectForTab(projectTabs[idx], projectTabs[idx].projectPath);
    } else {
      renderTabsBar();
      syncUIToActiveTab();
    }
  } catch (err) {
    console.error('Failed to load initial settings:', err);
    loadWorkspacesFromStorage([], 0);
    renderWorkspaceButton();
    renderTabsBar();
    syncUIToActiveTab();
  }
});
