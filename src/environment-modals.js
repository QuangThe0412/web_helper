import { invoke } from './modal-loading.js';

export function setupEnvironmentModals({ showAlert, escapeHtml, refreshEnvironment }) {
  let environment = null;
  const selections = { java: null, ant: null };
  const selectId = kind => kind === 'java' ? 'modal-select-jdk' : 'modal-select-ant';
  const descId = kind => kind === 'java' ? 'modal-jdk-choice-desc' : 'modal-ant-choice-desc';
  const text = (id, value) => { document.getElementById(id).textContent = value || '-'; };

  function renderEnvironment(info) {
    environment = info;
    for (const kind of ['java', 'ant']) {
      const status = document.getElementById('modal-' + kind + '-status');
      const available = info[kind + '_installed'];
      status.innerHTML = '<span class="badge ' + (available ? 'badge-green' : 'badge-red') + '">' + (available ? 'DETECTED' : 'NOT FOUND') + '</span>';
      text('modal-' + kind + '-version', info[kind + '_version']);
      text('modal-' + kind + '-path', info[kind + '_where_path'] || 'Not in PATH');
      text('modal-' + kind + '-home', info[kind + '_home'] || '(not set)');
    }
    text('modal-javac-version', info.javac_version);
  }

  function selectOption(kind, option) {
    selections[kind] = option;
    const description = document.getElementById(descId(kind));
    description.textContent = option ? 'Path: ' + option.root_path : 'Select or browse a directory.';
    description.title = description.textContent;
    if (kind === 'ant') {
      document.getElementById('modal-btn-extract-ant').style.display = option?.source_type === 'bundled_zip' ? 'inline-block' : 'none';
    }
  }

  async function loadOptions(kind) {
    const result = await invoke(kind === 'java' ? 'get_available_jdks' : 'get_available_ants');
    const options = kind === 'java' ? result.jdks : result.available_options;
    const previous = selections[kind];
    if (previous && !options.some(option => option.root_path === previous.root_path)) options.push(previous);
    const select = document.getElementById(selectId(kind));
    select.replaceChildren();
    for (const option of options) {
      const element = document.createElement('option');
      element.value = option.id;
      element.textContent = option.name;
      element.title = option.root_path;
      select.appendChild(element);
    }
    const selected = options.find(option => option.root_path === previous?.root_path)
      || options.find(option => option.root_path?.toLowerCase() === environment?.[kind + '_home']?.toLowerCase())
      || options.find(option => option.is_recommended) || options[0] || null;
    if (selected) select.value = selected.id;
    selectOption(kind, selected);
    select.onchange = () => selectOption(kind, options.find(option => option.id === select.value));
  }

  async function action(button, task) {
    button.disabled = true;
    try { await task(); }
    catch (error) { showAlert('Environment', escapeHtml(String(error)), '[X]'); }
    finally { button.disabled = false; }
  }

  async function extractAnt() {
    const option = selections.ant;
    if (option?.source_type !== 'bundled_zip') return;
    const result = await invoke('extract_ant', { zipPath: option.root_path });
    if (!result.success) throw new Error(result.message);
    selectOption('ant', {
      id: 'extracted_' + result.extracted_dir,
      name: 'Apache Ant (Extracted)', root_path: result.extracted_dir,
      executable_path: result.executable_path, source_type: 'bundled_extracted', is_ready_to_use: true,
    });
    await loadOptions('ant');
  }

  for (const kind of ['java', 'ant']) {
    for (const id of ['btn-close-modal-' + kind, 'modal-btn-close-' + kind]) {
      document.getElementById(id).addEventListener('click', () => {
        document.getElementById('modal-' + kind).style.display = 'none';
      });
    }
    const browse = document.getElementById(kind === 'java' ? 'modal-btn-browse-jdk' : 'modal-btn-browse-ant');
    browse.addEventListener('click', () => action(browse, async () => {
      const folder = await invoke('pick_folder');
      if (!folder) return;
      const option = { id: 'custom_' + folder, name: 'Custom (' + folder + ')', root_path: folder, source_type: 'custom', is_ready_to_use: true };
      if (kind === 'ant') option.executable_path = folder + '\\bin\\ant.bat';
      selectOption(kind, option);
      await loadOptions(kind);
    }));
    const test = document.getElementById('modal-btn-test-' + kind);
    test.addEventListener('click', () => action(test, async () => {
      const option = selections[kind];
      if (option?.source_type === 'bundled_zip') throw new Error('Extract the selected Ant ZIP before testing.');
      const executablePath = kind === 'java'
        ? (option?.java_executable || (option ? option.root_path + '\\bin\\java.exe' : 'java'))
        : (option?.executable_path || environment?.ant_where_path || 'ant');
      const result = await invoke('test_' + kind, { executablePath });
      showAlert(kind === 'java' ? 'Java Test Result' : 'Ant Test Result',
        '<b>Success:</b> ' + (result.success ? 'Yes' : 'No') + '<br><b>Version:</b> ' + escapeHtml(result.version_output || result.error_message || 'N/A') + '<br><b>Exit Code:</b> ' + result.exit_code,
        result.success ? '[OK]' : '[X]');
    }));
    const set = document.getElementById('modal-btn-set-' + kind + '-env');
    set.addEventListener('click', () => action(set, async () => {
      if (kind === 'ant') await extractAnt();
      const root = selections[kind]?.root_path || environment?.[kind + '_home'];
      if (!root) throw new Error('Select or browse a directory first.');
      const info = await invoke('set_' + kind + '_env_quick', kind === 'java' ? { javaPath: root } : { antPath: root });
      renderEnvironment(info);
      await refreshEnvironment();
      showAlert('Environment Updated', escapeHtml((kind === 'java' ? 'JAVA_HOME' : 'ANT_HOME') + ' = ' + root), '[OK]');
    }));
  }
  const extract = document.getElementById('modal-btn-extract-ant');
  extract.addEventListener('click', () => action(extract, extractAnt));

  return async function openEnvironmentModal(kind) {
    document.querySelectorAll('.win95-modal-backdrop').forEach(modal => { modal.style.display = 'none'; });
    document.getElementById('modal-' + kind).style.display = 'flex';
    try {
      renderEnvironment(await invoke('check_system_environment'));
      await loadOptions(kind);
    } catch (error) { showAlert('Environment', escapeHtml(String(error)), '[X]'); }
  };
}
