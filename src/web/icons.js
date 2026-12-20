/* Relax™ — monochrome inline SVG icons. Black & white, currentColor, NO emojis, no external font. */
const ICONS = {
  home:'<path d="M3 11l9-8 9 8"/><path d="M5 10v10h14V10"/>',
  search:'<circle cx="11" cy="11" r="7"/><path d="M21 21l-4.3-4.3"/>',
  sparkles:'<path d="M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8z"/><path d="M19 3v3M20.5 4.5h-3M5 18v2M6 19H4"/>',
  library:'<path d="M4 4h4v16H4zM12 4h4v16h-4zM18 5l3 .8-4 15-3-.8z"/>',
  settings:'<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.6 1.6 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.6 1.6 0 0 0-1.8-.3 1.6 1.6 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.6 1.6 0 0 0-1-1.5 1.6 1.6 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.6 1.6 0 0 0 .3-1.8 1.6 1.6 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.6 1.6 0 0 0 1.5-1 1.6 1.6 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.6 1.6 0 0 0 1.8.3H9a1.6 1.6 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.6 1.6 0 0 0 1 1.5 1.6 1.6 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.6 1.6 0 0 0-.3 1.8V9a1.6 1.6 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.6 1.6 0 0 0-1.5 1z"/>',
  help:'<circle cx="12" cy="12" r="9"/><path d="M9.5 9a2.5 2.5 0 1 1 4 2c-1 .7-1.5 1.3-1.5 2.5"/><circle cx="12" cy="17" r="0.6" fill="currentColor" stroke="none"/>',
  tag:'<path d="M3 12V4h8l10 10-8 8z"/><circle cx="7.5" cy="8.5" r="1.4"/>',
  heart:'<path d="M12 21s-8-5-8-11a4.5 4.5 0 0 1 8-3 4.5 4.5 0 0 1 8 3c0 6-8 11-8 11z"/>',
  music:'<circle cx="6" cy="18" r="3"/><circle cx="18" cy="15" r="3"/><path d="M9 18V5l12-2v13"/>',
  download:'<path d="M12 3v12M7 10l5 5 5-5"/><path d="M4 19h16"/>',
  queue:'<path d="M3 6h13M3 12h13M3 18h9"/><circle cx="18.5" cy="17.5" r="2.5"/><path d="M21 15V9l-3 .8"/>',
  chart:'<path d="M4 20V10M10 20V4M16 20v-7M22 20H2"/>',
  plug:'<path d="M9 7V3M15 7V3M7 7h10v4a5 5 0 0 1-10 0zM12 16v5"/>',
  cloud:'<path d="M7 18a4 4 0 0 1 0-8 5 5 0 0 1 9.6-1.5A4 4 0 0 1 18 18z"/>',
  gift:'<path d="M4 11h16v9H4zM3 8h18v3H3zM12 8v12"/><path d="M12 8a3 3 0 1 1 3-3c-1.5 0-3 1-3 3zM12 8a3 3 0 1 0-3-3c1.5 0 3 1 3 3z"/>',
  star:'<path d="M12 3l2.7 5.5L21 9.2l-4.5 4.4L17.5 21 12 18l-5.5 3 1-7.4L3 9.2l6.3-.7z"/>',
  shuffle:'<path d="M3 7h3l10 10h4M3 17h3l3-3M14 7h4l3 3M17 4l3 3-3 3M17 14l3 3-3 3"/>',
  skipBack:'<path d="M19 5l-10 7 10 7zM5 5v14"/>',
  play:'<path d="M6 4l14 8-14 8z"/>',
  pause:'<path d="M6 4h4v16H6zM14 4h4v16h-4z"/>',
  skipForward:'<path d="M5 5l10 7-10 7zM19 5v14"/>',
  repeat:'<path d="M17 2l4 4-4 4M3 12V9a3 3 0 0 1 3-3h15M7 22l-4-4 4-4M21 12v3a3 3 0 0 1-3 3H3"/>',
  repeat1:'<path d="M17 2l4 4-4 4M3 12V9a3 3 0 0 1 3-3h15M7 22l-4-4 4-4M21 12v3a3 3 0 0 1-3 3H3M11 11l-1 .7V16"/>',
  thumbsUp:'<path d="M7 11v9H4v-9zM7 11l4-8a2 2 0 0 1 2 2v3h5a2 2 0 0 1 2 2.3l-1.5 7A2 2 0 0 1 16.5 20H7"/>',
  thumbsDown:'<path d="M17 13V4h3v9zM17 13l-4 8a2 2 0 0 1-2-2v-3H6a2 2 0 0 1-2-2.3L5.5 6A2 2 0 0 1 7.5 4H17"/>',
  upload:'<path d="M12 21V9M7 14l5-5 5 5"/><path d="M4 5h16"/>',
  volume:'<path d="M4 9v6h4l5 4V5L8 9zM16 8a4 4 0 0 1 0 8M18.5 5.5a8 8 0 0 1 0 13"/>',
  volumeX:'<path d="M4 9v6h4l5 4V5L8 9zM22 9l-5 6M17 9l5 6"/>',
  moon:'<path d="M21 13A9 9 0 1 1 11 3a7 7 0 0 0 10 10z"/>',
  sun:'<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M2 12h2M20 12h2M5 5l1.5 1.5M17.5 17.5L19 19M19 5l-1.5 1.5M6.5 17.5L5 19"/>',
  user:'<circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0 1 16 0"/>',
  noad:'<circle cx="12" cy="12" r="9"/><path d="M5 5l14 14"/>',
  x:'<path d="M6 6l12 12M18 6L6 18"/>',
  plus:'<path d="M12 5v14M5 12h14"/>',
  check:'<path d="M4 12l5 5L20 6"/>',
  clock:'<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
  mic:'<rect x="9" y="2" width="6" height="12" rx="3"/><path d="M5 10a7 7 0 0 0 14 0M12 19v3"/>',
  video:'<rect x="2" y="5" width="20" height="14" rx="3"/><path d="M10 9l5 3-5 3z"/>',
  openExternal:'<path d="M14 3h7v7"/><path d="M10 14L21 3"/><path d="M21 14v5a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5"/>',
  share:'<circle cx="18" cy="5" r="3"/><circle cx="6" cy="12" r="3"/><circle cx="18" cy="19" r="3"/><path d="M8.6 10.7l6.8-4M8.6 13.3l6.8 4"/>',
  discord:'<path d="M8 11h.01M16 11h.01"/><path d="M7.5 6.5C9 6 10.5 5.8 12 5.8s3 .2 4.5.7c1.5 2 2.2 4.4 2 7.2-1.2 1.4-2.8 2.3-4.5 2.8l-.9-1.4M7.5 6.5C6 8.5 5.3 10.9 5.5 13.7c1.2 1.4 2.8 2.3 4.5 2.8l.9-1.4"/><path d="M9.5 14.5c1.6.7 3.4.7 5 0"/>',
};

function icon(name, size) {
  const s = size || 18;
  return '<svg class="ic" width="' + s + '" height="' + s + '" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">' + (ICONS[name] || '') + '</svg>';
}

// scan [data-icon] elements
function paintIcons(root) {
  (root || document).querySelectorAll('[data-icon]').forEach(el => {
    el.innerHTML = icon(el.getAttribute('data-icon'));
    el.removeAttribute('data-icon'); // prevent re-trigger
  });
}
function initIconObserver() {
  paintIcons(document);
  const mo = new MutationObserver(() => { mo.disconnect(); paintIcons(document); mo.observe(document.body, { childList: true, subtree: true }); });
  mo.observe(document.body, { childList: true, subtree: true });
}
window.icon = icon; window.paintIcons = paintIcons;
if (document.readyState !== 'loading') initIconObserver();
else document.addEventListener('DOMContentLoaded', initIconObserver);
