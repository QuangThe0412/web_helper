export function configurationLines(path, content) {
  const name = (path || '').split(/[\\/]/).pop().toLowerCase();
  const lines = content.split('\n');
  const marked = [];
  let propertyDir = false;
  let xmlComment = false;
  for (let index = 0; index < lines.length; index++) {
    const line = lines[index];
    const trimmed = line.trim();
    if (trimmed.startsWith('<!--')) xmlComment = true;
    if (xmlComment) { if (trimmed.includes('-->')) xmlComment = false; continue; }
    if (!trimmed || /^(#|!|\/\/)/.test(trimmed)) continue;
    let match = false;
    switch (name) {
      case 'database.properties':
        match = /^(driver|url|user|pswd|password|database_name|initarray|maxarray)\s*[,=:]/i.test(trimmed);
        break;
      case 'ssoclient.properties':
      case 'ssoclien.properties':
        match = /^Portal(ContextPath|Domain)\s*[,=:]/i.test(trimmed);
        break;
      case 'ssoserver.properties':
        match = /^(SsoServerUrl|PortalContextPath|ContextPath)\s*[,=:]/i.test(trimmed);
        break;
      case 'stcliblog4j.properties':
        match = /^log4j\.appender\..*\.File\s*[=:]/i.test(trimmed);
        break;
      case 'propertie.location':
        match = true;
        break;
      case 'web.xml':
        if (/<param-name>\s*property-dir\s*<\/param-name>/i.test(line)) propertyDir = true;
        match = propertyDir && /<param-(name|value)>/i.test(line);
        if (propertyDir && /<\/param-value>/i.test(line)) propertyDir = false;
        break;
      case '.classpath':
        match = /runtimeTarget|j2ee\.internal\.(web|module)\.container|WEB-INF[\\/]lib|<\/classpath>/i.test(line);
        break;
      case '.project':
        match = /<\/?natures>|jsNature/.test(line);
        break;
      case 'functiongroupdao.java':
      case 'bizmenuaction.java':
      case 'portalmainaction.java':
      case 'createuserallurldao.java':
        match = /\.setUrl\s*\(|DOMAIN_URL_TX|(?:domainurl|urltx)\s*=.*\.replace|\.replace(?:All)?\s*\(/.test(line);
        break;
    }
    if (match) marked.push(index);
  }
  return marked;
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
  for (const index of configurationLines(tab.previewFilePath, editor.value)) {
    const top = padding + index * lineHeight - editor.scrollTop;
    if (top + lineHeight < 0 || top > editor.clientHeight) continue;
    const highlight = document.createElement('div');
    highlight.className = 'editor-line-highlight';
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
