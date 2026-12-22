export function configurationLines(path, content) {
  const name = (path || '').split(/[\\/]/).pop().toLowerCase();
  const isXml = name === 'web.xml' || name === '.classpath' || name === '.project';
  const source = isXml ? content.replace(/<!--[\s\S]*?-->/g, comment => comment.replace(/[^\n]/g, ' ')) : content;
  const lines = source.split('\n');
  const marked = [];
  let propertyDir = false;
  let javaComment = false;
  for (let index = 0; index < lines.length; index++) {
    const line = lines[index];
    const trimmed = line.trim();
    if (name.endsWith('.java')) {
      if (trimmed.startsWith('/*')) javaComment = true;
      if (javaComment) { if (trimmed.includes('*/')) javaComment = false; continue; }
    }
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
        match = (propertyDir && /<param-(name|value)>/i.test(line))
          || /<(?:request|response)-character-encoding>/i.test(trimmed);
        if (propertyDir && /<\/param-value>/i.test(line)) propertyDir = false;
        break;
      case '.classpath':
        match = /org\.eclipse\.jst\.server\.core\.container|runtimeTarget|j2ee\.internal\.(web|module)\.container|WEB-INF[\\/]lib|<\/classpath>/i.test(line);
        break;
      case '.project':
        match = /<\/?natures>|jsNature/.test(line);
        break;
      case 'createuserallurldao.java':
        match = /^\s*(?:String\s+)?(?:domainurl|urltx)\s*=/.test(line);
        break;
      case 'functiongroupdao.java':
      case 'bizmenuaction.java':
      case 'portalmainaction.java':
      case 'portalmaindao.java':
        match = /\.setUrl\s*\(/.test(line) && /resultSet\.getString\s*\(\s*"(?:URL|URL_TX)"|(?:outputRowBean|daoOutputMenuItemBean)\.getUrl\s*\(/.test(line);
        break;
      default:
        if (name.endsWith('.java')) {
          match = /^\s*(?:String\s+)?(?:domainurl|urltx)\s*=/.test(line)
            || (/\.setUrl\s*\(/.test(line) && /resultSet\.getString\s*\(\s*"(?:URL|URL_TX)"|(?:outputRowBean|daoOutputMenuItemBean)\.getUrl\s*\(/.test(line));
        }
        break;
    }
    if (match) marked.push(index);
  }
  return marked;
}

