const fonts = {
  'ms-gothic': '"MS Gothic", "Yu Gothic", Meiryo, monospace',
  'yu-gothic': '"Yu Gothic", "MS Gothic", Meiryo, monospace',
  meiryo: 'Meiryo, "MS Gothic", monospace',
  consolas: 'Consolas, "MS Gothic", "Yu Gothic", monospace',
};
export function setupPreviewFont(refresh) {
  const selector = document.getElementById('preview-font');
  if (!selector) {
    document.documentElement.style.setProperty('--preview-font', fonts['ms-gothic']);
    refresh();
    return;
  }
  let saved = 'ms-gothic';
  try { saved = localStorage.getItem('web-helper.preview-font') || saved; } catch { /* Use the Japanese default. */ }
  selector.value = fonts[saved] ? saved : 'ms-gothic';
  const apply = () => {
    document.documentElement.style.setProperty('--preview-font', fonts[selector.value] || fonts['ms-gothic']);
    refresh();
  };
  selector.addEventListener('change', () => {
    try { localStorage.setItem('web-helper.preview-font', selector.value); } catch { /* Font selection still applies for this session. */ }
    apply();
  });
  apply();
}
