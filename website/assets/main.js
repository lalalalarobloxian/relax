/* Relax™ marketing site - vanilla JS, no dependencies, no trackers. */
(function () {
  'use strict';

  var $ = function (s, r) { return (r || document).querySelector(s); };
  var $$ = function (s, r) { return Array.prototype.slice.call((r || document).querySelectorAll(s)); };
  var BTC = 'bc1qw8ea3s6q0djcz3296k2vzsy3jdanlcg2wzrlvy';

  /* ---------- toast ---------- */
  var toastTimer;
  function toast(msg) {
    var el = $('#toast');
    if (!el) return;
    el.textContent = msg;
    el.classList.add('show');
    clearTimeout(toastTimer);
    toastTimer = setTimeout(function () { el.classList.remove('show'); }, 2600);
  }

  /* ---------- theme ---------- */
  var THEME_KEY = 'relax.site.theme';
  function applyTheme(t) {
    document.documentElement.setAttribute('data-theme', t);
    var btn = $('#themeBtn');
    if (btn) btn.setAttribute('aria-label', t === 'light' ? 'Switch to dark theme' : 'Switch to light theme');
  }
  try {
    var saved = localStorage.getItem(THEME_KEY);
    if (saved === 'light' || saved === 'dark') applyTheme(saved);
    else if (window.matchMedia && matchMedia('(prefers-color-scheme: light)').matches) applyTheme('light');
  } catch (e) {}
  var themeBtn = $('#themeBtn');
  if (themeBtn) themeBtn.addEventListener('click', function () {
    var next = document.documentElement.getAttribute('data-theme') === 'light' ? 'dark' : 'light';
    applyTheme(next);
    try { localStorage.setItem(THEME_KEY, next); } catch (e) {}
  });

  /* ---------- header + mobile nav ---------- */
  var header = $('#siteHeader');
  function onScroll() { if (header) header.classList.toggle('scrolled', window.scrollY > 8); }
  onScroll();
  window.addEventListener('scroll', onScroll, { passive: true });

  var menuBtn = $('#menuBtn'), navLinks = $('#navLinks');
  if (menuBtn && navLinks) {
    menuBtn.addEventListener('click', function () {
      var open = navLinks.classList.toggle('open');
      menuBtn.setAttribute('aria-expanded', open ? 'true' : 'false');
    });
    $$('a', navLinks).forEach(function (a) {
      a.addEventListener('click', function () {
        navLinks.classList.remove('open');
        menuBtn.setAttribute('aria-expanded', 'false');
      });
    });
  }

  /* ---------- OS detection + downloads ---------- */
  var OS = (function detect() {
    var ua = navigator.userAgent || '';
    var platform = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || '';
    if (/android/i.test(ua)) return 'android';
    if (/windows|win32|win64/i.test(platform) || /windows/i.test(ua)) return 'windows';
    if (/iphone|ipad|ipod/i.test(ua)) return 'ios';
    if (/mac/i.test(platform) || /mac os x/i.test(ua)) return 'macos';
    if (/linux/i.test(platform) || /linux/i.test(ua)) return 'linux';
    return 'other';
  })();

  var TARGETS = {
    windows: { os: 'Windows', sub: 'Desktop app + local music server', label: 'Download for Windows', href: 'downloads/Relax-Setup.exe', size: '2.4 MB', card: 'dl-windows' },
    android: { os: 'Android', sub: 'Phone & tablet app (APK)', label: 'Download for Android', href: 'downloads/Relax-release.apk', size: '40 MB', card: 'dl-android' },
    ios: { os: 'iOS', sub: 'No native iOS build yet', label: 'Open the web app', href: 'app/', size: '', card: 'dl-web' },
    macos: { os: 'macOS', sub: 'No native macOS build yet', label: 'Open the web app', href: 'app/', size: '', card: 'dl-web' },
    linux: { os: 'Linux', sub: 'No native Linux build yet', label: 'Open the web app', href: 'app/', size: '', card: 'dl-web' },
    other: { os: 'your device', sub: 'Use the web app or build from source', label: 'Open the web app', href: 'app/', size: '', card: 'dl-web' }
  };

  var target = TARGETS[OS] || TARGETS.other;
  function setText(sel, text) { var el = $(sel); if (el) el.textContent = text; }

  setText('#osBannerTitle', 'Looks like you\u2019re on ' + target.os);
  setText('#osBannerSub', target.sub);
  setText('#osBannerBtn', target.label + (target.size ? ' \u00b7 ' + target.size : ''));
  var bannerBtn = $('#osBannerBtn');
  if (bannerBtn) bannerBtn.setAttribute('href', target.href);

  var heroBtn = $('#heroDownload');
  if (heroBtn) {
    heroBtn.setAttribute('href', target.href);
    setText('#heroDownloadLabel', target.label + (target.size ? ' \u00b7 ' + target.size : ''));
  }
  setText('#detectedOs', target.os);
  $$('.dl-card').forEach(function (c) { c.classList.toggle('recommended', c.id === target.card); });

  /* manual OS switcher: the three cards always work for everyone */
  $$('[data-dl]').forEach(function (a) {
    a.addEventListener('click', function () {
      var href = a.getAttribute('href') || '';
      if (/\.(exe|apk)$/i.test(href)) {
        toast('Starting download: ' + href.split('/').pop());
      }
    });
  });

  /* ---------- bitcoin ---------- */
  var addrEl = $('#btcAddr');
  if (addrEl) {
    addrEl.textContent = BTC;
    var qr = $('#btcQr');
    if (qr) {
      qr.addEventListener('error', function () {
        var wrap = qr.parentNode;
        wrap.innerHTML = '<p class="qr-fallback">QR unavailable offline.<br>Copy the address instead.</p>';
      });
      qr.src = 'https://api.qrserver.com/v1/create-qr-code/?size=220x220&margin=8&data=' + encodeURIComponent('bitcoin:' + BTC);
    }
    $$('[data-copy-btc]').forEach(function (btn) {
      btn.addEventListener('click', function () {
        var done = function () { toast('Bitcoin address copied'); };
        if (navigator.clipboard && navigator.clipboard.writeText) {
          navigator.clipboard.writeText(BTC).then(done, fallback);
        } else fallback();
        function fallback() {
          var ta = document.createElement('textarea');
          ta.value = BTC; document.body.appendChild(ta); ta.select();
          try { document.execCommand('copy'); done(); } catch (e) { toast('Copy failed - select the address manually'); }
          document.body.removeChild(ta);
        }
      });
    });
  }

  /* ---------- local account (browser only) ---------- */
  var USERS_KEY = 'relax.site.users.v1';
  var SESSION_KEY = 'relax.site.session.v1';
  var dialog = $('#auth');

  function readUsers() { try { return JSON.parse(localStorage.getItem(USERS_KEY) || '{}'); } catch (e) { return {}; } }
  function writeUsers(u) { try { localStorage.setItem(USERS_KEY, JSON.stringify(u)); } catch (e) {} }
  function readSession() { try { return JSON.parse(localStorage.getItem(SESSION_KEY) || 'null'); } catch (e) { return null; } }
  function writeSession(s) {
    try { s ? localStorage.setItem(SESSION_KEY, JSON.stringify(s)) : localStorage.removeItem(SESSION_KEY); } catch (e) {}
  }

  function hasCrypto() { return !!(window.crypto && window.crypto.subtle && window.TextEncoder); }
  function toHex(buf) {
    return Array.prototype.map.call(new Uint8Array(buf), function (b) { return b.toString(16).padStart(2, '0'); }).join('');
  }
  function randomSalt() {
    var bytes = new Uint8Array(16);
    crypto.getRandomValues(bytes);
    return Array.prototype.map.call(bytes, function (b) { return b.toString(16).padStart(2, '0'); }).join('');
  }
  function hashPassword(salt, password) {
    /* one round of SHA-256, matching the app's honest local-account model. Not a production KDF. */
    return crypto.subtle.digest('SHA-256', new TextEncoder().encode(salt + ':' + password)).then(toHex);
  }

  function showError(msg) {
    var el = $('#authError');
    if (!el) return;
    el.textContent = msg;
    el.classList.add('show');
  }
  function clearError() { var el = $('#authError'); if (el) { el.textContent = ''; el.classList.remove('show'); } }

  var authMode = 'login';
  function setAuthMode(mode) {
    authMode = mode;
    $$('#authTabs button').forEach(function (b) { b.classList.toggle('active', b.dataset.mode === mode); b.setAttribute('aria-selected', b.dataset.mode === mode ? 'true' : 'false'); });
    var confirm = $('#confirmField');
    if (confirm) confirm.hidden = mode !== 'register';
    setText('#authTitle', mode === 'register' ? 'Create your account' : 'Welcome back');
    setText('#authSubmit', mode === 'register' ? 'Create account' : 'Log in');
    setText('#authSwitchHint', mode === 'register' ? 'Already have one? Log in above.' : 'New here? Create an account - it takes a second.');
    clearError();
  }

  function renderAccount() {
    var session = readSession();
    var holder = $('#accountSlot');
    if (!holder) return;
    if (session && session.u) {
      var name = session.u;
      holder.innerHTML = '<button class="nav-user" id="userChip" aria-label="Account menu for ' + escapeHtml(name) + '"><span class="avatar">' + escapeHtml(name.charAt(0).toUpperCase()) + '</span><span>' + escapeHtml(name) + '</span></button>';
      $('#userChip').addEventListener('click', openAuth);
    } else {
      holder.innerHTML = '<button class="btn btn-ghost btn-sm" id="loginBtn"><span class="btn-login-label">Log in</span><span aria-hidden="true">\u2192</span></button>';
      $('#loginBtn').addEventListener('click', openAuth);
    }
  }

  function renderAuthBody() {
    var session = readSession();
    var body = $('#authBody');
    if (!body) return;
    if (session && session.u) {
      var user = readUsers()[session.u.toLowerCase()] || {};
      var since = user.created ? new Date(user.created).toLocaleDateString(undefined, { year: 'numeric', month: 'long', day: 'numeric' }) : '';
      body.innerHTML =
        '<div class="profile-box">' +
        '<div class="avatar-lg">' + escapeHtml(session.u.charAt(0).toUpperCase()) + '</div>' +
        '<div class="uname">' + escapeHtml(session.u) + '</div>' +
        '<div class="since">Local account \u00b7 joined ' + escapeHtml(since || 'today') + '</div>' +
        '<div class="profile-actions">' +
        '<a class="btn btn-primary" href="app/">Open the Relax app</a>' +
        '<button class="btn btn-ghost" id="logoutBtn">Log out</button>' +
        '</div></div>';
      $('#logoutBtn').addEventListener('click', function () {
        writeSession(null);
        renderAccount(); renderAuthBody();
        if (dialog) dialog.close();
        toast('Logged out');
      });
      return;
    }
    body.innerHTML = AUTH_FORM_HTML;
    setAuthMode(authMode);
    $('#authTabs').addEventListener('click', function (e) {
      var b = e.target.closest('button[data-mode]');
      if (b) setAuthMode(b.dataset.mode);
    });
    $('#authForm').addEventListener('submit', onSubmit);
  }

  function escapeHtml(s) {
    return String(s).replace(/[&<>"']/g, function (c) { return ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]; });
  }

  var AUTH_FORM_HTML =
    '<h3 id="authTitle">Welcome back</h3>' +
    '<p class="auth-sub" id="authSwitchHint">New here? Create an account - it takes a second.</p>' +
    '<div class="auth-tabs" id="authTabs" role="tablist" aria-label="Account mode">' +
    '<button type="button" role="tab" data-mode="login" class="active" aria-selected="true">Log in</button>' +
    '<button type="button" role="tab" data-mode="register" aria-selected="false">Create account</button>' +
    '</div>' +
    '<div class="auth-error" id="authError" role="alert"></div>' +
    '<form id="authForm" novalidate>' +
    '<div class="field"><label for="authUser">Username</label><input id="authUser" name="username" autocomplete="username" minlength="3" maxlength="32" required></div>' +
    '<div class="field"><label for="authPass">Password</label><input id="authPass" name="password" type="password" autocomplete="current-password" minlength="4" required></div>' +
    '<div class="field" id="confirmField" hidden><label for="authPass2">Confirm password</label><input id="authPass2" name="password2" type="password" autocomplete="new-password"></div>' +
    '<button class="btn btn-primary auth-submit" id="authSubmit" type="submit">Log in</button>' +
    '</form>' +
    '<p class="auth-hint">' + lockIcon() + '<span>Local account: stored only in this browser (salted SHA-256, never sent anywhere). The Relax app has its own on-device account.</span></p>';

  function lockIcon() {
    return '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><rect x="4" y="10" width="16" height="11" rx="2"/><path d="M8 10V7a4 4 0 0 1 8 0v3"/></svg>';
  }

  function onSubmit(e) {
    e.preventDefault();
    clearError();
    if (!hasCrypto()) { showError('This browser does not support WebCrypto, so local accounts are unavailable.'); return; }
    var username = ($('#authUser').value || '').trim();
    var password = $('#authPass').value || '';
    if (username.length < 3) { showError('Username needs at least 3 characters.'); return; }
    if (password.length < 4) { showError('Password needs at least 4 characters.'); return; }
    var users = readUsers();
    var key = username.toLowerCase();

    if (authMode === 'register') {
      var password2 = $('#authPass2').value || '';
      if (password !== password2) { showError('Passwords do not match.'); return; }
      if (users[key]) { showError('That username already exists in this browser. Try logging in.'); return; }
      var salt = randomSalt();
      hashPassword(salt, password).then(function (hash) {
        users[key] = { u: username, salt: salt, hash: hash, created: new Date().toISOString() };
        writeUsers(users);
        writeSession({ u: username });
        finishAuth('Welcome, ' + username + '!');
      });
    } else {
      var user = users[key];
      if (!user) { showError('No account with that username in this browser. Create one instead?'); return; }
      hashPassword(user.salt, password).then(function (hash) {
        if (hash !== user.hash) { showError('Wrong password. Try again.'); return; }
        writeSession({ u: user.u });
        finishAuth('Welcome back, ' + user.u + '!');
      });
    }
  }

  function finishAuth(msg) {
    renderAccount(); renderAuthBody();
    if (dialog) dialog.close();
    toast(msg);
  }

  function openAuth() {
    if (!dialog) return;
    clearError();
    renderAuthBody();
    if (typeof dialog.showModal === 'function') dialog.showModal();
    else dialog.setAttribute('open', '');
    var first = $('#authUser');
    if (first) setTimeout(function () { first.focus(); }, 60);
  }

  var authClose = $('#authClose');
  if (authClose && dialog) authClose.addEventListener('click', function () { dialog.close(); });
  if (dialog) dialog.addEventListener('click', function (e) { if (e.target === dialog) dialog.close(); });

  renderAccount();

  /* ---------- reveal on scroll ---------- */
  var reveals = $$('.reveal');
  if ('IntersectionObserver' in window && !(window.matchMedia && matchMedia('(prefers-reduced-motion: reduce)').matches)) {
    var io = new IntersectionObserver(function (entries) {
      entries.forEach(function (en) {
        if (en.isIntersecting) { en.target.classList.add('in'); io.unobserve(en.target); }
      });
    }, { rootMargin: '0px 0px -8% 0px', threshold: 0.08 });
    reveals.forEach(function (el) { io.observe(el); });
  } else {
    reveals.forEach(function (el) { el.classList.add('in'); });
  }

  /* ---------- shared Relax links (?track=<base64url payload>) ---------- */
  (function sharedTrack() {
    function readPayload() {
      try {
        var q = new URLSearchParams(location.search).get('track');
        if (q) return q;
        var h = String(location.hash || '').replace(/^#/, '');
        if (!h) return '';
        var qi = h.indexOf('?');
        var hp = new URLSearchParams(qi >= 0 ? h.slice(qi + 1) : h).get('track');
        if (hp) return hp;
        var m = h.match(/(?:^|&)track=([^&]+)/);
        return m ? decodeURIComponent(m[1]) : '';
      } catch (e) { return ''; }
    }
    function decodePayload(p) {
      try {
        var s = String(p || '').replace(/-/g, '+').replace(/_/g, '/').replace(/[^A-Za-z0-9+/=]/g, '');
        while (s.length % 4) s += '=';
        var bin = atob(s);
        var bytes = new Uint8Array(bin.length);
        for (var i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
        var json = new TextDecoder().decode(bytes);
        if (json.charAt(0) !== '{') return null;
        var o = JSON.parse(json);
        if (!o || typeof o !== 'object') return null;
        var provider = String(o.provider || '').toLowerCase();
        if (['ytmusic', 'spotify', 'soundcloud', 'archive', 'podcast', 'radio', 'local', 'demo', 'amazon', 'generic'].indexOf(provider) < 0) return null;
        var id = String(o.id || '').slice(0, 2048), title = String(o.title || '').slice(0, 300);
        if (!id.trim() && !title.trim()) return null;
        var art = String(o.art_url || '');
        if (!/^https?:\/\//i.test(art)) art = '';
        return {
          provider: provider, id: id, title: title,
          artist: String(o.artist || '').slice(0, 300), album: String(o.album || '').slice(0, 300),
          source: String(o.source || provider).slice(0, 120), art: art,
          duration_ms: Math.max(0, Math.min(86400000, +o.duration_ms || 0))
        };
      } catch (e) { return null; }
    }
    function providerUrl(t) {
      var id = String(t.id || '').trim();
      if (!id) return '';
      var http = /^https?:\/\//i.test(id);
      if (t.provider === 'ytmusic') return http ? id : 'https://music.youtube.com/watch?v=' + encodeURIComponent(id);
      if (t.provider === 'spotify') {
        if (http) return id;
        var m = id.match(/^spotify:(track|album|playlist|episode|artist):([A-Za-z0-9]+)$/);
        if (m) return 'https://open.spotify.com/' + m[1] + '/' + m[2];
        return /^[A-Za-z0-9]+$/.test(id) ? 'https://open.spotify.com/track/' + id : '';
      }
      if (t.provider === 'soundcloud') {
        if (http) return id;
        return /^\d+$/.test(id) ? 'https://w.soundcloud.com/player/?url=' + encodeURIComponent('https://api.soundcloud.com/tracks/' + id) : '';
      }
      if (t.provider === 'archive') return 'https://archive.org/details/' + encodeURIComponent(id);
      if (t.provider === 'podcast') return http ? id : '';
      return '';
    }
    function fmtDuration(ms) {
      var s = Math.round((ms || 0) / 1000);
      if (!s) return '';
      var m = Math.floor(s / 60), r = s % 60;
      return m + ':' + String(r).padStart(2, '0');
    }
    var payload = readPayload();
    var section = $('#sharedTrack'), card = $('#sharedCard');
    if (!payload || !section || !card) return;
    var t = decodePayload(payload);
    if (!t) {
      card.innerHTML = '<div class="shared-empty"><b>This Relax link is invalid or incomplete.</b><p class="muted small">Ask the sender to share the song again from Relax.</p></div>';
      section.hidden = false;
      return;
    }
    var localUrl = 'http://127.0.0.1:8787/?track=' + encodeURIComponent(payload);
    var ext = providerUrl(t);
    var isLocal = t.provider === 'local';
    var art = t.art ? '<img class="shared-art" src="' + escapeHtml(t.art) + '" alt="" loading="lazy" referrerpolicy="no-referrer" onerror="this.style.display=\'none\'">' : '<span class="shared-art shared-art-ph" aria-hidden="true"><svg><use href="#i-music"/></svg></span>';
    var sub = [t.artist, t.album, t.source].filter(Boolean).map(escapeHtml).join(' · ');
    var dur = fmtDuration(t.duration_ms);
    var actions = '';
    if (!isLocal) {
      actions += '<a class="btn btn-primary" href="' + escapeHtml(localUrl) + '"><svg aria-hidden="true"><use href="#i-play"/></svg> Open in Relax</a>';
    }
    if (ext) {
      actions += '<a class="btn btn-ghost" href="' + escapeHtml(ext) + '" target="_blank" rel="noopener noreferrer">Open on ' + escapeHtml(t.source || t.provider) + '</a>';
    }
    actions += '<button class="btn btn-ghost" type="button" id="sharedCopy"><svg aria-hidden="true"><use href="#i-copy"/></svg> Copy link</button>';
    card.innerHTML =
      '<div class="shared-head"><span class="eyebrow"><span class="dot"></span>Shared on Relax</span>' + art +
      '<div class="shared-meta"><h1 id="sharedTitle">' + escapeHtml(t.title || 'Unknown title') + '</h1>' +
      '<p class="shared-sub">' + (sub || 'Unknown artist') + (dur ? ' · ' + dur : '') + '</p>' +
      '<p class="muted small shared-note">' + (isLocal
        ? 'This song is a local file on the sender’s device. It cannot travel in a link, so it will not play here.'
        : 'Press <b>Open in Relax</b> on the device where Relax is installed (it opens the local app at 127.0.0.1:8787). Relax is not running? Open it first, then press the button again.') +
      '</p><div class="shared-actions">' + actions + '</div></div></div>';
    section.hidden = false;
    var copyBtn = $('#sharedCopy');
    if (copyBtn) copyBtn.addEventListener('click', function () {
      var done = function () { toast('Relax link copied'); };
      if (navigator.clipboard && navigator.clipboard.writeText) navigator.clipboard.writeText(location.href).then(done, fallback);
      else fallback();
      function fallback() {
        var ta = document.createElement('textarea');
        ta.value = location.href; document.body.appendChild(ta); ta.select();
        try { document.execCommand('copy'); done(); } catch (e) { toast('Copy failed - copy the address bar instead'); }
        document.body.removeChild(ta);
      }
    });
    document.title = (t.title || 'Shared song') + (t.artist ? ' — ' + t.artist : '') + ' · Relax™';
  })();

  /* ---------- misc ---------- */
  setText('#year', new Date().getFullYear());
})();
