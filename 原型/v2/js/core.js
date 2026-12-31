// 核心骨架：图标、状态、外壳、标签、侧栏、状态栏、浮层与通用交互
(function () {
  window.OS = window.OS || {};
  var OS = window.OS;
  OS.views = OS.views || {};
  OS.panels = OS.panels || {};

  OS.$ = function (sel, root) { return (root || document).querySelector(sel); };
  OS.$$ = function (sel, root) { return Array.prototype.slice.call((root || document).querySelectorAll(sel)); };

  // ---- 图标：Ant Design 路径，统一 1024 网格 ----
  OS.icon = function (name, cls) {
    var label = window.OpenStarkIconText && window.OpenStarkIconText[name];
    if (label) return '<span class="ico ico-letter ' + (cls || '') + '" aria-hidden="true">' + label + '</span>';
    var raw = window.OpenStarkIconSvg && window.OpenStarkIconSvg[name];
    if (raw) return '<svg class="ico ' + (cls || '') + '" viewBox="0 0 1024 1024" aria-hidden="true">' + raw + '</svg>';
    var d = window.OpenStarkIcons && window.OpenStarkIcons[name];
    if (!d) return '';
    return '<svg class="ico ' + (cls || '') + '" viewBox="0 0 1024 1024" aria-hidden="true"><path d="' + d + '"/></svg>';
  };
  OS._logoSeq = 0;
  // 文件类型图标：按扩展名/文件名映射到 material 图标
  var FILE_ICON_MAP = {
    'java': 'java', 'xml': 'xml', 'md': 'markdown', 'markdown': 'markdown', 'json': 'json',
    'jsonc': 'json', 'json5': 'json', 'html': 'html', 'htm': 'html', 'css': 'css',
    'yaml': 'yaml', 'yml': 'yaml', 'toml': 'toml', 'ini': 'settings', 'conf': 'settings',
    'config': 'settings', 'properties': 'settings', 'prop': 'settings', 'cfg': 'settings', 'env': 'settings',
    'ts': 'typescript', 'mts': 'typescript', 'cts': 'typescript', 'tsx': 'react',
    'js': 'javascript', 'mjs': 'javascript', 'cjs': 'javascript', 'jsx': 'react',
    'py': 'python', 'rs': 'rust', 'go': 'go',
    'svg': 'svg', 'png': 'image', 'jpg': 'image', 'jpeg': 'image', 'gif': 'image', 'webp': 'image',
    'bmp': 'image', 'ico': 'image', 'jpg': 'image',
    'log': 'log', 'pdf': 'pdf', 'zip': 'zip', 'gz': 'zip', 'rar': 'zip', 'tar': 'zip', '7z': 'zip',
    'exe': 'exe', 'dll': 'dll', 'so': 'document', 'lock': 'lock', 'key': 'key', 'pem': 'key',
    'crt': 'key', 'cer': 'key', 'ps1': 'powershell', 'vue': 'vue', 'gradle': 'gradle',
    'mvn': 'maven', 'doc': 'document', 'docx': 'document', 'txt': 'document', 'mdx': 'markdown',
    'sql': 'database', 'sqlite': 'database', 'db': 'database', 'mdb': 'database'
  };
  OS.fileIcon = function (name) {
    var base = (name || '').split('/').pop();
    var lower = base.toLowerCase();
    if (lower === 'readme.md' || lower === 'readme') return window.OpenStarkFileIcons['markdown'] || window.OpenStarkFileIcons['readme'] || '';
    if (lower === 'license' || lower === 'license.md') return window.OpenStarkFileIcons['license'] || '';
    if (lower === 'dockerfile') return window.OpenStarkFileIcons['docker'] || '';
    if (lower === 'makefile') return window.OpenStarkFileIcons['makefile'] || '';
    if (lower === 'pom.xml') return window.OpenStarkFileIcons['maven'] || window.OpenStarkFileIcons['xml'] || '';
    var ext = lower.indexOf('.') >= 0 ? lower.split('.').pop() : '';
    var key = ext || lower;
    var name2 = FILE_ICON_MAP[key] || 'document';
    var svg = (window.OpenStarkFileIcons && window.OpenStarkFileIcons[name2]) || '';
    // Java 文件：使用 IDEA 风格红底 J 图标，按顶层声明叠加类型徽标（接口 I / 枚举 E / 注解 A / record R）
    if (ext === 'java') {
      var kind = OS.javaDeclKind(name);
      var badge = { interface: ['I', '#00897b'], 'enum': ['E', '#ef6c00'], annotation: ['A', '#8e24aa'], record: ['R', '#43a047'] }[kind];
      var base = (window.OpenStarkJavaIcon || svg);
      if (base.indexOf('class="fi"') < 0) base = base.replace('<svg ', '<svg class="fi" ');
      if (badge) {
        return '<span class="fi-wrap">' + base + '<span class="fi-badge" style="background:' + badge[1] + '">' + badge[0] + '</span></span>';
      }
      return base;
    }
    return svg;
  };

  // 轻量 Java 顶层声明识别（替代 LSP：只需读文件文本，不需要语言服务器）
  OS.javaTypeCache = OS.javaTypeCache || {};
  OS.javaDeclKind = function (name) {
    if (OS.javaTypeCache[name]) return OS.javaTypeCache[name];
    var data = OS.data.code && OS.data.code[name];
    var kind = null;
    if (data && data.lines) {
      for (var i = 0; i < data.lines.length; i++) {
        // 去掉行注释与字符串，避免误判
        var ln = data.lines[i].replace(/\/\/.*$/, '').replace(/"/g, '');
        var m = ln.match(/(?:^|\s)(@interface|interface|enum|record|class)\s+[A-Za-z_$][\w$]*/);
        if (m) {
          kind = m[1] === '@interface' ? 'annotation' : m[1];
          break;
        }
      }
    }
    OS.javaTypeCache[name] = kind;
    return kind;
  };
  OS.logoIcon = function (variant) {
    var b = window.OpenStarkBrand && window.OpenStarkBrand.os;
    if (!b) return '';
    var svg = variant === 'small' ? b.small : b.svg;
    // 同一页面多次内联同一 SVG 时，渐变/裁剪 id 会冲突（尤其被 display:none 容器占用时），逐次加唯一后缀
    var seq = ++OS._logoSeq;
    svg = svg.replace(/id="([^"]+)"/g, function (m, id) { return 'id="' + id + '-' + seq + '"'; });
    svg = svg.replace(/url\(#([^)]+)\)/g, function (m, id) { return 'url(#' + id + '-' + seq + ')'; });
    return svg;
  };

  OS.esc = function (s) {
    return String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
  };
  OS.deepPath = function (obj, path) {
    var cur = obj;
    for (var i = 0; i < path.length; i++) cur = cur[path[i]];
    return cur;
  };
  OS.clone = function (o) { return JSON.parse(JSON.stringify(o)); };

  // ---- 全局状态 ----
  OS.state = {
    screen: 'editor',
    theme: 'light',
    accent: '#002FA7',
    side: 'files',
    sideCollapsed: false,
    sidebarW: 240,
    focus: false,
    tabs: [],
    activeTab: null,
    tabSeq: 1,
    notifications: [],
    unread: 0,
    notifSeq: 0,
    notifSize: { w: 320, h: 360 },
    scenario: {
      editor: 'normal',   // normal | external | lsp-missing | loading
      git: 'normal',      // normal | conflict | empty | loading
      db: 'normal',       // normal | empty | error | loading
      kb: 'normal',       // normal | empty
      search: 'normal'    // normal | loading | empty | error
    },
    pop: null,
    splitTab: null,
    activePane: 'primary',
    splitRatio: 0.5
  };

  OS.splitTabObj = function () {
    var st = OS.state;
    if (!st.splitTab) return null;
    var open = st.tabs.some(function (t) { return t.kind === 'editor' && t.payload && t.payload.name === st.splitTab; });
    if (!open) return null;
    var d = OS.data.code[st.splitTab];
    return {
      id: 'split:' + st.splitTab, kind: 'editor', preview: false,
      label: st.splitTab, payload: { name: st.splitTab, path: d ? d.path : st.splitTab }
    };
  };
  OS.currentTabId = function () {
    var st = OS.state;
    if (st.activePane === 'secondary' && st.splitTab) return 'split:' + st.splitTab;
    return st.activeTab;
  };
  OS.currentTab = function () {
    var st = OS.state;
    if (st.activePane === 'secondary' && st.splitTab) {
      var sp = OS.splitTabObj();
      if (sp) return sp;
      st.activePane = 'primary';
    }
    return st.tabs.filter(function (t) { return t.id === st.activeTab; })[0] || null;
  };
  OS.isActiveTab = function (id) { return OS.currentTabId() === id; };

  // ---- 标签页操作 ----
  OS.openTab = function (tab, opts) {
    opts = opts || {};
    var st = OS.state;
    var existing = st.tabs.filter(function (t) { return t.id === tab.id; })[0];
    if (existing) {
      if (tab.payload) existing.payload = tab.payload;
      st.activeTab = existing.id;
      st.activePane = 'primary';
      if (opts.preview === false) existing.preview = false;
      OS.render();
      return;
    }
    tab.preview = opts.preview === false ? false : !!tab.preview;
    st.tabs.push(tab);
    st.activeTab = tab.id;
    st.activePane = 'primary';
    OS.render();
  };
  OS.closeTab = function (id) {
    var st = OS.state;
    var idx = st.tabs.findIndex(function (t) { return t.id === id; });
    if (idx < 0) return;
    var tab = st.tabs[idx];
    if (tab.pinned) return;
    if (tab.kind === 'terminal' && OS.termRequestCloseTab) { OS.termRequestCloseTab(id); return; }
    if (tab.kind === 'connection' && OS.connRequestCloseTab) { OS.connRequestCloseTab(tab.payload.connId, function () { st.tabs = st.tabs.filter(function (x) { return x.id !== id; }); if (st.activeTab === id) st.activeTab = st.tabs[0] ? st.tabs[0].id : null; OS.render(); }); return; }
    if (tab.dirty) {
      OS.confirm('保存更改', '「' + tab.label + '」尚未保存，关闭前要保存吗？', function () {
        tab.dirty = false;
        OS.closeTab(id);
      }, '保存并关闭');
      return;
    }
    st.tabs.splice(idx, 1);
    if (st.activeTab === id) st.activeTab = st.tabs[Math.min(idx, st.tabs.length - 1)] ? st.tabs[Math.min(idx, st.tabs.length - 1)].id : null;
    if (st.splitTab && !st.tabs.some(function (x) { return x.kind === 'editor' && x.payload && x.payload.name === st.splitTab; })) {
      st.splitTab = null;
      if (st.activePane === 'secondary') st.activePane = 'primary';
    }
    OS.render();
  };
  OS.updateTabLabel = function (id, label) {
    var t = OS.state.tabs.filter(function (x) { return x.id === id; })[0];
    if (t) t.label = label;
  };
  OS.selectTab = function (id) {
    var st = OS.state;
    st.activeTab = id;
    st.activePane = 'primary';
    OS.closePop();
    OS.render();
  };
  OS.toggleSplit = function (id) {
    var st = OS.state;
    var name = null;
    if (String(id).indexOf('split:') === 0) name = String(id).slice(6);
    else { var tab = st.tabs.filter(function (t) { return t.id === id; })[0]; name = tab && tab.payload ? tab.payload.name : null; }
    if (!name) return;
    if (st.splitTab === name) {
      st.splitTab = null;
      st.activePane = 'primary';
    } else {
      st.splitTab = name;
      st.activePane = 'secondary';
    }
    OS.render();
  };
  OS.setSplitFile = function (name) {
    var st = OS.state;
    st.splitTab = name;
    st.activePane = 'secondary';
    OS.render();
  };
  OS.closeSplit = function () {
    OS.state.splitTab = null;
    OS.state.activePane = 'primary';
    OS.render();
  };
  // 点击文件：临时标签替换上一个临时标签
  OS.openFile = function (name, opts) {
    opts = opts || {};
    var data = OS.data.code[name];
    var path = data ? data.path : name;
    var tab = { id: 'file:' + name, label: name, kind: 'editor', payload: { name: name, path: path }, preview: true };
    var st = OS.state;
    if (opts.pin) {
      OS.openTab(tab, { preview: false });
      return;
    }
    // 复用现有标签则固定
    var existing = st.tabs.filter(function (t) { return t.id === tab.id; })[0];
    if (existing) {
      existing.preview = false;
      st.activeTab = existing.id;
      st.activePane = 'primary';
      OS.render();
      return;
    }
    // 替换现有临时标签
    var tempIdx = st.tabs.findIndex(function (t) { return t.preview; });
    if (tempIdx >= 0) {
      st.tabs.splice(tempIdx, 1, tab);
    } else {
      st.tabs.push(tab);
    }
    st.activeTab = tab.id;
    st.activePane = 'primary';
    OS.render();
  };

  // ---- 通知与 toast ----
  // 浮动通知只用于错误、前置条件不满足与后台事件；成功确认与常规操作不弹提示
  function pad2(n) { return (n < 10 ? '0' : '') + n; }
  function notifTime() { var d = new Date(); return pad2(d.getHours()) + ':' + pad2(d.getMinutes()); }
  function notifDom(tag, cls, text) {
    var el = document.createElement(tag);
    if (cls) el.className = cls;
    if (text != null) el.textContent = text;
    return el;
  }
  function kindIcon(kind) {
    return kind === 'danger' ? 'circle-x' : kind === 'warn' ? 'triangle-alert' : kind === 'success' ? 'circle-check' : 'info';
  }
  function notifProgressDom(progress) {
    var status = progress.status || 'running';
    var wrap = notifDom('div', 'notif-progress' + (status === 'done' ? ' is-done' : status === 'failed' ? ' is-failed' : ''));
    var head = notifDom('div', 'notif-progress-head');
    head.appendChild(notifDom('span', 'notif-progress-text', progress.text || '进度'));
    head.appendChild(notifDom('span', 'notif-progress-pct', Math.round(progress.percent || 0) + '%'));
    var track = notifDom('div', 'notif-progress-track');
    var bar = notifDom('div', 'notif-progress-bar');
    bar.style.width = Math.max(0, Math.min(100, progress.percent || 0)) + '%';
    track.appendChild(bar);
    wrap.appendChild(head);
    wrap.appendChild(track);
    return wrap;
  }
  function notifActionsDom(actions, n) {
    var row = notifDom('div', 'notif-actions');
    actions.forEach(function (a) {
      var b = notifDom('button', 'notif-act' + (a.primary ? ' is-primary' : '') + (a.danger ? ' is-danger' : ''), a.label);
      b.type = 'button';
      b.disabled = !!a.disabled;
      b.addEventListener('click', function (e) { e.stopPropagation(); if (a.run) a.run(n); });
      row.appendChild(b);
    });
    return row;
  }
  // 只把错误、前置条件不满足等需要用户注意的提示弹成浮动通知
  var TOAST_NOTICE_RE = /无法|失败|错误|不能|请先|请填写|请选择|请粘贴|请输入|请打开|请勾选|至少|最少|没有|不存在|已存在|未勾选|未实现|仅.*支持|不支持|不包含|不合法|过短|为空|当前没有|不可|已到第|超出|无结果|未找到|冲突|不一致|必须/;
  function isNoticeWorthy(title, msg, kind) {
    if (kind === 'danger') return true;
    if (kind === 'success') return false;
    return TOAST_NOTICE_RE.test(String(title == null ? '' : title) + ' ' + String(msg == null ? '' : msg));
  }
  OS.updateNotifBadge = function () {
    var badge = OS.$('[data-role="notif"] .badge');
    if (!badge) return;
    var n = OS.state.unread || 0;
    badge.hidden = n <= 0;
    badge.textContent = n > 9 ? '9+' : String(n);
  };
  OS.positionToastHost = function () {
    var host = OS.$('#toast-host');
    var app = OS.$('#app');
    if (!host) return;
    if (!app) { host.style.top = ''; host.style.bottom = ''; host.style.right = ''; return; }
    var r = app.getBoundingClientRect();
    host.style.top = 'auto';
    host.style.right = (window.innerWidth - r.right + 16) + 'px';
    host.style.bottom = (window.innerHeight - r.bottom + 24 + 12) + 'px';
  };
  OS.positionNotifPop = function (pop) {
    pop = pop || OS.$('#notif-pop');
    var app = OS.$('#app');
    if (!pop || !app) return;
    var r = app.getBoundingClientRect();
    var h = pop.getBoundingClientRect().height || (OS.state.notifSize && OS.state.notifSize.h) || 360;
    pop.style.left = (r.left + 52 + 8) + 'px';
    var bottomOffset = window.innerHeight - r.bottom + 40;
    var top = window.innerHeight - bottomOffset - h;
    var minTop = r.top + 8;
    if (top < minTop) bottomOffset = window.innerHeight - (minTop + h);
    pop.style.bottom = bottomOffset + 'px';
    pop.style.top = 'auto';
  };
  OS._toastByNotif = OS._toastByNotif || {};
  function buildToast(n, opts) {
    opts = opts || {};
    var host = OS.$('#toast-host');
    if (!host) return null;
    OS.positionToastHost();
    while (host.children.length >= 4) {
      var old = host.firstChild;
      if (old._destroy) old._destroy();
      old.remove();
    }
    var el = document.createElement('div');
    el.className = 'toast';
    el.setAttribute('role', 'status');
    el.innerHTML = '<span class="toast-ico"></span><div class="toast-body">' +
      '<div class="toast-head"><span class="toast-title"></span><button class="toast-x" type="button" aria-label="关闭通知">' + OS.icon('close', 'ico-sm') + '</button></div>' +
      '<span class="toast-msg"></span>' +
      '<div class="toast-extra"></div>' +
      '<button class="toast-toggle" type="button" hidden>展开</button>' +
      '</div>';
    var expanded = false;
    var timer = null;
    var closed = false;
    var msgEl = el.querySelector('.toast-msg');
    var toggle = el.querySelector('.toast-toggle');
    var extra = el.querySelector('.toast-extra');
    function sticky() {
      var cur = el._n || {};
      if (cur.actions && cur.actions.length) return true;
      if (cur.progress && cur.progress.status === 'running') return true;
      return false;
    }
    function arm() {
      if (timer) { clearTimeout(timer); timer = null; }
      if (closed || expanded || sticky()) return;
      timer = setTimeout(function () { destroy(); }, 3200);
    }
    function destroy() {
      closed = true;
      if (timer) { clearTimeout(timer); timer = null; }
      var cur = el._n;
      if (cur && cur.id && OS._toastByNotif[cur.id] && OS._toastByNotif[cur.id].el === el) delete OS._toastByNotif[cur.id];
      el.remove();
    }
    el._destroy = destroy;
    function refresh(n) {
      if (closed) return;
      el._n = n;
      el.dataset.kind = n.kind || 'info';
      el.querySelector('.toast-ico').innerHTML = OS.icon(kindIcon(n.kind), 'ico-sm');
      el.querySelector('.toast-title').textContent = String(n.title == null ? '' : n.title);
      msgEl.textContent = String(n.msg == null ? '' : n.msg);
      msgEl.hidden = !msgEl.textContent;
      if (!expanded) msgEl.classList.remove('is-expanded');
      extra.innerHTML = '';
      if (n.progress) extra.appendChild(notifProgressDom(n.progress));
      if (n.actions && n.actions.length) extra.appendChild(notifActionsDom(n.actions, n));
      toggle.hidden = true;
      if (!expanded && msgEl.scrollHeight > msgEl.clientHeight + 1) toggle.hidden = false;
      toggle.textContent = expanded ? '收起' : '展开';
      arm();
    }
    el._refresh = refresh;
    toggle.addEventListener('click', function (e) {
      e.stopPropagation();
      expanded = !expanded;
      msgEl.classList.toggle('is-expanded', expanded);
      toggle.textContent = expanded ? '收起' : '展开';
      arm();
    });
    el.querySelector('.toast-x').addEventListener('click', function (e) { e.stopPropagation(); destroy(); });
    host.appendChild(el);
    refresh(n);
    return el;
  }
  OS.showNotifToast = function (n) {
    var el = buildToast(n, {});
    if (el && n.id) OS._toastByNotif[n.id] = { el: el };
    return el;
  };
  OS.toast = function (title, msg, kind, opts) {
    opts = opts || {};
    kind = kind || 'info';
    if (!opts.force && !(opts.actions && opts.actions.length) && !opts.progress && !isNoticeWorthy(title, msg, kind)) return;
    buildToast({ id: opts.notifId || null, title: title, msg: msg, kind: kind, actions: opts.actions || null, progress: opts.progress || null }, opts);
  };
  // 写入通知历史；opts.toast 为 true 时同时弹出浮动通知
  OS.notify = function (title, msg, kind, opts) {
    opts = opts || {};
    var st = OS.state;
    st.notifSeq = (st.notifSeq || 0) + 1;
    var n = {
      id: st.notifSeq, title: String(title == null ? '' : title), msg: String(msg == null ? '' : msg),
      kind: kind || 'info', time: notifTime(), expanded: false,
      type: opts.type || 'info', actions: opts.actions || null, progress: opts.progress || null
    };
    st.notifications.unshift(n);
    if (st.notifications.length > 30) {
      var drop = st.notifications.pop();
      if (drop && drop._timer) clearTimeout(drop._timer);
      if (drop && OS._toastByNotif[drop.id] && OS._toastByNotif[drop.id].el) OS._toastByNotif[drop.id].el._destroy();
    }
    if (OS.$('#notif-pop')) { st.unread = 0; renderNotifList(); }
    else { st.unread = Math.min(99, (st.unread || 0) + 1); }
    OS.updateNotifBadge();
    if (opts.toast) OS.showNotifToast(n);
    return n;
  };
  OS.updateNotification = function (id, patch) {
    var n = null;
    OS.state.notifications.forEach(function (x) { if (x.id === id) n = x; });
    if (!n) return null;
    Object.keys(patch || {}).forEach(function (k) { if (k !== 'id') n[k] = patch[k]; });
    if (OS.$('#notif-pop')) renderNotifList();
    var t = OS._toastByNotif[id];
    if (t && t.el && t.el._refresh) t.el._refresh(n);
    return n;
  };
  OS.removeNotification = function (id) {
    var st = OS.state;
    var n = st.notifications.filter(function (x) { return x.id === id; })[0];
    if (!n) return;
    if (n._timer) { clearTimeout(n._timer); n._timer = null; }
    st.notifications = st.notifications.filter(function (x) { return x.id !== id; });
    var t = OS._toastByNotif[id];
    if (t && t.el) t.el._destroy();
    if (OS.$('#notif-pop')) renderNotifList();
  };
  // 更新通知：后台检查到新版本时写入通知历史；操作「立即更新」就地转为下载进度条
  OS.updateState = OS.updateState || { dismissed: false, downloading: false, done: false, percent: 0 };
  OS.notifyUpdateAvailable = function () {
    var u = OS.updateState;
    if (u.dismissed) return null;
    var existing = OS.state.notifications.filter(function (n) { return n.type === 'update'; })[0];
    if (existing) return existing;
    return OS.notify('发现新版本 v0.1.0', '当前版本 v0.0.13 · 已发布 v0.1.0：优化通知与终端体验，修复若干问题。', 'info', {
      type: 'update', toast: true,
      actions: [
        { label: '立即更新', primary: true, run: function (n) { OS.startUpdateDownload(n); } },
        { label: '不再提示', run: function (n) { OS.updateState.dismissed = true; OS.removeNotification(n.id); } }
      ]
    });
  };
  OS.startUpdateDownload = function (n) {
    if (!n || OS.updateState.downloading) return;
    var u = OS.updateState;
    u.downloading = true;
    u.done = false;
    u.percent = 0;
    OS.updateNotification(n.id, {
      type: 'update',
      msg: 'openstark-0.1.0-setup.msi',
      actions: null,
      progress: { percent: 0, text: '准备下载…', status: 'running' }
    });
    var totalMb = 86.4;
    var pct = 0;
    function step() {
      var cur = OS.state.notifications.filter(function (x) { return x.id === n.id; })[0];
      if (!cur) { u.downloading = false; return; }
      pct = Math.min(100, pct + 4 + Math.random() * 6);
      u.percent = Math.round(pct);
      if (pct >= 100) {
        u.downloading = false;
        u.done = true;
        OS.updateNotification(n.id, {
          msg: 'openstark-0.1.0-setup.msi 已下载完成',
          progress: { percent: 100, text: '下载完成 · ' + totalMb.toFixed(1) + ' MB', status: 'done' },
          actions: [
            { label: '立即安装', primary: true, run: function (nn) { OS.installUpdate(nn); } },
            { label: '稍后', run: function (nn) { OS.removeNotification(nn.id); } }
          ]
        });
        return;
      }
      OS.updateNotification(n.id, {
        msg: 'openstark-0.1.0-setup.msi',
        progress: { percent: pct, text: '正在下载 · ' + (totalMb * pct / 100).toFixed(1) + ' MB / ' + totalMb.toFixed(1) + ' MB', status: 'running' }
      });
      n._timer = setTimeout(step, 90 + Math.random() * 80);
    }
    step();
  };
  OS.installUpdate = function (n) {
    OS.confirm('安装更新', '应用将退出并安装 v0.1.0，是否继续？', function () {
      OS.updateNotification(n.id, {
        msg: 'openstark-0.1.0-setup.msi 已就绪',
        progress: { percent: 100, text: '已准备安装 · 退出应用后生效', status: 'done' },
        actions: [{ label: '完成', primary: true, run: function (nn) { OS.removeNotification(nn.id); } }]
      });
    }, '安装并重启');
  };

  // ---- 浮层 ----
  OS.openOverlay = function (id, html) {
    var ov = OS.$('#overlay-' + id);
    if (!ov) {
      ov = document.createElement('div');
      ov.className = 'overlay';
      ov.id = 'overlay-' + id;
      ov.setAttribute('role', 'presentation');
      document.body.appendChild(ov);
    }
    ov.innerHTML = html;
    ov.setAttribute('data-open', '');
    OS.$$('.overlay').forEach(function (o) { if (o.id !== 'overlay-' + id) o.removeAttribute('data-open'); });
    return ov;
  };
  OS.closeOverlays = function () {
    OS.$$('.overlay').forEach(function (o) { o.removeAttribute('data-open'); });
  };
  OS.confirm = function (title, msg, onOk, okLabel, danger) {
    var html = '<div class="dialog dialog-sm" role="dialog" aria-modal="true">' +
      '<div class="dialog-head"><h2>' + OS.esc(title) + '</h2><button class="icon-btn" data-close="1" aria-label="关闭对话框">' + OS.icon('close', 'ico-sm') + '</button></div>' +
      '<div class="dialog-body"><p>' + msg + '</p></div>' +
      '<div class="dialog-foot"><button class="btn btn-ghost" data-close="1">取消</button>' +
      '<button class="btn ' + (danger ? 'btn-danger' : 'btn-primary') + '" data-ok="1">' + OS.esc(okLabel || '确认') + '</button></div></div>';
    var ov = OS.openOverlay('confirm', html);
    ov.querySelector('[data-ok]').addEventListener('click', function () { OS.closeOverlays(); onOk && onOk(); });
  };

  // ---- 菜单 ----
  OS.closeMenus = function () {
    OS.$$('.menu-pop').forEach(function (m) { if (!m.classList.contains('branch-pop') && !m.classList.contains('branch-sub')) m.remove(); });
    var mm = OS.$('#main-menu'); if (mm) mm.remove();
  };
  OS.showMenu = function (x, y, items) {
    OS.closeMenus();
    var openSub = null;
    var closeSubTimer = null;
    var cancelClose = function () { if (closeSubTimer) { clearTimeout(closeSubTimer); closeSubTimer = null; } };
    var closeSub = function () {
      cancelClose();
      if (openSub) { openSub.remove(); openSub = null; }
    };
    var scheduleCloseSub = function () {
      cancelClose();
      closeSubTimer = setTimeout(closeSub, 260);
    };
    function build(list, parent) {
      var m = document.createElement('div');
      m.className = parent ? 'menu-pop menu-sub' : 'menu-pop';
      m.setAttribute('role', 'menu');
      list.forEach(function (it) {
        if (it.sep) { var s = document.createElement('div'); s.className = 'menu-sep'; m.appendChild(s); return; }
        if (it.title) { var t = document.createElement('div'); t.className = 'menu-title'; t.textContent = it.title; m.appendChild(t); return; }
        var b = document.createElement('button');
        b.className = 'menu-item';
        b.setAttribute('role', 'menuitem');
        b.disabled = !!it.disabled;
        var hasSub = !!(it.children && it.children.length);
        b.innerHTML = (it.icon ? OS.icon(it.icon, 'ico-sm') : '<span class="mi-ico"></span>') + '<span>' + OS.esc(it.label) + '</span>' +
          (hasSub ? '<span class="mi-key">›</span>' : (it.key ? '<span class="mi-key">' + OS.esc(it.key) + '</span>' : ''));
        if (hasSub) {
          b.setAttribute('aria-haspopup', 'menu');
          b.addEventListener('mouseenter', function () {
            cancelClose();
            closeSub();
            openSub = build(it.children, true);
            document.body.appendChild(openSub);
            var br = b.getBoundingClientRect();
            var sr = openSub.getBoundingClientRect();
            var sx = br.right + 2;
            if (sx + sr.width > window.innerWidth - 8) sx = br.left - sr.width - 2;
            openSub.style.left = Math.max(8, sx) + 'px';
            openSub.style.top = Math.min(window.innerHeight - sr.height - 8, Math.max(8, br.top - 4)) + 'px';
            openSub.addEventListener('mouseenter', cancelClose);
            openSub.addEventListener('mouseleave', function (e) {
              if (m.contains(e.relatedTarget)) return;
              scheduleCloseSub();
            });
          });
        } else {
          if (!parent) b.addEventListener('mouseenter', function () { scheduleCloseSub(); });
          b.addEventListener('click', function () { OS.closeMenus(); if (it.run) it.run(); });
        }
        m.appendChild(b);
      });
      return m;
    }
    var top = build(items, false);
    document.body.appendChild(top);
    top.addEventListener('mouseleave', function (e) {
      if (openSub && openSub.contains(e.relatedTarget)) return;
      if (openSub && e.relatedTarget && openSub.contains(e.relatedTarget)) return;
      scheduleCloseSub();
    });
    var rect = top.getBoundingClientRect();
    if (x + rect.width > window.innerWidth - 8) x = window.innerWidth - rect.width - 8;
    if (y + rect.height > window.innerHeight - 8) y = window.innerHeight - rect.height - 8;
    top.style.left = Math.max(8, x) + 'px';
    top.style.top = Math.max(8, y) + 'px';
    return top;
  };
  document.addEventListener('click', function (e) {
    if (e.target.closest && e.target.closest('[data-side-act="menu"]')) return;
    if (!e.target.closest('.menu-pop')) OS.closeMenus();
  });

  // ---- 主菜单与设置弹层（工具栏左下角「菜单与设置」）----
  function menuGroups() {
    return [
      { id: 'file', label: '文件', icon: 'file', items: [
        { label: '新建文件', key: 'Ctrl+N', icon: 'file-add', run: function () { OS.toast('新建文件', '演示原型中略过此操作'); } },
        { label: '新建文件夹', key: 'Ctrl+Shift+N', icon: 'folder-plus', run: function () { OS.toast('新建文件夹', '演示原型中略过此操作'); } },
        { sep: true },
        { label: '打开文件夹…', key: 'Ctrl+O', icon: 'folder-open', run: function () { OS.openFile('OrderService.java'); } },
        { label: '打开最近项目', icon: 'calendar', children: OS.data.recent.map(function (r) { return { label: r.name, hint: r.path, run: function () { OS.openFile('OrderService.java'); } }; }) },
        { sep: true },
        { label: '保存', key: 'Ctrl+S', icon: 'download', run: function () { OS.toast('保存', '演示原型中略过此操作'); } },
        { label: '全部保存', key: 'Ctrl+Alt+S', icon: 'download', run: function () { OS.toast('全部保存', '演示原型中略过此操作'); } },
        { sep: true },
        { label: '关闭编辑器', key: 'Ctrl+W', icon: 'close', run: function () { var t = OS.currentTab(); if (t) OS.closeTab(t.id); } },
        { label: '关闭文件夹', icon: 'folder-closed', run: function () { OS.state.tabs = []; OS.state.activeTab = null; OS.render(); } }
      ] },
      { id: 'edit', label: '编辑', icon: 'square-pen', items: [
        { label: '撤销', key: 'Ctrl+Z', icon: 'undo-2', run: function () { OS.toast('撤销', '演示原型中略过此操作'); } },
        { label: '重做', key: 'Ctrl+Y', icon: 'rotate-cw', run: function () { OS.toast('重做', '演示原型中略过此操作'); } },
        { sep: true },
        { label: '剪切', key: 'Ctrl+X', icon: 'minus', run: function () { OS.toast('剪切', '演示原型中略过此操作'); } },
        { label: '复制', key: 'Ctrl+C', icon: 'copy', run: function () { OS.copyText(OS.currentTab() ? OS.currentTab().label : ''); } },
        { label: '粘贴', key: 'Ctrl+V', icon: 'file-text', run: function () { OS.toast('粘贴', '演示原型中略过此操作'); } },
        { sep: true },
        { label: '查找', key: 'Ctrl+F', icon: 'search', run: function () { var t = OS.currentTab(); if (t && t.kind === 'editor' && OS.toggleFindBar) OS.toggleFindBar(); else OS.openPalette('quick'); } },
        { label: '替换', key: 'Ctrl+H', icon: 'replace', run: function () { var t = OS.currentTab(); if (t && t.kind === 'editor' && OS.toggleFindBar) OS.toggleFindBar(); else OS.openPalette('quick'); } },
        { sep: true },
        { label: '格式化文档', key: 'Shift+Alt+F', icon: 'braces', run: function () { OS.toast('格式化文档', '演示原型中略过此操作'); } }
      ] },
      { id: 'view', label: '查看', icon: 'eye', items: [
        { label: '命令面板', key: 'Ctrl+Shift+P', icon: 'command-palette', run: function () { OS.openPalette('command'); } },
        { label: '资源管理器', icon: 'folder-closed', run: function () { OS.setSide('files', true); } },
        { label: '搜索', icon: 'search', run: function () { OS.setSide('search', true); } },
        { label: '源代码管理', icon: 'git-branch', run: function () { OS.setSide('git', true); } },
        { label: '知识库', icon: 'book-open', run: function () { OS.setSide('kb', true); } },
        { label: '数据库', icon: 'database', run: function () { OS.setSide('db', true); } },
        { label: '连接', icon: 'connections', run: function () { OS.setSide('connections', true); } },
        { sep: true },
        { label: '向右拆分编辑器', key: 'Ctrl+\\', icon: 'panel-right', run: function () { var ct = OS.currentTab(); if (ct && ct.kind === 'editor') OS.toggleSplit(ct.id); else OS.toast('分屏', '仅编辑器标签支持分屏'); } },
        { label: '切换自动换行', icon: 'text-wrap', run: function () { var t = OS.currentTab(); if (t && t.kind === 'editor') { OS.wrapFiles = OS.wrapFiles || {}; OS.wrapFiles[t.payload.name] = !OS.wrapFiles[t.payload.name]; OS.render(); } else OS.toast('自动换行', '仅编辑器标签支持自动换行', 'warn'); } },
        { label: '折叠/展开侧栏', key: 'Ctrl+B', icon: 'panel-left', run: function () { OS.state.sideCollapsed = !OS.state.sideCollapsed; OS.render(); } },
        { sep: true },
        { label: '切换亮色 / 暗色主题', icon: 'palette', run: function () { OS.setTheme(OS.state.theme === 'light' ? 'dark' : 'light'); } },
        { label: '切换专注模式', key: 'Ctrl+Shift+F', icon: 'crosshair', run: function () { OS.setFocus(!OS.state.focus); } }
      ] },
      { id: 'go', label: '转到', icon: 'arrow-right', items: [
        { label: '快速打开文件…', key: 'Ctrl+P', icon: 'search', run: function () { OS.openPalette('quick'); } },
        { label: '转到行…', key: 'Ctrl+G', icon: 'list-tree', run: function () { OS.toast('转到行', '演示原型中略过此操作'); } },
        { sep: true },
        { label: '转到资源管理器', icon: 'folder-closed', run: function () { OS.setSide('files', true); } },
        { label: '转到终端', icon: 'square-terminal', run: function () { OS.openTerminal ? OS.openTerminal() : OS.setStateScreen('terminal'); } },
        { label: '转到知识库', icon: 'book-open', run: function () { OS.setStateScreen('kb'); } },
        { label: '转到数据库', icon: 'database', run: function () { OS.setStateScreen('db'); } },
        { label: '转到连接', icon: 'connections', run: function () { OS.setSide('connections', true); } },
        { sep: true },
        { label: '文件地图', key: 'Ctrl+Shift+O', icon: 'layout-dashboard', run: function () { OS.toggleFilemap(true); } },
        { label: '问题面板', key: 'Ctrl+Shift+M', icon: 'circle-alert', run: function () { OS.toggleProblems(true); } },
        { label: '转到下一处问题', key: 'F8', icon: 'circle-alert', run: function () { if (OS.problemNext) OS.problemNext(1); } },
        { label: '转到上一处问题', key: 'Shift+F8', icon: 'circle-alert', run: function () { if (OS.problemNext) OS.problemNext(-1); } }
      ] },
      { id: 'run', label: '运行', icon: 'play', items: [
        { label: '运行和调试…', key: 'Ctrl+Shift+D', icon: 'bug', run: function () { OS.toast('运行和调试', '演示原型中略过此操作'); } },
        { label: '启动 Java 应用', icon: 'play', run: function () { OS.openTerminal ? OS.openTerminal({ run: 'mvn spring-boot:run' }) : OS.setStateScreen('terminal'); } },
        { label: '运行测试', icon: 'circle-check', run: function () { OS.openTerminal ? OS.openTerminal({ run: 'mvn test' }) : OS.setStateScreen('terminal'); } },
        { sep: true },
        { label: '在终端中运行构建', icon: 'square-terminal', run: function () { OS.openTerminal ? OS.openTerminal({ run: 'mvn clean package' }) : OS.setStateScreen('terminal'); } },
        { label: '任务运行器…', icon: 'list-tree', run: function () { OS.toast('任务运行器', '演示原型中略过此操作'); } }
      ] },
      { id: 'terminal', label: '终端', icon: 'square-terminal', items: [
        { label: '新建终端', key: 'Ctrl+Shift+Backtick', icon: 'plus', run: function () { OS.openTerminal(); if (OS.termNewSession) OS.termNewSession(); } },
        { label: '拆分终端', icon: 'panel-right', run: function () { OS.openTerminal(); if (OS.term) OS.term.split = true; OS.render(); } },
        { sep: true },
        { label: '选择默认 Shell', icon: 'square-terminal', run: function () { OS.openTerminal ? OS.openTerminal() : OS.setStateScreen('terminal'); } }
      ] }
    ];
  }
  OS.openMainMenu = function (anchor) {
    var existing = OS.$('#main-menu');
    if (existing) { existing.remove(); return; }
    OS.closeMenus();
    var app = OS.$('#app');
    var appRect = app ? app.getBoundingClientRect() : { left: 12, top: 12, right: window.innerWidth - 12, bottom: window.innerHeight - 12 };
    var groups = menuGroups();
    var root = document.createElement('div');
    root.className = 'main-menu';
    root.id = 'main-menu';
    root.setAttribute('role', 'menu');
    root.setAttribute('aria-label', '主菜单');
    var list = document.createElement('div');
    list.className = 'mm-doors';
    groups.forEach(function (g) {
      var b = document.createElement('button');
      b.className = 'mm-item mm-door';
      b.type = 'button';
      b.setAttribute('role', 'menuitem');
      b.setAttribute('aria-haspopup', 'menu');
      b.dataset.mmGroup = g.id;
      b.innerHTML = OS.icon(g.icon, 'ico-sm') + '<span class="mm-label">' + OS.esc(g.label) + '</span><span class="mm-key">›</span>';
      b.addEventListener('mouseenter', function () { openGroup(g, b); });
      b.addEventListener('click', function (e) { e.stopPropagation(); if (activeGroup === g.id) closeFlyout(); else openGroup(g, b); });
      list.appendChild(b);
    });
    var sep = document.createElement('div');
    sep.className = 'menu-sep';
    list.appendChild(sep);
    function actionItem(label, icon, key, run, keepOpen) {
      var b = document.createElement('button');
      b.className = 'mm-item';
      b.type = 'button';
      b.setAttribute('role', 'menuitem');
      b.innerHTML = OS.icon(icon, 'ico-sm') + '<span class="mm-label">' + OS.esc(label) + '</span>' + (key ? '<span class="mm-key">' + OS.esc(key) + '</span>' : '');
      b.addEventListener('mouseenter', function () { closeFlyout(); });
      b.addEventListener('click', function (e) { e.stopPropagation(); if (!keepOpen) OS.closeMenus(); if (run) run(); });
      return b;
    }
    list.appendChild(actionItem('命令面板', 'command-palette', 'Ctrl+Shift+P', function () { OS.openPalette('command'); }));
    list.appendChild(actionItem('专注模式', 'crosshair', 'Ctrl+Shift+F', function () { OS.setFocus(!OS.state.focus); }));
    var updateRes = null;
    list.appendChild(actionItem('检查更新', 'download', '', function () {
      if (!updateRes) {
        updateRes = document.createElement('div');
        updateRes.className = 'mm-update-result';
        list.appendChild(updateRes);
      }
      updateRes.innerHTML = '<span class="spinner"></span><span>正在检查更新…</span>';
      var menu = OS.$('#main-menu');
      if (menu) OS.positionMainMenu(menu);
      setTimeout(function () {
        if (!updateRes || !document.body.contains(updateRes)) return;
        updateRes.innerHTML = OS.icon('circle-check', 'ico-sm') + '<span>当前已是最新版本 v0.0.13</span>';
        var m2 = OS.$('#main-menu');
        if (m2) OS.positionMainMenu(m2);
      }, 700);
    }, true));
    list.appendChild(actionItem('设置', 'settings-2', 'Ctrl+,', function () { OS.setStateScreen('settings'); }));
    list.appendChild(actionItem('关于 OpenStark', 'info', '', function () { OS.openAboutDialog(); }));

    var fly = document.createElement('div');
    fly.className = 'main-menu-flyout';
    fly.hidden = true;
    fly.setAttribute('role', 'menu');
    root.appendChild(list);
    root.appendChild(fly);
    document.body.appendChild(root);
    OS.positionMainMenu(root);

    var activeGroup = null;
    var activeBtn = null;
    function closeFlyout() {
      fly.hidden = true;
      activeGroup = null;
      if (activeBtn) activeBtn.setAttribute('aria-expanded', 'false');
      activeBtn = null;
    }
    function openGroup(g, btn) {
      if (activeGroup === g.id) return;
      closeFlyout();
      activeGroup = g.id;
      activeBtn = btn;
      btn.setAttribute('aria-expanded', 'true');
      fly.innerHTML = '';
      var h = document.createElement('div');
      h.className = 'mm-fly-title';
      h.textContent = g.label;
      fly.appendChild(h);
      g.items.forEach(function (it) {
        if (it.sep) { var sp = document.createElement('div'); sp.className = 'menu-sep'; fly.appendChild(sp); return; }
        if (it.children) {
          var sub = document.createElement('div');
          sub.className = 'mm-sub-list';
          sub.hidden = true;
          var head = document.createElement('button');
          head.className = 'mm-item mm-sublabel';
          head.type = 'button';
          head.innerHTML = '<span class="mm-label">' + OS.esc(it.label) + '</span><span class="mm-key">›</span>';
          head.addEventListener('click', function (e) { e.stopPropagation(); sub.hidden = !sub.hidden; });
          it.children.forEach(function (c) {
            var cb = document.createElement('button');
            cb.className = 'mm-item mm-subitem';
            cb.type = 'button';
            cb.setAttribute('role', 'menuitem');
            cb.innerHTML = '<span class="mm-label">' + OS.esc(c.label) + '</span>' + (c.hint ? '<span class="mm-hint">' + OS.esc(c.hint) + '</span>' : '');
            cb.addEventListener('click', function (e) { e.stopPropagation(); OS.closeMenus(); if (c.run) c.run(); });
            sub.appendChild(cb);
          });
          fly.appendChild(head);
          fly.appendChild(sub);
          return;
        }
        var b = document.createElement('button');
        b.className = 'mm-item';
        b.type = 'button';
        b.setAttribute('role', 'menuitem');
        b.disabled = !!it.disabled;
        b.innerHTML = (it.icon ? OS.icon(it.icon, 'ico-sm') : '<span class="mi-ico"></span>') + '<span class="mm-label">' + OS.esc(it.label) + '</span>' + (it.key ? '<span class="mm-key">' + OS.esc(it.key) + '</span>' : '');
        b.addEventListener('click', function (e) { e.stopPropagation(); OS.closeMenus(); if (it.run) it.run(); });
        fly.appendChild(b);
      });
      fly.hidden = false;
      root._activeBtn = btn;
      OS.positionMainMenu(root);
      positionFlyout(root, fly, btn);
    }
    setTimeout(function () {
      if (!document.body.contains(root)) return;
      document.addEventListener('mousedown', function onDoc(e) {
        if (!document.body.contains(root)) { document.removeEventListener('mousedown', onDoc); return; }
        if (root.contains(e.target)) return;
        var anchorBtn = OS.$('[data-side-act="menu"]');
        if (anchorBtn && anchorBtn.contains(e.target)) return;
        document.removeEventListener('mousedown', onDoc);
        OS.closeMenus();
      });
    }, 0);
  };
  function positionFlyout(root, fly, btn) {
    var rr = root.getBoundingClientRect();
    var br = btn.getBoundingClientRect();
    fly.style.maxHeight = '';
    var fh = fly.getBoundingClientRect().height;
    var maxTop = window.innerHeight - fh - 8;
    var top = Math.min(br.top, maxTop);
    var minTop = rr.top + 4;
    top = Math.max(minTop, top);
    fly.style.top = Math.max(0, top - rr.top) + 'px';
    var avail = window.innerHeight - top - 8;
    if (fh > avail) fly.style.maxHeight = Math.max(140, avail) + 'px';
  }
  OS.positionMainMenu = function (root) {
    root = root || OS.$('#main-menu');
    if (!root) return;
    var app = OS.$('#app');
    var r = app ? app.getBoundingClientRect() : { left: 12, top: 12, right: window.innerWidth - 12, bottom: window.innerHeight - 12 };
    var list = root.querySelector('.mm-doors');
    var fly = root.querySelector('.main-menu-flyout');
    var left = r.left + 52 + 8;
    root.style.left = left + 'px';
    root.style.top = '0px';
    var h = list.getBoundingClientRect().height;
    var bottom = window.innerHeight - r.bottom + 24 + 8;
    root.style.bottom = bottom + 'px';
    root.style.top = 'auto';
    if (fly && !fly.hidden) {
      var top = root.getBoundingClientRect().top;
      var fh = fly.getBoundingClientRect().height;
      if (top < r.top + 8) {
        root.style.bottom = 'auto';
        root.style.top = (r.top + 8) + 'px';
      }
    }
  };
  OS.closeMainMenu = function () {
    var root = OS.$('#main-menu');
    if (root) root.remove();
  };

  // ---- 关于 OpenStark ----
  OS.openAboutDialog = function () {
    var st = OS.state;
    var logo = OS.logoIcon();
    var html = '<div class="dialog about-dialog" role="dialog" aria-modal="true" aria-labelledby="about-title">' +
      '<div class="about-hero">' +
        '<div class="about-logo">' + logo + '</div>' +
        '<div class="about-id"><div class="about-name" id="about-title">OpenStark <span class="about-ver">v0.0.13</span></div>' +
          '<div class="about-tagline">轻量、内置能力、为 Java 全栈开发而生的 Windows 桌面代码编辑器</div></div>' +
        '<button class="icon-btn about-close" data-close="1" aria-label="关闭对话框">' + OS.icon('close', 'ico-sm') + '</button>' +
      '</div>' +
      '<div class="dialog-body about-body">' +
        '<div class="about-sec"><div class="about-sec-title">版本信息</div>' +
          '<div class="about-kv-grid">' +
            '<div class="about-kv"><span>版本</span><strong>0.0.13</strong></div>' +
            '<div class="about-kv"><span>构建</span><strong>2026.12 · win-x64</strong></div>' +
            '<div class="about-kv"><span>运行环境</span><strong>Windows 10 / 11</strong></div>' +
            '<div class="about-kv"><span>许可协议</span><strong>Apache-2.0</strong></div>' +
          '</div>' +
        '</div>' +
        '<div class="about-sec"><div class="about-sec-title">核心特性</div>' +
          '<ul class="about-feats">' +
            '<li>' + OS.icon('check', 'ico-sm') + '<span>极简编辑器：多标签、补全跳转、tree-sitter 高亮，冷启动到可编辑 &lt; 300ms</span></li>' +
            '<li>' + OS.icon('check', 'ico-sm') + '<span>开发工具集合：终端、Git、知识库、数据库管理、连接一站式内置</span></li>' +
            '<li>' + OS.icon('check', 'ico-sm') + '<span>核心能力全部内置，无扩展机制、无侵入式弹窗</span></li>' +
            '<li>' + OS.icon('check', 'ico-sm') + '<span>数据只写安装目录 data/，升级保留，卸载默认保留</span></li>' +
          '</ul>' +
        '</div>' +
        '<div class="about-sec"><div class="about-sec-title">相关链接</div>' +
          '<div class="about-links">' +
            '<button class="about-link" data-about-url="https://liuzz-plus.github.io/OpenStark/">' + OS.icon('info', 'ico-sm') + '<span class="about-link-main"><strong>官网</strong><span>功能介绍、界面截图与安装包下载</span></span>' + OS.icon('external-link', 'ico-sm') + '</button>' +
            '<button class="about-link" data-about-url="https://gitee.com/PlusLZZ/OpenStark">' + OS.icon('server', 'ico-sm') + '<span class="about-link-main"><strong>Gitee 镜像</strong><span>国内仓库镜像与 Release 产物</span></span>' + OS.icon('external-link', 'ico-sm') + '</button>' +
            '<button class="about-link" data-about-url="https://github.com/liuzz-plus/OpenStark">' + OS.icon('github', 'ico-sm') + '<span class="about-link-main"><strong>GitHub</strong><span>源码仓库与 Release</span></span>' + OS.icon('external-link', 'ico-sm') + '</button>' +
          '</div>' +
        '</div>' +
      '</div>' +
      '<div class="dialog-foot about-foot">' +
        '<span class="about-copy">© 2026 OpenStark · 个人自用项目</span>' +
        '<span class="grow"></span>' +
        '<button class="btn btn-sm btn-ghost" data-about-act="update">' + OS.icon('download', 'ico-sm') + '检查更新</button>' +
        '<button class="btn btn-sm btn-primary" data-close="1">关闭</button>' +
      '</div>' +
      '</div>';
    var ov = OS.openOverlay('about', html);
    ov.querySelectorAll('[data-about-url]').forEach(function (b) {
      b.addEventListener('click', function (e) {
        e.stopPropagation();
        var url = b.dataset.aboutUrl;
        OS.closeOverlays();
        if (OS.openBrowserTab) OS.openBrowserTab(url);
        else OS.toast('打开链接', url, 'info');
      });
    });
    var upd = ov.querySelector('[data-about-act="update"]');
    if (upd) upd.addEventListener('click', function (e) {
      e.stopPropagation();
      OS.closeOverlays();
      if (OS.setStateScreen) OS.setStateScreen('settings');
      OS.settingsCat = 'updates';
      OS.render();
    });
  };

  // ---- 命令面板 / 快速打开 ----
  OS.commands = [
    { label: '命令面板', key: 'Ctrl+Shift+P', icon: 'command', run: function () { OS.openPalette('command'); } },
    { label: '快速打开文件', key: 'Ctrl+P', icon: 'search', run: function () { OS.openPalette('quick'); } },
    { label: '源代码管理', icon: 'git-branch', run: function () { OS.setStateScreen('git'); } },
    { label: '终端', icon: 'square-terminal', run: function () { OS.openTerminal ? OS.openTerminal() : OS.setStateScreen('terminal'); } },
    { label: '新建终端', icon: 'plus', run: function () { OS.openTerminal(); if (OS.termNewSession) OS.termNewSession(); } },
    { label: '拆分终端', icon: 'panel-right', run: function () { OS.openTerminal(); if (OS.term) OS.term.split = true; OS.render(); } },
    { label: '数据库', icon: 'database', run: function () { OS.setStateScreen('db'); } },
    { label: '连接', icon: 'connections', run: function () { OS.setSide('connections', false); } },
    { label: '知识库', icon: 'book-open', run: function () { OS.setStateScreen('kb'); } },
    { label: '设置', key: 'Ctrl+,', icon: 'settings-2', run: function () { OS.setStateScreen('settings'); } },
    { label: '向右拆分编辑器', key: 'Ctrl+\\', icon: 'panel-right', run: function () { var ct = OS.currentTab(); if (ct && ct.kind === 'editor') OS.toggleSplit(ct.id); else OS.toast('分屏', '仅编辑器标签支持分屏'); } },
    { label: '大纲', icon: 'list-tree', run: function () { OS.setSide('outline'); } },
    { label: '文件地图', key: 'Ctrl+Shift+O', icon: 'layout-dashboard', run: function () { OS.toggleFilemap(true); } },
    { label: '问题面板', key: 'Ctrl+Shift+M', icon: 'circle-alert', run: function () { OS.toggleProblems(true); } },
    { label: '转到下一处问题', key: 'F8', icon: 'circle-alert', run: function () { if (OS.problemNext) OS.problemNext(1); } },
    { label: '切换专注模式', key: 'Ctrl+Shift+F', icon: 'crosshair', run: function () { OS.setFocus(!OS.state.focus); } },
    { label: '切换亮色 / 暗色主题', icon: 'palette', run: function () { OS.setTheme(OS.state.theme === 'light' ? 'dark' : 'light'); } },
    { label: '欢迎页', icon: 'star-fill', run: function () { OS.setStateScreen('welcome'); } },
    { label: '预览：订单超时关闭方案', icon: 'file-markdown', run: function () { OS.setStateScreen('preview'); } }
  ];
  OS.openPalette = function (mode) {
    var isQuick = mode === 'quick';
    var items = isQuick
      ? OS.data.files.map(function (f) { return { label: f.name, sub: f.path, iconHtml: OS.fileIcon(f.name), run: OS.openFile.bind(null, f.name) }; })
      : OS.commands;
    var html = '<div class="palette" role="dialog" aria-modal="true">' +
      '<input class="palette-input" id="palette-input" placeholder="' + (isQuick ? '输入文件名，回车打开' : '输入命令') + '" autocomplete="off">' +
      '<div class="palette-list" id="palette-list"></div></div>';
    var ov = OS.openOverlay('palette', html);
    var input = ov.querySelector('#palette-input');
    var list = ov.querySelector('#palette-list');
    var selected = 0;
    var current = [];
    function renderList() {
      var q = input.value.trim().toLowerCase();
      current = items.filter(function (it) { return !q || it.label.toLowerCase().indexOf(q) >= 0 || (it.sub || '').toLowerCase().indexOf(q) >= 0; });
      selected = 0;
      if (!current.length) {
        list.innerHTML = '<div class="palette-empty"><strong>' + (isQuick ? '没有匹配的文件' : '没有匹配的命令') + '</strong>换一个关键词，或按 Esc 关闭。</div>';
        return;
      }
      list.innerHTML = current.map(function (it, i) {
        return '<button class="palette-item" data-i="' + i + '"' + (i === selected ? ' data-selected="true"' : '') + '>' + (it.iconHtml || OS.icon(it.icon || 'command', 'ico-sm')) +
          '<span class="pi-main">' + OS.esc(it.label) + (it.sub ? ' <span style="color:var(--fg-muted);font-size:11px">' + OS.esc(it.sub) + '</span>' : '') + '</span>' +
          (it.key ? '<span class="pi-key">' + OS.esc(it.key) + '</span>' : '') + '</button>';
      }).join('');
      OS.$$('.palette-item', list).forEach(function (b) {
        b.addEventListener('click', function () { OS.closeOverlays(); current[+b.dataset.i].run(); });
      });
    }
    function refresh() {
      OS.$$('.palette-item', list).forEach(function (b, i) { b.dataset.selected = i === selected ? 'true' : 'false'; if (i === selected) b.scrollIntoView({ block: 'nearest' }); });
    }
    input.addEventListener('input', renderList);
    input.addEventListener('keydown', function (e) {
      if (e.key === 'ArrowDown') { e.preventDefault(); if (selected < current.length - 1) { selected++; refresh(); } }
      else if (e.key === 'ArrowUp') { e.preventDefault(); if (selected > 0) { selected--; refresh(); } }
      else if (e.key === 'Enter') { e.preventDefault(); var it = current[selected]; OS.closeOverlays(); if (it) it.run(); }
    });
    renderList();
    setTimeout(function () { input.focus(); }, 0);
  };

  // ---- 通知中心 ----
  function renderNotifList() {
    var pop = OS.$('#notif-pop');
    if (!pop) return;
    var st = OS.state;
    var list = pop.querySelector('.notif-list');
    var empty = pop.querySelector('.notif-empty');
    var clear = pop.querySelector('[data-clear]');
    var sc = list.scrollTop;
    list.innerHTML = '';
    clear.disabled = !st.notifications.length;
    empty.hidden = st.notifications.length > 0;
    st.notifications.forEach(function (n) {
      var li = document.createElement('li');
      li.className = 'notif-item';
      li.dataset.nid = n.id;
      li.dataset.kind = n.kind || 'info';
      li.setAttribute('role', 'listitem');
      var ico = notifDom('span', 'n-ico');
      ico.innerHTML = OS.icon(kindIcon(n.kind), 'ico-sm');
      var body = document.createElement('div');
      body.className = 'n-body';
      body.appendChild(notifDom('div', 'n-title', n.title));
      var text = notifDom('div', 'n-text' + (n.expanded ? ' is-expanded' : ''), n.msg || '');
      body.appendChild(text);
      if (n.progress) body.appendChild(notifProgressDom(n.progress));
      if (n.actions && n.actions.length) body.appendChild(notifActionsDom(n.actions, n));
      var time = notifDom('div', 'n-time', n.time || '');
      var del = document.createElement('button');
      del.className = 'n-del';
      del.type = 'button';
      del.title = '删除通知';
      del.setAttribute('aria-label', '删除通知');
      del.innerHTML = OS.icon('close', 'ico-sm');
      body.appendChild(time);
      li.appendChild(ico);
      li.appendChild(body);
      li.appendChild(del);
      list.appendChild(li);
      if (n.msg) {
        var wasExpanded = !!n.expanded;
        if (wasExpanded) text.classList.remove('is-expanded');
        var longNow = text.scrollHeight > text.clientHeight + 1;
        n._long = longNow;
        if (wasExpanded) text.classList.add('is-expanded');
        if (n._long) {
          var tg = document.createElement('button');
          tg.className = 'n-toggle';
          tg.type = 'button';
          tg.textContent = n.expanded ? '收起' : '展开';
          text.parentNode.insertBefore(tg, text.nextSibling);
          tg.addEventListener('click', function (e) {
            e.stopPropagation();
            n.expanded = !n.expanded;
            renderNotifList();
          });
        }
      }
      del.addEventListener('click', function (e) {
        e.stopPropagation();
        OS.removeNotification(n.id);
      });
    });
    list.scrollTop = sc;
  }
  function bindNotifResize(pop) {
    var st = OS.state;
    var drag = null;
    function start(axis, e) {
      e.preventDefault();
      e.stopPropagation();
      var r = pop.getBoundingClientRect();
      drag = { axis: axis, x: e.clientX, y: e.clientY, w: r.width, h: r.height };
      document.body.style.cursor = axis === 0 ? 'col-resize' : axis === 1 ? 'row-resize' : 'nwse-resize';
      document.body.style.userSelect = 'none';
      document.addEventListener('mousemove', move);
      document.addEventListener('mouseup', up);
    }
    function move(e) {
      if (!drag) return;
      var app = OS.$('#app');
      var maxW = app ? Math.max(260, Math.min(760, app.getBoundingClientRect().width - 72)) : 760;
      var w = drag.w, h = drag.h;
      if (drag.axis === 0 || drag.axis === 2) w = Math.max(240, Math.min(maxW, drag.w + (e.clientX - drag.x)));
      if (drag.axis === 1 || drag.axis === 2) h = Math.max(200, Math.min(640, drag.h - (e.clientY - drag.y)));
      st.notifSize = { w: Math.round(w), h: Math.round(h) };
      pop.style.width = w + 'px';
      pop.style.height = h + 'px';
    }
    function up() {
      if (!drag) return;
      drag = null;
      document.body.style.cursor = '';
      document.body.style.userSelect = '';
      document.removeEventListener('mousemove', move);
      document.removeEventListener('mouseup', up);
      renderNotifList();
      OS.positionNotifPop(pop);
    }
    pop.querySelector('.notif-resize-r').addEventListener('mousedown', function (e) { start(0, e); });
    pop.querySelector('.notif-resize-t').addEventListener('mousedown', function (e) { start(1, e); });
    pop.querySelector('.notif-resize-c').addEventListener('mousedown', function (e) { start(2, e); });
  }
  OS.toggleNotif = function () {
    var pop = OS.$('#notif-pop');
    if (pop) { pop.remove(); return; }
    var st = OS.state;
    st.unread = 0;
    OS.updateNotifBadge();
    var sz = st.notifSize || { w: 320, h: 360 };
    var html = '<div class="notif-pop" id="notif-pop" role="dialog" aria-label="通知" style="width:' + sz.w + 'px;height:' + sz.h + 'px">' +
      '<div class="notif-head"><span class="notif-title">通知</span><button class="notif-clear" type="button" data-clear>清空全部</button></div>' +
      '<ul class="notif-list" role="list"></ul>' +
      '<div class="notif-empty" hidden>' + OS.icon('bell', 'ico') + '<strong>暂无通知</strong></div>' +
      '<div class="notif-resize-r" aria-hidden="true"></div><div class="notif-resize-t" aria-hidden="true"></div><div class="notif-resize-c" aria-hidden="true"></div>' +
      '</div>';
    document.body.insertAdjacentHTML('beforeend', html);
    pop = OS.$('#notif-pop');
    OS.positionNotifPop(pop);
    renderNotifList();
    pop.querySelector('[data-clear]').addEventListener('click', function (e) {
      e.stopPropagation();
      st.notifications.forEach(function (n) {
        if (n._timer) { clearTimeout(n._timer); n._timer = null; }
        var t = OS._toastByNotif[n.id];
        if (t && t.el) t.el._destroy();
      });
      st.notifications = [];
      st.unread = 0;
      OS.updateNotifBadge();
      renderNotifList();
    });
    bindNotifResize(pop);
  };

  // ---- 侧栏与状态栏 ----
  OS.setSide = function (name, forceOpen) {
    var st = OS.state;
    if (st.sideCollapsed && name !== 'none') {
      st.side = name; st.sideCollapsed = false;
    } else if (st.side === name && !forceOpen) {
      st.sideCollapsed = true;
    } else {
      st.side = name; st.sideCollapsed = false;
    }
    OS.closePop();
    OS.render();
  };
  OS.setFocus = function (on) {
    OS.state.focus = on;
    OS.closePop();
    OS.render();
  };
  OS.setTheme = function (t) {
    OS.state.theme = t;
    document.documentElement.dataset.theme = t;
    OS.render();
  };
  OS.setAccent = function (hex) {
    OS.state.accent = hex;
    document.documentElement.style.setProperty('--accent', hex);
    OS.render();
  };
  OS.closePop = function () {
    if (OS.state.pop) { OS.state.pop = null; OS.closeMenus(); OS.render(); }
    var p = OS.$('#side-pop'); if (p) p.remove();
  };

  // 连接入口：左侧工具栏「连接」与资源管理器 / 源代码管理一致，切换左侧连接分组面板
  OS.openConnections = function (opts) {
    opts = opts || {};
    if (opts.connId && OS.connOpen) { OS.connOpen(opts.connId); return; }
    OS.setSide('connections', false);
  };

  // ---- 屏幕导航 ----
  OS.setStateScreen = function (screen) {
    var st = OS.state;
    st.screen = screen;
    OS.closePop();
    if (screen === 'welcome') { st.tabs = []; st.activeTab = null; st.splitTab = null; st.activePane = 'primary'; OS.render(); return; }
    if (screen === 'git') {
      st.side = 'git'; st.sideCollapsed = false;
      OS.openTab({ id: 'view:git', label: 'Git 变更', kind: 'git', payload: {} });
      return;
    }
    if (screen === 'preview') {
      st.side = 'kb'; st.sideCollapsed = false;
      OS.openKbNote('order-timeout', { pin: true });
      return;
    }
    if (screen === 'kb') {
      st.side = 'kb'; st.sideCollapsed = false;
      OS.openKbNote('order-timeout');
      return;
    }
    if (screen === 'terminal') {
      st.side = 'files'; st.sideCollapsed = false;
      if (OS.openTerminal) OS.openTerminal();
      else OS.openTab({ id: 'view:terminal', label: '终端', kind: 'terminal', payload: {} });
      return;
    }
    if (screen === 'connections') { st.side = 'connections'; st.sideCollapsed = false; OS.render(); return; }
    if (screen === 'db') {
      st.side = 'db'; st.sideCollapsed = false;
      if (!OS.dbOpenTab || !OS.dbOpenTab('db-prod-mysql')) OS.render();
      return;
    }
    if (screen === 'settings') {
      st.side = 'files'; st.sideCollapsed = false;
      OS.openTab({ id: 'view:settings', label: '设置', kind: 'settings', payload: {} });
      return;
    }
    // editor
    st.side = 'files'; st.sideCollapsed = false;
    OS.openTab({ id: 'file:OrderService.java', label: 'OrderService.java', kind: 'editor', payload: { name: 'OrderService.java', path: 'src/main/java/com/acme/order/OrderService.java' } });
  };

  // ---- 渲染 ----
  OS.render = function () {
    var st = OS.state;
    var app = OS.$('#app');
    if (!app) return;
    document.documentElement.dataset.theme = st.theme;
    document.documentElement.style.setProperty('--accent', st.accent);
    app.dataset.focus = st.focus ? 'true' : 'false';
    // rail
    var rail = OS.$('#rail');
    rail.innerHTML = OS.renderRail();
    // sidebar
    var sb = OS.$('#sidebar');
    var collapsed = st.sideCollapsed || st.focus;
    sb.dataset.collapsed = collapsed ? 'true' : 'false';
    sb.style.width = collapsed ? '0px' : st.sidebarW + 'px';
    sb.innerHTML = OS.renderSidebar();
    OS.bindSidebar();
    // 专注模式顶部栏（先渲染以创建专注模式标签容器）
    OS.renderFocusBar();
    // tabs
    var tabsHost = st.focus ? OS.$('#focus-tabs') : OS.$('#tabs');
    OS.$('#tabs').innerHTML = '';
    OS.$('#focus-tabs').innerHTML = '';
    OS.renderTabs(tabsHost);
    // main view
    var main = OS.$('#main-view');
    var tab = OS.currentTab();
    var primaryTab = st.tabs.filter(function (t) { return t.id === st.activeTab; })[0];
    var splitTab = OS.splitTabObj();
    main.innerHTML = '';
    if (primaryTab && splitTab && splitTab.id !== primaryTab.id && st.splitTab) {
      main.className = 'main-view main-split';
      var panes = document.createElement('div');
      panes.className = 'editor-panes';
      var ratio = Math.max(0.2, Math.min(0.8, st.splitRatio || 0.5));
      [['primary', primaryTab], ['secondary', splitTab]].forEach(function (pair) {
        if (pair[0] === 'secondary') {
          var resizer = document.createElement('div');
          resizer.className = 'pane-resizer';
          resizer.id = 'pane-resizer';
          resizer.setAttribute('role', 'separator');
          resizer.setAttribute('aria-orientation', 'vertical');
          resizer.setAttribute('aria-label', '调整分屏宽度');
          resizer.title = '拖动调整分屏宽度，双击恢复均分';
          panes.appendChild(resizer);
        }
        var pane = document.createElement('div');
        pane.className = 'editor-pane';
        pane.dataset.pane = pair[0];
        pane.dataset.active = st.activePane === pair[0];
        pane.style.flexBasis = (pair[0] === 'primary' ? ratio : (1 - ratio)) * 100 + '%';
        pane.style.flexGrow = '0';
        pane.style.flexShrink = '1';
        var head = document.createElement('div');
        head.className = 'pane-head';
        head.innerHTML = '<span class="pane-name">' + OS.esc(pair[1].label) + '</span>' +
          (pair[1].payload && pair[1].payload.path ? '<span class="pane-path">' + OS.esc(pair[1].payload.path) + '</span>' : '') +
          '<span class="grow"></span>' +
          (pair[0] === 'secondary'
            ? '<button class="icon-btn" data-action="switch-split" title="切换分屏文件" aria-label="切换分屏文件">' + OS.icon('chevrons-up-down', 'ico-sm') + '</button>' +
              '<button class="icon-btn" data-action="close-split" title="关闭分屏" aria-label="关闭分屏">' + OS.icon('close', 'ico-sm') + '</button>'
            : '');
        pane.appendChild(head);
        var body = document.createElement('div');
        body.className = 'pane-body';
        pane.appendChild(body);
        panes.appendChild(pane);
        var view = OS.views[pair[1].kind];
        if (view) view.render(body, pair[1], { pane: pair[0] });
      });
      main.appendChild(panes);
      OS.bindPaneResizer(panes, primaryTab, splitTab);
      panes.querySelectorAll('[data-action="close-split"]').forEach(function (b) {
        b.addEventListener('click', function (e) { e.stopPropagation(); OS.closeSplit(); });
      });
      panes.querySelectorAll('[data-action="switch-split"]').forEach(function (b) {
        b.addEventListener('click', function (e) {
          e.stopPropagation();
          var items = OS.data.files.filter(function (f) { return OS.data.code[f.name]; }).map(function (f) {
            return { label: f.name, icon: f.icon, run: function () { OS.setSplitFile(f.name); } };
          });
          var r = b.getBoundingClientRect();
          OS.showMenu(r.left, r.bottom + 2, items);
        });
      });
      panes.querySelectorAll('.editor-pane').forEach(function (pane) {
        pane.addEventListener('mousedown', function () {
          if (st.activePane !== pane.dataset.pane) {
            st.activePane = pane.dataset.pane;
            panes.querySelectorAll('.editor-pane').forEach(function (p) { p.dataset.active = p === pane; });
            OS.renderSubbar(OS.currentTab());
            OS.bindSubbarActions();
            OS.renderStatusbar();
          }
        });
      });
    } else if (tab) {
      main.className = 'main-view';
      var view2 = OS.views[tab.kind];
      if (view2) view2.render(main, tab);
    } else {
      main.className = 'main-view';
      main.innerHTML = OS.renderWelcome();
      OS.bindWelcome();
    }
    // breadcrumb / subbar
    OS.renderSubbar(OS.currentTab());
    OS.bindSubbarActions();
    // status bar
    OS.renderStatusbar();
    // problems dock
    if (OS.renderProblemsDock) OS.renderProblemsDock();
    // 文件地图（底部导航面板）
    if (OS.renderFilemap) OS.renderFilemap();
    // proto panel
    OS.renderProto();
    // overlay restore not needed
  };

  // 侧栏面板局部重绘（勾选/折叠时保持侧栏滚动位置）
  OS.renderSidebarOnly = function () {
    var st = OS.state;
    var sb = OS.$('#sidebar');
    if (!sb || st.sideCollapsed || st.focus) return;
    var body = OS.$('#side-body');
    var scroll = body ? body.scrollTop : 0;
    var panel = OS.panels[st.side];
    if (!panel) return;
    sb.innerHTML = OS.renderSidebar();
    OS.bindSidebar();
    var nb = OS.$('#side-body');
    if (nb) nb.scrollTop = scroll;
  };

  OS.bindPaneResizer = function (panes, primaryTab, splitTab) {
    var st = OS.state;
    var resizer = panes.querySelector('.pane-resizer');
    if (!resizer) return;
    var paneEls = { primary: panes.querySelector('.editor-pane[data-pane="primary"]'), secondary: panes.querySelector('.editor-pane[data-pane="secondary"]') };
    resizer.addEventListener('mousedown', function (e) {
      e.preventDefault();
      resizer.classList.add('dragging');
      document.body.style.userSelect = 'none';
      document.body.style.cursor = 'col-resize';
      var rect = panes.getBoundingClientRect();
      var totalW = rect.width;
      function move(ev) {
        var ratio = (ev.clientX - rect.left) / totalW;
        ratio = Math.max(0.2, Math.min(0.8, ratio));
        st.splitRatio = ratio;
        if (paneEls.primary) paneEls.primary.style.flexBasis = ratio * 100 + '%';
        if (paneEls.secondary) paneEls.secondary.style.flexBasis = (1 - ratio) * 100 + '%';
      }
      function up() {
        resizer.classList.remove('dragging');
        document.body.style.userSelect = '';
        document.body.style.cursor = '';
        document.removeEventListener('mousemove', move);
        document.removeEventListener('mouseup', up);
      }
      document.addEventListener('mousemove', move);
      document.addEventListener('mouseup', up);
    });
    resizer.addEventListener('dblclick', function (e) {
      e.preventDefault();
      st.splitRatio = 0.5;
      if (paneEls.primary) paneEls.primary.style.flexBasis = '50%';
      if (paneEls.secondary) paneEls.secondary.style.flexBasis = '50%';
    });
  };

  OS.renderRail = function () {
    var st = OS.state;
    var gitChangeCount = (OS.data && OS.data.git && OS.data.git.changes) ? OS.data.git.changes.length : 0;
    var items = [
      { side: 'files', icon: 'folder-closed', label: '资源管理器' },
      { side: 'outline', icon: 'list-tree', label: '大纲' },
      { side: 'search', icon: 'search', label: '搜索' },
      { side: 'git', icon: 'git-branch', label: '源代码管理', badge: gitChangeCount },
      { side: 'kb', icon: 'book-open', label: '知识库' },
      { side: 'db', icon: 'database', label: '数据库' },
      { side: 'connections', icon: 'connections', label: '连接' }
    ];
    var html = '<button class="rail-btn rail-logo" data-side-act="focus" title="专注模式" aria-label="专注模式">' + OS.logoIcon('small') + '</button>';
    html += '<div class="rail-sep"></div>';
    var curTab = OS.currentTab && OS.currentTab();
    var terminalActive = curTab && curTab.kind === 'terminal';
    items.forEach(function (it) {
      var active = it.side === 'terminal' ? terminalActive : (st.side === it.side && !st.sideCollapsed);
      html += '<button class="rail-btn" data-side-act="' + it.side + '" title="' + it.label + '" aria-label="' + it.label + '" aria-current="' + active + '">' +
        OS.icon(it.icon, 'ico-lg') + (it.badge ? '<span class="badge">' + it.badge + '</span>' : '') + '</button>';
    });
    html += '<div class="rail-spacer"></div>';
    html += '<button class="rail-btn" data-side-act="terminal" title="终端" aria-label="终端" aria-current="' + terminalActive + '">' + OS.icon('square-terminal', 'ico-lg') + '</button>';
    html += '<div class="rail-sep"></div>';
    html += '<button class="rail-btn" data-role="notif" title="通知" aria-label="通知">' + OS.icon('bell', 'ico-lg') + '<span class="badge"' + (st.unread ? '' : ' hidden') + '>' + (st.unread > 9 ? '9+' : st.unread) + '</span></button>';
    html += '<button class="rail-btn" data-side-act="palette" title="命令面板" aria-label="命令面板">' + OS.icon('command-palette', 'ico-lg') + '</button>';
    html += '<button class="rail-btn" data-side-act="menu" title="菜单与设置" aria-label="菜单与设置">' + OS.icon('settings-2', 'ico-lg') + '</button>';
    return html;
  };

  OS.renderFocusBar = function () {
    var fbar = OS.$('#focus-bar');
    if (!fbar) return;
    fbar.innerHTML = '<button class="focus-exit" data-side-act="focus" title="退出专注模式" aria-label="退出专注模式">' + OS.logoIcon() + '</button>' +
      '<div class="tabs" id="focus-tabs"></div>' +
      '<div class="tab-row-actions">' +
      '<span class="win-sep"></span>' +
      '<div class="win-actions">' +
      '<button aria-label="最小化窗口" title="最小化">' + OS.icon('window-minimize', 'ico-sm') + '</button>' +
      '<button aria-label="最大化窗口" title="最大化">' + OS.icon('window-maximize', 'ico-sm') + '</button>' +
      '<button class="win-close" aria-label="关闭窗口" title="关闭">' + OS.icon('window-close', 'ico-sm') + '</button>' +
      '</div></div>';
  };

  function tabDisplayLabel(label) {
    // 长文件名中间截断，保留扩展名
    if (!label || label.length <= 28) return label;
    var ext = '';
    var dot = label.lastIndexOf('.');
    if (dot > 0 && label.length - dot <= 10) ext = label.slice(dot);
    var head = label.slice(0, 14);
    var tail = ext || label.slice(-6);
    return head + '…' + tail;
  }
  function renderTabs(host, visibleIds, hiddenCount) {
    var st = OS.state;
    var tabsHtml = st.tabs.filter(function (t) { return visibleIds[t.id]; }).map(function (t) {
      var active = t.id === st.activeTab;
      var fullTitle = (t.payload && (t.payload.path || t.payload.name)) || t.label;
      return '<div class="tab' + (t.preview ? ' tab-preview' : '') + (t.pinned ? ' tab-pinned' : '') + '" role="tab" data-tab="' + OS.esc(t.id) + '" data-preview="' + !!t.preview + '" aria-selected="' + active + '" title="' + OS.esc(fullTitle) + '">' +
        OS.tabIconHtml(t) + '<span class="tab-label">' + OS.esc(tabDisplayLabel(t.label)) + '</span>' + (t.dirty ? '<span class="dirty-dot"></span>' : '') +
        (t.pinned
          ? '<button class="tab-close tab-pin" data-tab-pin="' + OS.esc(t.id) + '" aria-label="取消固定" title="取消固定">' + OS.icon('star-fill', 'ico-sm') + '</button>'
          : '<button class="tab-close" data-tab-close="' + OS.esc(t.id) + '" aria-label="关闭标签" title="关闭">' + OS.icon('close', 'ico-sm') + '</button>') + '</div>';
    }).join('');
    if (hiddenCount > 0) {
      tabsHtml += '<button class="tab-overflow-btn" data-tab-overflow title="更多标签" aria-label="更多标签">' + OS.icon('chevron-down', 'ico-sm') + '<span>' + hiddenCount + '</span></button>';
    }
    host.innerHTML = tabsHtml;
    bindTabs(host, hiddenCount);
  }
  function visibleFromFit(host, reserveSpace) {
    var st = OS.state;
    var els = OS.$$('.tab', host);
    var avail = host.clientWidth;
    if (els.length === 0) return { ids: {}, hidden: 0 };
    var total = els.reduce(function (sum, el) { return sum + el.getBoundingClientRect().width + 2; }, 0);
    if (total <= avail) {
      var all = {}; st.tabs.forEach(function (t) { all[t.id] = true; });
      return { ids: all, hidden: 0 };
    }
    var limit = avail - reserveSpace;
    var ids = {}, used = 0, visibleCount = 0;
    for (var i = 0; i < els.length; i++) {
      var w = els[i].getBoundingClientRect().width + 2;
      if (used + w > limit) break;
      ids[st.tabs[i].id] = true; used += w; visibleCount++;
    }
    // 保证当前激活标签可见：若被挤出，用激活标签替换最后一个可见标签
    if (st.activeTab && !ids[st.activeTab] && visibleCount > 0) {
      var lastId = null;
      st.tabs.forEach(function (t, idx) { if (ids[t.id]) lastId = t.id; });
      if (lastId) { delete ids[lastId]; ids[st.activeTab] = true; }
    } else if (st.activeTab && !ids[st.activeTab] && visibleCount === 0) {
      ids[st.activeTab] = true;
    }
    var hidden = st.tabs.filter(function (t) { return !ids[t.id]; }).length;
    return { ids: ids, hidden: hidden };
  }
  function openTabOverflowPop(anchor) {
    var old = OS.$('#tab-overflow-pop'); if (old) { old.remove(); return; }
    var st = OS.state;
    var host = anchor.closest('.tabs') || anchor.parentNode;
    var vis = OS.$$('.tab', host).map(function (e) { return e.dataset.tab; });
    var hidden = st.tabs.filter(function (t) { return vis.indexOf(t.id) < 0; });
    if (!hidden.length) return;
    var pop = document.createElement('div');
    pop.className = 'menu-pop tab-overflow-pop';
    pop.id = 'tab-overflow-pop';
    pop.setAttribute('role', 'menu');
    pop.innerHTML = '<div class="menu-title">更多标签 · ' + hidden.length + '</div>' + hidden.map(function (t) {
      var active = t.id === st.activeTab;
      return '<div class="tab-overflow-row' + (active ? ' is-active' : '') + '" data-otab="' + OS.esc(t.id) + '">' +
        (t.pinned ? '<span class="tab-overflow-pin">' + OS.icon('star-fill', 'ico-sm') + '</span>' : '') +
        '<span class="tab-overflow-ico">' + OS.tabIconHtml(t) + '</span>' +
        '<span class="tab-overflow-name">' + OS.esc(t.label) + '</span>' +
        (t.dirty ? '<span class="dirty-dot"></span>' : '') +
        '<button class="tab-overflow-close" data-otab-close="' + OS.esc(t.id) + '" aria-label="关闭标签" title="关闭">' + OS.icon('close', 'ico-sm') + '</button></div>';
    }).join('');
    document.body.appendChild(pop);
    var r = anchor.getBoundingClientRect();
    var pr = pop.getBoundingClientRect();
    pop.style.left = Math.max(8, Math.min(window.innerWidth - pr.width - 8, r.left)) + 'px';
    pop.style.top = (r.bottom + 4) + 'px';
    pop.querySelectorAll('[data-otab]').forEach(function (row) {
      row.addEventListener('click', function (e) {
        if (e.target.closest('[data-otab-close]')) return;
        pop.remove();
        OS.selectTab(row.dataset.otab);
      });
    });
    pop.querySelectorAll('[data-otab-close]').forEach(function (b) {
      b.addEventListener('click', function (e) {
        e.stopPropagation();
        var id = b.dataset.otabClose;
        pop.remove();
        OS.closeTab(id);
      });
    });
    setTimeout(function () {
      document.addEventListener('click', function onDoc(e) {
        if (!e.target.closest('#tab-overflow-pop') && !e.target.closest('[data-tab-overflow]')) {
          document.removeEventListener('click', onDoc);
          var p = OS.$('#tab-overflow-pop'); if (p) p.remove();
        }
      });
    }, 0);
  }
  function bindTabs(host, hiddenCount) {
    var st = OS.state;
    OS.$$('.tab', host).forEach(function (el) {
      var id = el.dataset.tab;
      el.addEventListener('click', function (e) {
        if (e.target.closest('[data-tab-close]')) return;
        if (e.target.closest('[data-tab-pin]')) return;
        OS.selectTab(id);
      });
      el.addEventListener('dblclick', function () {
        var t = st.tabs.filter(function (x) { return x.id === id; })[0];
        if (t && t.preview) { t.preview = false; OS.render(); }
      });
      el.addEventListener('contextmenu', function (e) {
        e.preventDefault();
        var tt = st.tabs.filter(function (x) { return x.id === id; })[0];
        var items = [];
        items.push({ label: '关闭', run: function () { OS.closeTab(id); } });
        items.push({ label: '关闭其他', run: function () {
          var droppingTerm = id !== 'view:terminal' && st.tabs.some(function (x) { return x.id === 'view:terminal'; });
          function finish() {
            st.tabs = st.tabs.filter(function (x) { return x.id === id || x.pinned; });
            st.activeTab = id;
            if (st.splitTab && st.splitTab !== id) {
              var sp = st.tabs.filter(function (x) { return x.id === st.splitTab; })[0];
              if (!sp) { st.splitTab = null; st.activePane = 'primary'; }
            }
            OS.render();
          }
          if (droppingTerm && OS.termRequestCloseTab) { OS.termRequestCloseTab('view:terminal', finish); } else finish();
        } });
        items.push({ label: st.tabs.some(function (x) { return x.pinned && x.id !== id; }) ? '全部关闭（保留固定标签）' : '全部关闭', run: function () {
          function finishAll() {
            st.tabs = st.tabs.filter(function (x) { return x.pinned; });
            st.activeTab = st.tabs[0] ? st.tabs[0].id : null;
            if (!st.activeTab) { st.tabs = []; st.splitTab = null; st.activePane = 'primary'; }
            OS.render();
          }
          var droppingTerm = st.tabs.some(function (x) { return x.id === 'view:terminal'; });
          if (droppingTerm && OS.termRequestCloseTab) OS.termRequestCloseTab('view:terminal', finishAll); else finishAll();
        } });
        items.push({ sep: true });
        items.push({ label: tt && tt.pinned ? '取消固定' : '固定标签页', icon: 'star-fill', run: function () { var t = st.tabs.filter(function (x) { return x.id === id; })[0]; if (t) { t.pinned = !t.pinned; t.preview = false; OS.render(); } } });
        if (tt && tt.kind === 'editor') {
          items.push({ sep: true });
          var isSplit = st.splitTab === (tt.payload && tt.payload.name);
          items.push({ label: isSplit ? '取消分屏' : '向右分屏', icon: 'panel-right', run: function () { OS.toggleSplit(id); } });
        }
        OS.showMenu(e.clientX, e.clientY, items);
      });
      var closeBtn = el.querySelector('[data-tab-close]');
      if (closeBtn) closeBtn.addEventListener('click', function (e) { e.stopPropagation(); OS.closeTab(id); });
      var pinBtn = el.querySelector('[data-tab-pin]');
      if (pinBtn) pinBtn.addEventListener('click', function (e) {
        e.stopPropagation();
        var t = st.tabs.filter(function (x) { return x.id === id; })[0];
        if (t) { t.pinned = false; OS.render(); }
      });
    });
    var ovBtn = host.querySelector('[data-tab-overflow]');
    if (ovBtn) ovBtn.addEventListener('click', function (e) {
      e.stopPropagation();
      openTabOverflowPop(ovBtn);
    });
    if (host.id === 'tabs') {
      var row = host.parentNode;
      OS.$$('.tab-row-actions', row).forEach(function (x) { x.remove(); });
      var actions = document.createElement('div');
      actions.className = 'tab-row-actions';
      actions.innerHTML = '<div class="win-actions">' +
        '<button aria-label="最小化窗口" title="最小化">' + OS.icon('window-minimize', 'ico-sm') + '</button>' +
        '<button aria-label="最大化窗口" title="最大化">' + OS.icon('window-maximize', 'ico-sm') + '</button>' +
        '<button class="win-close" aria-label="关闭窗口" title="关闭">' + OS.icon('window-close', 'ico-sm') + '</button>' +
        '</div>';
      row.appendChild(actions);
    }
  }
  OS.renderTabs = function (host) {
    var st = OS.state;
    if (!host) return;
    host.innerHTML = '';
    // 第一遍：全部渲染测量自然宽度
    var all = {};
    st.tabs.forEach(function (t) { all[t.id] = true; });
    renderTabs(host, all, 0);
    // 测量并决定可见集合
    var fit = visibleFromFit(host, 0);
    if (fit.hidden === 0) return;
    // 预留溢出按钮宽度再算一次
    var fit2 = visibleFromFit(host, 54);
    // 说明：visibleFromFit 内部用 clientWidth 和 tab 宽度，按钮宽度约 54
    renderTabs(host, fit2.ids, fit2.hidden);
  };
  OS.tabIconHtml = function (t) {
    if (t.kind === 'git') return OS.icon('git-branch', 'ico-sm');
    if (t.kind === 'terminal') return OS.icon('square-terminal', 'ico-sm');
    if (t.kind === 'settings') return OS.icon('settings-2', 'ico-sm');
    if (t.kind === 'db') return OS.icon((OS.dbTypeIcon && t.payload && t.payload.proto && OS.dbTypeIcon(t.payload.proto)) || 'database', 'ico-sm');
    if (t.kind === 'connection') return OS.icon((OS.connProtoIcon && t.payload && OS.connProtoIcon(t.payload.proto)) || 'conn-ssh', 'ico-sm');
    if (t.kind === 'connections') return OS.icon('connections', 'ico-sm');
    if (t.kind === 'browser') return OS.icon('file-html', 'ico-sm');
    if (t.kind === 'image') return OS.fileIcon('x.png');
    if (t.kind === 'preview') return OS.fileIcon((t.payload && t.payload.name) || 'note.md');
    if (t.kind === 'note') return OS.fileIcon(t.label || 'note.md');
    if (t.kind === 'attachment') return OS.fileIcon(t.label || 'file');
    return OS.fileIcon((t.payload && (t.payload.name || t.payload.path)) || t.label || '');
  };

  // ---- 副栏：知识库笔记标签的模式切换与附件入口 ----
  OS.noteSubbarHtml = function (tab) {
    var note = OS.kbNoteById ? OS.kbNoteById(tab.payload.noteId) : null;
    var ext = (note && note.ext) || 'md';
    var mode = (tab.payload && tab.payload.mode) || (OS.kbDefaultMode && OS.kbDefaultMode[ext]) || 'preview';
    var canSplit = ext === 'md' || ext === 'txt';
    var atts = OS.kbAttachmentsOf ? OS.kbAttachmentsOf(tab.payload.noteId).length : 0;
    return '<button class="btn btn-ghost btn-sm" data-note-act="attach" title="管理附件（' + atts + '）">' + OS.icon('paperclip', 'ico-sm') + '附件' + (atts ? '<span class="kb-att-badge">' + atts + '</span>' : '') + '</button>' +
      '<span class="grow"></span>' +
      '<button class="btn btn-ghost btn-sm md-mode-btn" data-note-mode="edit" aria-pressed="' + (mode === 'edit') + '">编辑</button>' +
      '<button class="btn btn-ghost btn-sm md-mode-btn" data-note-mode="preview" aria-pressed="' + (mode === 'preview') + '">预览</button>' +
      (canSplit ? '<button class="btn btn-ghost btn-sm md-mode-btn" data-note-mode="split" aria-pressed="' + (mode === 'split') + '">分屏</button>' : '');
  };

  OS.renderSubbar = function (tab) {
    var el = OS.$('#subbar');
    if (!el) return;
    if (!tab) { el.innerHTML = ''; el.hidden = true; return; }
    el.hidden = false;
    var st = OS.state;
    if (tab.kind === 'editor') {
      var data = OS.data.code[tab.payload.name];
      var lang = data ? data.lang : 'Text';
      var isDoc = lang === 'Markdown' || lang === 'HTML';
      if (!isDoc) { el.hidden = true; el.innerHTML = ''; return; }
      if (lang === 'HTML') {
        var previewOn = !!tab.payload.previewOn;
        if (previewOn) {
          var url = tab.payload.previewUrl || ('http://localhost:8080/' + (tab.payload.path || tab.payload.name));
          el.innerHTML = '<button class="icon-btn subbar-toggle" data-action="html-refresh" title="刷新" aria-label="刷新" aria-pressed="true">' + OS.icon('refresh-cw', 'ico-sm') + '</button>' +
            '<input class="input subbar-url" id="subbar-url" spellcheck="false" value="' + OS.esc(url) + '" aria-label="HTML 预览地址">' +
            '<button class="icon-btn subbar-toggle" data-action="html-devtools" title="开发者工具" aria-label="开发者工具" aria-pressed="false">' + OS.icon('bug', 'ico-sm') + '</button>' +
            '<button class="btn btn-ghost btn-sm subbar-toggle" data-action="toggle-doc-preview" aria-pressed="true">' + OS.icon('eye', 'ico-sm') + '预览</button>';
        } else {
          el.innerHTML = '<span class="grow"></span>' +
            '<button class="btn btn-ghost btn-sm subbar-toggle" data-action="toggle-doc-preview" aria-pressed="false">' + OS.icon('eye', 'ico-sm') + '预览</button>';
        }
        return;
      }
      // Markdown：源码 / 预览 / 编辑 三态
      var mdMode = (tab.payload && tab.payload.mdMode) || 'source';
      var editorTools = mdMode === 'edit'
        ? '<div class="md-edit-tools">' +
          '<button class="btn btn-ghost btn-sm" data-md-tool="bold" title="加粗"><b>B</b></button>' +
          '<button class="btn btn-ghost btn-sm" data-md-tool="italic" title="斜体"><i>I</i></button>' +
          '<button class="btn btn-ghost btn-sm" data-md-tool="heading" title="标题">H</button>' +
          '<button class="btn btn-ghost btn-sm" data-md-tool="link" title="链接">' + OS.icon('external-link', 'ico-sm') + '</button>' +
          '<button class="btn btn-ghost btn-sm" data-md-tool="list" title="列表">' + OS.icon('list-tree', 'ico-sm') + '</button>' +
          '<button class="btn btn-ghost btn-sm" data-md-tool="code" title="代码">' + OS.icon('code', 'ico-sm') + '</button>' +
          '</div>' : '';
      el.innerHTML = editorTools + '<span class="grow"></span>' +
        '<button class="btn btn-ghost btn-sm md-mode-btn" data-action="md-mode-set" data-mode="source" aria-pressed="' + (mdMode === 'source') + '">源码</button>' +
        '<button class="btn btn-ghost btn-sm md-mode-btn" data-action="md-mode-set" data-mode="preview" aria-pressed="' + (mdMode === 'preview') + '">预览</button>' +
        '<button class="btn btn-ghost btn-sm md-mode-btn" data-action="md-mode-set" data-mode="edit" aria-pressed="' + (mdMode === 'edit') + '">编辑</button>';
    } else if (tab.kind === 'preview') {
      el.innerHTML = '<span class="grow"></span>' +
        '<button class="btn btn-ghost btn-sm" data-action="sync-scroll" aria-pressed="true">' + OS.icon('refresh-cw', 'ico-sm') + '同步滚动</button>' +
        '<button class="btn btn-ghost btn-sm" data-action="lock-preview">' + OS.icon('lock-open', 'ico-sm') + '锁定</button>';
    } else if (tab.kind === 'git') {
      // Git 视图副栏：变更 / 日志 / Stash 模式按钮，样式与 Markdown 模式按钮一致（btn-ghost + 选中淡蓝底）
      var gv = OS.gitView || { mode: 'changes' };
      var g = OS.data.git;
      var sc = st.scenario.git;
      var sum = sc === 'loading' ? '刷新中…' : sc === 'conflict' ? '1 个冲突 · ' + g.changes.length + ' 个更改' : sc === 'empty' ? '无变更' : g.changes.length + ' 个更改';
      el.innerHTML = '<button class="btn btn-ghost btn-sm git-mode-btn" data-gseg="changes" aria-pressed="' + (gv.mode === 'changes') + '" title="查看工作区变更与差异">变更</button>' +
        '<button class="btn btn-ghost btn-sm git-mode-btn" data-gseg="log" aria-pressed="' + (gv.mode === 'log') + '" title="查看提交历史">日志</button>' +
        '<button class="btn btn-ghost btn-sm git-mode-btn" data-gseg="stash" aria-pressed="' + (gv.mode === 'stash') + '" title="查看 Stash 列表">Stash</button>' +
        '<span class="subbar-git-branch">' + OS.icon('git-branch', 'ico-sm') + OS.esc(g.branch) + '</span>' +
        '<span class="grow"></span>' +
        '<span class="subbar-git-summary">' + OS.esc(sum) + '</span>' +
        '<button class="icon-btn" title="更多 Git 操作" aria-label="更多 Git 操作" id="git-more">' + OS.icon('ellipsis', 'ico-sm') + '</button>';
    } else if (tab.kind === 'connection') { el.hidden = true; el.innerHTML = ''; } else if (tab.kind === 'settings') {
      el.hidden = true;
    } else if (tab.kind === 'note') {
      el.innerHTML = OS.noteSubbarHtml(tab);
    } else {
      el.hidden = true;
    }
  };

  // ---- 文件操作通用辅助：剪贴板、重命名/新建弹窗、复制路径 ----
  OS.clipboard = null; // { op: 'copy'|'cut', path, name }
  OS.copyText = function (text) {
    try { if (navigator.clipboard && navigator.clipboard.writeText) navigator.clipboard.writeText(text); } catch (e) {}
    OS.toast('已复制', text, 'success');
  };
  OS.absPath = function (p) {
    var base = OS.data.workspacePath || '';
    return p ? base + '\\' + p.split('/').join('\\') : base;
  };
  OS.showInputDialog = function (title, value, onOk, opts) {
    opts = opts || {};
    var desc = opts.desc === false ? '' : (opts.desc || ('将 ' + (opts.subject || value || '该项') + ' 修改为：'));
    var html = '<div class="dialog dialog-sm dialog-inline" role="dialog" aria-modal="true">' +
      '<div class="dialog-head dialog-drag"><h2>' + OS.esc(title) + '</h2><button class="icon-btn" data-close="1" aria-label="关闭对话框">' + OS.icon('close', 'ico-sm') + '</button></div>' +
      '<div class="dialog-inline-body">' +
      (desc ? '<div class="dialog-inline-desc">' + OS.esc(desc) + '</div>' : '') +
      '<div class="dialog-inline-field"><span class="dialog-inline-label">' + OS.esc(opts.label || '名称') + '</span>' +
      '<input class="input" id="dlg-input" value="' + OS.esc(value || '') + '" autocomplete="off" spellcheck="false"></div>' +
      (opts.hint ? '<div class="dialog-inline-hint">' + OS.esc(opts.hint) + '</div>' : '') +
      '</div>' +
      '<div class="dialog-foot"><button class="btn btn-ghost" data-close="1">取消</button>' +
      '<button class="btn btn-primary" id="dlg-ok">' + OS.esc(opts.okLabel || '确定') + '</button></div>' +
      '</div>';
    var ov = OS.openOverlay('input', html);
    var dialog = ov.querySelector('.dialog');
    var input = ov.querySelector('#dlg-input');
    var ok = function () {
      var v = input.value.trim();
      if (!v) { input.focus(); return; }
      OS.closeOverlays();
      onOk && onOk(v);
    };
    ov.querySelector('#dlg-ok').addEventListener('click', ok);
    input.addEventListener('keydown', function (e) { if (e.key === 'Enter') { e.preventDefault(); ok(); } });
    var dragHead = ov.querySelector('.dialog-drag');
    if (dragHead) {
      dragHead.addEventListener('mousedown', function (e) {
        if (e.target.closest('button')) return;
        e.preventDefault();
        var r = dialog.getBoundingClientRect();
        dialog.style.position = 'fixed';
        dialog.style.margin = '0';
        dialog.style.left = r.left + 'px';
        dialog.style.top = r.top + 'px';
        var ox = e.clientX - r.left, oy = e.clientY - r.top;
        function move(ev) {
          var nx = Math.max(4, Math.min(window.innerWidth - dialog.offsetWidth - 4, ev.clientX - ox));
          var ny = Math.max(4, Math.min(window.innerHeight - dialog.offsetHeight - 4, ev.clientY - oy));
          dialog.style.left = nx + 'px'; dialog.style.top = ny + 'px';
        }
        function up() { document.removeEventListener('mousemove', move); document.removeEventListener('mouseup', up); }
        document.addEventListener('mousemove', move); document.addEventListener('mouseup', up);
      });
    }
    setTimeout(function () { input.focus(); input.select(); }, 0);
  };
  OS.openCopyPathPopup = function (path, isDir) {
    var abs = OS.absPath(path);
    var rel = path || '';
    var name = path ? path.split('/').pop() : (OS.data.workspace || '');
    var entries = [
      { label: '绝对路径', key: 'Ctrl+Shift+C', value: abs, copy: abs },
      { label: isDir ? '文件夹名' : '文件名', value: name, copy: name },
      { label: '相对当前目录', value: rel || '.', copy: rel || '.' }
    ];
    if (!isDir) {
      entries.push({ label: '智能体引用', value: '@' + (rel || name) + '/', copy: '@' + (rel || name) + '/' });
      entries.push({ label: '相对于仓库根的路径', value: rel || '.', copy: rel || '.' });
    }
    entries.push({ label: 'GitHub 链接', value: '…/.openstark/' + rel, copy: 'https://github.com/example/openstark/blob/main/' + rel });
    var html = '<div class="dialog dialog-sm" role="dialog" aria-modal="true" style="width:min(620px,calc(100vw - 32px))">' +
      '<div class="dialog-head"><h2>复制路径/引用…</h2><button class="icon-btn" data-close="1" aria-label="关闭对话框">' + OS.icon('close', 'ico-sm') + '</button></div>' +
      '<div class="dialog-body" style="gap:4px;padding-top:6px;padding-bottom:4px">' +
      '<div class="copy-path-list">' + entries.map(function (e, i) {
        return '<button class="copy-path-item" data-cpi="' + i + '"><span class="cpi-label">' + OS.esc(e.label) + '</span>' +
          (e.key ? '<span class="cpi-key">' + OS.esc(e.key) + '</span>' : '') +
          '<span class="cpi-value">' + OS.esc(e.value) + '</span></button>';
      }).join('') + '</div></div></div>';
    var ov = OS.openOverlay('copypath', html);
    ov.querySelectorAll('[data-cpi]').forEach(function (b, i) {
      b.addEventListener('click', function () {
        OS.copyText(entries[i].copy);
        OS.closeOverlays();
      });
      b.addEventListener('mouseenter', function () {
        ov.querySelectorAll('.copy-path-item').forEach(function (x) { x.classList.toggle('is-hover', x === b); });
      });
    });
  };
  OS.openMenuChildren = function (path, isDir) {
    return [
      { label: '在终端中打开', icon: 'square-terminal', run: function () { var dir = isDir ? path : (path.split('/').slice(0, -1).join('/') || '.'); if (OS.openTerminal) OS.openTerminal({ cwd: dir }); else OS.setStateScreen('terminal'); OS.toast('在终端中打开', dir + '（演示）', 'info'); } },
      { label: '在资源管理器中显示', icon: 'folder-open', run: function () { OS.toast('在资源管理器中显示', OS.absPath(path), 'info'); } }
    ];
  };

  // ---- 语言服务器模型（演示数据）----
  OS.lspServers = [
    { id: 'jdtls', key: 'java', name: 'jdtls（Eclipse JDT Language Server）', lang: 'java', state: 'running', bin: 'C:\\Program Files\\Java\\jdtls\\bin\\jdtls.bat', source: 'JAVA_HOME 探测', args: '-data data/cache/jdtls-workspace', detail: '需要本机 JDK 17+；由 Eclipse JDT LS 提供 Java 补全、跳转、诊断与重构', install: '需要本机 JDK 17+ 与 jdtls：\n- 下载 Eclipse JDT LS 并解压到任意目录\n- 在下方填写 jdtls.bat / jdtls 绝对路径，或加入 PATH', userPath: [] },
    { id: 'typescript', key: 'typescript', name: 'typescript-language-server', lang: 'typescript', state: 'stopped', bin: 'C:\\Users\\dev\\AppData\\Roaming\\npm\\tsls.cmd', source: 'PATH 探测', args: '--stdio', detail: '覆盖 TypeScript / JavaScript；需要本机 Node 18+ 与 npm 全局安装', install: 'npm install -g typescript typescript-language-server', userPath: [] },
    { id: 'lemminx', key: 'xml', name: 'lemminx（XML Language Server）', lang: 'xml', state: 'not-installed', detail: '安装 Eclipse LemMinX 并把 lemminx 二进制放进 PATH，或在下方填写绝对路径', install: '下载 Eclipse LemMinX（redhat-developer/vscode-xml releases），解压后把 lemminx 所在目录加入 PATH，或在下方填写绝对路径', userPath: [] },
    { id: 'yaml', key: 'yaml', name: 'yaml-language-server', lang: 'yaml', state: 'not-installed', detail: 'npm 全局安装后由本机 Node 启动', install: 'npm install -g yaml-language-server', userPath: [] },
    { id: 'marksman', key: 'markdown', name: 'marksman', lang: 'markdown', state: 'running', bin: 'C:\\Users\\dev\\.local\\bin\\marksman.exe', source: 'PATH 探测', args: 'server', detail: 'Markdown 双链补全与跳转', install: '下载 marksman 二进制并加入 PATH', userPath: [] },
    { id: 'taplo', key: 'toml', name: 'taplo', lang: 'toml', state: 'not-installed', detail: 'cargo install taplo-cli --locked', install: 'cargo install taplo-cli --locked', userPath: [] },
    { id: 'rust-analyzer', key: 'rust', name: 'rust-analyzer', lang: 'rust', state: 'stopped', bin: '', source: '自动探测', detail: 'Rust 工程按需使用本机 rust-analyzer', install: 'rustup component add rust-analyzer', userPath: [] },
    { id: 'json-css-html', key: '', name: '内置 JSON / CSS / HTML 语法', lang: 'json / css / html', state: 'running', source: '内置', args: 'tree-sitter 内置高亮', detail: '语法高亮与基础结构由内置 tree-sitter 提供，不依赖外部语言服务器；需要完整 LSP 能力时可配置对应服务器', install: '', userPath: [] }
  ];
  OS.lspForLang = function (lang) {
    var map = { 'Java': 'java', 'XML': 'xml', 'Markdown': 'markdown', 'Rust': 'rust', 'TOML': 'toml', 'YAML': 'yaml', 'JSON': 'json', 'HTML': 'html', 'CSS': 'css', 'TypeScript': 'typescript', 'JavaScript': 'javascript' };
    return map[lang] || '';
  };
  OS.lspForTab = function (tab) {
    if (!tab || tab.kind !== 'editor') return null;
    var data = OS.data.code[tab.payload.name];
    var lang = data ? data.lang : 'Text';
    var key = OS.lspForLang(lang);
    return OS.lspServers.filter(function (x) { return x.lang === key; })[0] || null;
  };
  // 状态栏只显示短名：去掉括号中的详细描述；内置语法显示为「内置」
  OS.lspShortName = function (s) {
    if (!s) return '无';
    if (s.key === '') return '内置';
    return String(s.name || '').replace(/\s*[（(].*$/, '');
  };
  // 状态栏语言服务器启动/停止图标按钮
  OS.toggleLspServer = function (id) {
    var srv = OS.lspServers.filter(function (x) { return x.id === id; })[0];
    if (!srv || srv.state === 'not-installed') return;
    if (srv.state === 'running') { srv.state = 'stopped'; OS.toast('已停止 LSP', srv.name, 'info'); }
    else { srv.state = 'running'; OS.toast('已启动 LSP', srv.name, 'success'); }
    var pop = OS.$('#lsp-pop');
    if (pop) pop.remove();
    OS.render();
  };
  OS.openLspPop = function (btn) {
    var p = OS.$('#lsp-pop');
    if (p) { p.remove(); return; }
    var tab = OS.currentTab();
    var data = tab && tab.kind === 'editor' ? OS.data.code[tab.payload.name] : null;
    var curKey = data ? OS.lspForLang(data.lang) : '';
    var running = OS.lspServers.filter(function (x) { return x.state === 'running'; });
    var pop = document.createElement('div');
    pop.className = 'lsp-pop';
    pop.id = 'lsp-pop';
    pop.setAttribute('role', 'dialog');
    pop.setAttribute('aria-label', '语言服务器');
    var html = '<div class="lsp-head">当前文件中的服务器</div>';
    var curSrv = OS.lspServers.filter(function (x) { return x.lang === curKey; })[0];
    if (!curSrv) html += '<div class="lsp-none">没有语言服务器</div>';
    html += '<div class="lsp-row">' + (curSrv ? lspRowHtml(curSrv, true) : '') + '</div>';
    html += '<div class="lsp-head">正在运行的服务器</div>';
    if (!running.length) html += '<div class="lsp-none">无</div>';
    running.forEach(function (x) { html += '<div class="lsp-row">' + lspRowHtml(x, false) + '</div>'; });
    html += '<div class="lsp-head">其他服务器</div>';
    OS.lspServers.filter(function (x) { return x.state !== 'running' && x !== curSrv; }).forEach(function (x) { html += '<div class="lsp-row">' + lspRowHtml(x, true) + '</div>'; });
    pop.innerHTML = html;
    document.body.appendChild(pop);
    var r = btn.getBoundingClientRect();
    var pr = pop.getBoundingClientRect();
    pop.style.left = Math.max(8, Math.min(window.innerWidth - pr.width - 8, r.left - pr.width + r.width)) + 'px';
    pop.style.top = Math.max(8, r.top - pr.height - 6) + 'px';
    bindLspPop(pop);
    setTimeout(function () {
      document.addEventListener('click', function onDoc(e) {
        if (!e.target.closest('#lsp-pop') && !e.target.closest('[data-pop="lsp"]')) {
          document.removeEventListener('click', onDoc);
          var el = OS.$('#lsp-pop'); if (el) el.remove();
        }
      });
    }, 0);
  };
  function lspRowHtml(s, showName) {
    var dot = s.state === 'running' ? 'run' : s.state === 'stopped' ? 'stop' : 'none';
    var stateText = s.state === 'running' ? '运行中' : s.state === 'stopped' ? '已停止' : '未安装';
    var action = '';
    if (s.state === 'not-installed') action = '<button class="icon-btn lsp-act" data-lsp-install="' + s.id + '" title="安装引导" aria-label="安装引导">' + OS.icon('download', 'ico-sm') + '</button>';
    else if (s.state === 'stopped') action = '<button class="icon-btn lsp-act" data-lsp-start="' + s.id + '" title="启动" aria-label="启动">' + OS.icon('play', 'ico-sm') + '</button>';
    else action = '<button class="icon-btn lsp-act" data-lsp-stop="' + s.id + '" title="停止" aria-label="停止">' + OS.icon('square', 'ico-sm') + '</button>';
    return '<div class="lsp-card" data-lsp-row="' + s.id + '">' +
      '<div class="lsp-line1"><span class="lsp-dot ' + dot + '"></span><span class="lsp-name">' + OS.esc(OS.lspShortName(s)) + '</span><span class="lsp-state">' + stateText + '</span><span class="lsp-lang">' + s.lang + '</span>' + action + '</div>' +
      (s.detail ? '<div class="lsp-detail">' + OS.esc(s.detail) + '</div>' : '') +
      '</div>';
  }
  function bindLspPop(pop) {
    pop.querySelectorAll('[data-lsp-stop]').forEach(function (b) {
      b.addEventListener('click', function (e) {
        e.stopPropagation();
        var srv = OS.lspServers.filter(function (x) { return x.id === b.dataset.lspStop; })[0];
        if (srv) { srv.state = 'stopped'; OS.toast('已停止 LSP', srv.name, 'info'); }
        pop.remove(); OS.render(); OS.openLspPop(OS.$('[data-pop="lsp"]'));
      });
    });
    pop.querySelectorAll('[data-lsp-start]').forEach(function (b) {
      b.addEventListener('click', function (e) {
        e.stopPropagation();
        var srv = OS.lspServers.filter(function (x) { return x.id === b.dataset.lspStart; })[0];
        if (srv) { srv.state = 'running'; OS.toast('已启动 LSP', srv.name, 'success'); }
        pop.remove(); OS.render();
      });
    });
    pop.querySelectorAll('[data-lsp-install]').forEach(function (b) {
      b.addEventListener('click', function (e) {
        e.stopPropagation();
        var srv = OS.lspServers.filter(function (x) { return x.id === b.dataset.lspInstall; })[0];
        if (srv) { srv.state = 'running'; srv.detail = ''; OS.toast('已安装并启动', srv.name, 'success'); }
        pop.remove(); OS.render();
      });
    });
  }

  OS.renderStatusbar = function () {
    var st = OS.state;
    var tab = OS.currentTab();
    var isEditor = tab && tab.kind === 'editor';
    var pstats = OS.problemStats ? OS.problemStats() : { total: 0, err: 0, warn: 0, info: 0, list: [] };
    var pdOpen = !!(OS.problemsState && OS.problemsState.open);
    var busy = st.scenario.search === 'loading' || st.scenario.git === 'loading' || st.scenario.editor === 'loading';
    var pdCount = '';
    if (pstats.err) pdCount += '<span class="err-count">' + pstats.err + ' 错误</span>';
    if (pstats.warn) pdCount += '<span class="warn-count">' + pstats.warn + ' 警告</span>';
    if (!pstats.err && !pstats.warn) pdCount = '<span>' + (pstats.total ? pstats.info + ' 提示' : '0 问题') + '</span>';
    var pdTitle = '问题面板（Ctrl+Shift+M）' + (pstats.total ? ' · ' + [pstats.err ? pstats.err + ' 个错误' : '', pstats.warn ? pstats.warn + ' 个警告' : '', pstats.info ? pstats.info + ' 个提示' : ''].filter(Boolean).join('，') : '');
    var html = '<button data-pop="problems" title="' + pdTitle + '" aria-pressed="' + pdOpen + '">' + OS.icon('circle-alert', 'ico-sm') + pdCount + '</button>';
    html += '<span class="grow"></span>';
    if (busy) html += '<span class="sb-env"><span class="busy-dot"></span>处理中</span>';
    if (isEditor) {
      var wrapOn = !!(OS.wrapFiles && OS.wrapFiles[tab.payload.name]);
      var lsp = OS.lspForTab(tab);
      var lspDot = lsp ? (lsp.state === 'running' ? 'run' : lsp.state === 'stopped' ? 'stop' : 'none') : 'none';
      var lspStateText = lsp ? (lsp.state === 'running' ? '运行中' : lsp.state === 'stopped' ? '已停止' : '未安装') : '无';
      var lspShort = OS.lspShortName(lsp);
      var lspTip = '语言服务器：' + (lsp ? lspShort + ' · ' + lspStateText : '无');
      var lspToggle = '';
      if (lsp && lsp.state !== 'not-installed') {
        lspToggle = lsp.state === 'running'
          ? '<button class="sb-lsp-toggle" data-lsp-toggle="' + OS.esc(lsp.id) + '" title="停止 ' + OS.esc(lspShort) + '" aria-label="停止语言服务器">' + OS.icon('square', 'ico-sm') + '</button>'
          : '<button class="sb-lsp-toggle" data-lsp-toggle="' + OS.esc(lsp.id) + '" title="启动 ' + OS.esc(lspShort) + '" aria-label="启动语言服务器">' + OS.icon('play', 'ico-sm') + '</button>';
      }
      var fmOpen = !!(OS.filemapState && OS.filemapState.open);
      html += '<button data-action="toggle-filemap" aria-pressed="' + fmOpen + '" title="文件地图（Ctrl+Shift+O）· 以空间方式定位代码">' + OS.icon('layout-dashboard', 'ico-sm') + '文件地图</button>' +
        '<button data-action="toggle-wrap" aria-pressed="' + wrapOn + '" title="自动换行（仅当前文件）">' + OS.icon('text-wrap', 'ico-sm') + '自动换行</button>' +
        '<button data-pop="lsp" class="sb-lsp" title="' + OS.esc(lspTip) + '">' + OS.icon('code', 'ico-sm') + '<span class="sb-lsp-name">' + OS.esc(lspShort) + '</span><span class="lsp-dot ' + lspDot + '"></span></button>' + lspToggle +
        '<button data-pop="indent">空格: 4</button>' +
        '<button data-pop="charset">UTF-8</button>' +
        '<button data-pop="eol">LF · Linux/macOS</button>' +
        '<span>行 ' + (OS.outlineCurrentLine || 1) + '，列 1</span>';
    } else if (tab) {
      html += '<span>' + OS.esc(tab.label) + '</span>';
    }
    html += '<button data-pop="mem" class="mem" title="内存使用">' + OS.icon('database', 'ico-sm') + ' 42.6 M</button>';
    OS.$('#statusbar').innerHTML = html;
  };

  OS.renderWelcome = function () {
    return '<div class="welcome view" data-view="__welcome__">' +
      '<div class="w-logo">' + OS.logoIcon() + '</div>' +
      '<h1>OpenStark</h1>' +
      '<p>打开文件夹、快速打开文件，或者从最近项目继续。</p>' +
      '<div class="w-actions"><button class="btn btn-primary" data-welcome="open">' + OS.icon('folder-open', 'ico-sm') + '打开文件夹</button>' +
      '<button class="btn" data-welcome="quick">' + OS.icon('search', 'ico-sm') + '快速打开</button></div>' +
      '<div class="w-recent"><div class="section-label">最近项目</div><div class="card">' +
      OS.data.recent.map(function (r) {
        return '<button class="recent-row" data-welcome="recent"><svg class="ico ico-sm" viewBox="0 0 1024 1024"><path d="' + window.OpenStarkIcons['folder'] + '"/></svg><span>' + OS.esc(r.name) + '</span><span class="r-path">' + OS.esc(r.path) + '</span></button>';
      }).join('') + '</div></div></div>';
  };
  OS.bindWelcome = function () {
    OS.$$('[data-welcome]').forEach(function (b) {
      b.addEventListener('click', function () {
        var k = b.dataset.welcome;
        if (k === 'quick') OS.openPalette('quick');
        else if (k === 'open' || k === 'recent') { OS.state.side = 'files'; OS.state.sideCollapsed = false; OS.openFile('OrderService.java'); }
      });
    });
  };

  // ---- 侧栏渲染 ----
  OS.renderSidebar = function () {
    var st = OS.state;
    var panel = OS.panels[st.side];
    if (!panel) return '';
    return '<div class="side-head"><span class="side-title">' + OS.esc(panel.title) + '</span>' +
      '<div class="side-actions">' + (panel.headActions || '') + '</div></div>' +
      '<div class="side-body" id="side-body" data-side="' + st.side + '"></div>' +
      (panel.renderFoot ? '<div class="side-foot" id="side-foot"></div>' : '') +
      '<div class="sidebar-resizer" id="sidebar-resizer"></div>';
  };

  OS.bindSidebar = function () {
    var st = OS.state;
    var body = OS.$('#side-body');
    if (body) {
      var panel = OS.panels[st.side];
      if (panel) panel.render(body);
      if (panel && panel.bind) panel.bind();
      if (OS.connPanel && st.side === 'connections' && OS.connPanel.bind) OS.connPanel.bind();
    }
    var foot = OS.$('#side-foot');
    if (foot) {
      var panel2 = OS.panels[st.side];
      if (panel2 && panel2.renderFoot) panel2.renderFoot(foot);
    }
    // 侧栏头部动作（定位当前文件 / 全部折叠 / 刷新）
    var locate = OS.$('[data-action="locate-file"]');
    if (locate) locate.addEventListener('click', function () {
      var tab = OS.currentTab();
      var name = tab && tab.kind === 'editor' ? tab.payload.name : null;
      if (!name) { OS.toast('定位当前文件', '没有打开的文件'); return; }
      var f = OS.data.files.filter(function (x) { return x.name === name; })[0];
      if (!f) { OS.toast('定位当前文件', '文件中不在工作区树内'); return; }
      OS.locateInTree(f.path);
    });
    var colAll = OS.$('[data-action="collapse-folders"]');
    if (colAll) colAll.addEventListener('click', function () {
      if (OS.collapseAllTree) OS.collapseAllTree();
    });
    var refresh = OS.$('[data-action="refresh-tree"]');
    if (refresh) refresh.addEventListener('click', function () {
      OS.toast('已刷新', '工作区文件树已更新');
      OS.render();
    });
    // resizer drag
    var resizer = OS.$('#sidebar-resizer');
    if (resizer) {
      resizer.addEventListener('mousedown', function (e) {
        e.preventDefault();
        resizer.classList.add('dragging');
        function move(ev) {
          var w = Math.max(180, Math.min(460, ev.clientX - 48));
          st.sidebarW = w;
          OS.$('#sidebar').style.width = w + 'px';
        }
        function up() {
          resizer.classList.remove('dragging');
          document.removeEventListener('mousemove', move);
          document.removeEventListener('mouseup', up);
        }
        document.addEventListener('mousemove', move);
        document.addEventListener('mouseup', up);
      });
    }
  };

  // ---- 原型控制面板 ----
  OS.renderProto = function () {
    var host = OS.$('#proto-root');
    if (!host) return;
    var st = OS.state;
    if (!host.dataset.init) {
      host.dataset.init = '1';
      host.innerHTML = '<button class="proto-fab" id="proto-fab">' + OS.icon('bug', 'ico-sm') + '原型控制</button>' +
        '<div class="proto-panel" id="proto-panel" hidden></div>';
      OS.$('#proto-fab').addEventListener('click', function () {
        var p = OS.$('#proto-panel');
        p.hidden = !p.hidden;
        if (!p.hidden) OS.renderProtoPanel();
      });
    }
    if (!OS.$('#proto-panel').hidden) OS.renderProtoPanel();
  };
  OS.renderProtoPanel = function () {
    var st = OS.state;
    var sc = st.scenario;
    function chips(key, opts) {
      return opts.map(function (o) {
        return '<button class="chip" data-scenario="' + key + '" data-value="' + o.v + '" aria-pressed="' + (sc[key] === o.v) + '">' + o.t + '</button>';
      }).join('');
    }
    var screens = [
      ['editor', '编辑器'], ['git', 'Git'], ['preview', '预览'], ['kb', '知识库'], ['terminal', '终端'],
      ['db', '数据库'], ['connections', '连接'], ['settings', '设置'], ['welcome', '欢迎页']
    ];
    OS.$('#proto-panel').innerHTML =
      '<h3>原型控制 <button class="icon-btn" id="proto-close" aria-label="关闭">' + OS.icon('close', 'ico-sm') + '</button></h3>' +
      '<div class="proto-group"><div class="proto-label">界面</div><div class="chips">' +
      screens.map(function (s) { return '<button class="chip" data-screen="' + s[0] + '" aria-pressed="' + (st.screen === s[0]) + '">' + s[1] + '</button>'; }).join('') +
      '</div></div>' +
      '<div class="proto-group"><div class="proto-label">主题</div><div class="chips">' +
      '<button class="chip" data-theme-set="light" aria-pressed="' + (st.theme === 'light') + '">亮色</button>' +
      '<button class="chip" data-theme-set="dark" aria-pressed="' + (st.theme === 'dark') + '">暗色</button>' +
      '</div></div>' +
      '<div class="proto-group"><div class="proto-label">编辑器状态</div><div class="chips">' +
      chips('editor', [{ v: 'normal', t: '正常' }, { v: 'external', t: '外部修改' }, { v: 'lsp-missing', t: 'LSP 未找到' }, { v: 'loading', t: '加载中' }]) + '</div></div>' +
      '<div class="proto-group"><div class="proto-label">Git 状态</div><div class="chips">' +
      chips('git', [{ v: 'normal', t: '正常' }, { v: 'conflict', t: '冲突' }, { v: 'empty', t: '无变更' }, { v: 'loading', t: '刷新中' }]) + '</div></div>' +
      '<div class="proto-group"><div class="proto-label">数据库状态</div><div class="chips">' +
      chips('db', [{ v: 'normal', t: '正常' }, { v: 'empty', t: '空结果' }, { v: 'error', t: '执行失败' }, { v: 'loading', t: '执行中' }]) + '</div></div>' +
      '<div class="proto-group"><div class="proto-label">知识库状态</div><div class="chips">' +
      chips('kb', [{ v: 'normal', t: '正常' }, { v: 'empty', t: '空知识库' }]) + '</div></div>' +
      '<div class="proto-group"><div class="proto-label">搜索状态</div><div class="chips">' +
      chips('search', [{ v: 'normal', t: '正常' }, { v: 'loading', t: '搜索中' }, { v: 'empty', t: '无结果' }, { v: 'error', t: '失败' }]) + '</div></div>';
    OS.$('#proto-close').addEventListener('click', function () { OS.$('#proto-panel').hidden = true; });
    OS.$$('#proto-panel [data-screen]').forEach(function (b) {
      b.addEventListener('click', function () {
        var s = b.dataset.screen;
        OS.state.screen = s;
        OS.setStateScreen(s);
        OS.renderProtoPanel();
      });
    });
    OS.$$('#proto-panel [data-theme-set]').forEach(function (b) {
      b.addEventListener('click', function () { OS.setTheme(b.dataset.themeSet); OS.renderProtoPanel(); });
    });
    OS.$$('#proto-panel [data-scenario]').forEach(function (b) {
      b.addEventListener('click', function () {
        var k = b.dataset.scenario, v = b.dataset.value;
        OS.state.scenario[k] = v;
        OS.render();
        OS.renderProtoPanel();
      });
    });
  };

  // ---- 全局事件委托 ----
  document.addEventListener('click', function (e) {
    var t = e.target;
    var sideAct = t.closest('[data-side-act]');
    if (sideAct) {
      var act = sideAct.dataset.sideAct;
      if (act === 'focus') { OS.setFocus(!OS.state.focus); return; }
      if (act === 'palette') { OS.openPalette('command'); return; }
      if (act === 'menu') {
        var r = sideAct.getBoundingClientRect();
        OS.openMainMenu(r);
        return;
      }
      if (act === 'welcome') { OS.state.tabs = []; OS.state.activeTab = null; OS.state.splitTab = null; OS.state.activePane = 'primary'; OS.render(); return; }
      if (act === 'new-tab') { OS.openPalette('quick'); return; }
      if (act === 'terminal') { if (OS.openTerminal) OS.openTerminal(); else OS.setStateScreen('terminal'); return; }
      OS.setSide(act, false);
      return;
    }
    if (t.closest('[data-role="notif"]')) { OS.toggleNotif(); return; }
    var tabEl = t.closest('[data-tab]');
    if (tabEl && !t.closest('[data-tab-close]')) { OS.selectTab(tabEl.dataset.tab); return; }
    var lspTog = t.closest('[data-lsp-toggle]');
    if (lspTog) { OS.toggleLspServer(lspTog.dataset.lspToggle); return; }
    var popBtn = t.closest('[data-pop]');
    if (popBtn) { OS.openStatusPop(popBtn); return; }
    var fmAct = t.closest('[data-action="toggle-filemap"]');
    if (fmAct) { if (OS.toggleFilemap) OS.toggleFilemap(); return; }
    var wrapAct = t.closest('[data-action="toggle-wrap"]');
    if (wrapAct) {
      var ctab = OS.currentTab();
      if (ctab && ctab.kind === 'editor') {
        OS.wrapFiles = OS.wrapFiles || {};
        OS.wrapFiles[ctab.payload.name] = !OS.wrapFiles[ctab.payload.name];
        OS.toast('自动换行', OS.wrapFiles[ctab.payload.name] ? '已开启' : '已关闭', 'info');
        OS.render();
      }
      return;
    }
    var overlay = t.closest('.overlay');
    if (overlay && (t === overlay || t.closest('[data-close]'))) { OS.closeOverlays(); return; }
  });
  document.addEventListener('dblclick', function (e) {
    var tabEl = e.target.closest('.tab');
    if (tabEl && !e.target.closest('[data-tab-close]')) {
      var t = OS.state.tabs.filter(function (x) { return x.id === tabEl.dataset.tab; })[0];
      if (t && t.preview) { t.preview = false; OS.render(); }
    }
  });

  // 状态栏弹层
  OS.openStatusPop = function (btn) {
    var p = OS.$('#side-pop');
    if (p) { p.remove(); }
    var kind = btn.dataset.pop;
    var st = OS.state;
    var items = [];
    if (kind === 'indent') items = ['空格: 2', '空格: 4', '空格: 8', 'Tab 宽度: 4'];
    else if (kind === 'charset') items = ['UTF-8', 'GBK', 'UTF-16LE'];
    else if (kind === 'eol') items = ['LF · Linux/macOS', 'CRLF · Windows'];
    else if (kind === 'lang') items = ['Java', 'TypeScript', 'HTML', 'CSS', 'JSON', 'XML', 'Markdown', 'YAML', '纯文本'];
    else if (kind === 'lsp') { OS.openLspPop(btn); return; }
    else if (kind === 'mem') {
      OS.openOverlay('mem', '<div class="dialog dialog-sm" role="dialog" aria-modal="true">' +
        '<div class="dialog-head"><h2>内存使用</h2><button class="icon-btn" data-close="1" aria-label="关闭对话框">' + OS.icon('close', 'ico-sm') + '</button></div>' +
        '<div class="dialog-body"><table class="grid-table"><thead><tr><th>进程</th><th>PID</th><th>工作集</th></tr></thead><tbody>' +
        '<tr><td>OpenStark.exe</td><td>4021</td><td>18.4 MB</td></tr><tr><td>OpenStark 终端宿主</td><td>4033</td><td>9.8 MB</td></tr>' +
        '<tr><td>jdtls</td><td>4102</td><td>14.4 MB</td></tr></tbody></table><p>合计 42.6 MB · 仅供演示</p></div></div>');
      return;
    }
    else if (kind === 'problems') {
      if (OS.toggleProblems) OS.toggleProblems();
      return;
    }
    if (!items.length) return;
    var pop = document.createElement('div');
    pop.className = 'menu-pop';
    pop.id = 'side-pop';
    pop.setAttribute('role', 'menu');
    items.forEach(function (it) {
      var b = document.createElement('button');
      b.className = 'menu-item';
      b.innerHTML = '<span>' + it + '</span>' + (btn.textContent.trim() === it ? '<span class="mi-key">✓</span>' : '');
      b.addEventListener('click', function () {
        pop.remove();
        if (kind === 'lang') {
          var tab = OS.currentTab();
          if (tab && tab.kind === 'editor') { OS.toast('语言模式', '已切换为 ' + it + '（仅当前文件）'); }
        } else {
          OS.toast('已切换', it + '（仅当前文件）');
        }
        OS.render();
      });
      pop.appendChild(b);
    });
    var r = btn.getBoundingClientRect();
    document.body.appendChild(pop);
    var pr = pop.getBoundingClientRect();
    pop.style.left = Math.min(window.innerWidth - pr.width - 8, Math.max(8, r.left)) + 'px';
    pop.style.top = (r.top - pr.height - 4) + 'px';
  };

  // ---- 键盘 ----
  document.addEventListener('keydown', function (e) {
    if (e.key === 'Escape') {
      if (OS.$$('.overlay[data-open]').length) { OS.closeOverlays(); return; }
      if (OS.$$('.menu-pop').length || OS.$('#main-menu')) { OS.closeMenus(); return; }
      var np = OS.$('#notif-pop'); if (np) { np.remove(); return; }
      if (OS.problemsState && OS.problemsState.open) { OS.closeProblems(); return; }
      if (OS.filemapState && OS.filemapState.open) { OS.closeFilemap(); return; }
      if (OS.state.focus) { OS.setFocus(false); return; }
    }
    if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === 'p') { e.preventDefault(); OS.openPalette('command'); return; }
    if (e.ctrlKey && !e.shiftKey && e.key.toLowerCase() === 'p') { e.preventDefault(); OS.openPalette('quick'); return; }
    if (e.ctrlKey && !e.shiftKey && e.key === ',') { e.preventDefault(); OS.setStateScreen('settings'); return; }
    if (e.ctrlKey && e.key.toLowerCase() === 'b') { e.preventDefault(); OS.state.sideCollapsed = !OS.state.sideCollapsed; OS.render(); return; }
    if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === 'k') { e.preventDefault(); OS.setStateScreen('git'); return; }
    if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === 'f') { e.preventDefault(); OS.setFocus(!OS.state.focus); return; }
    if (e.ctrlKey && !e.shiftKey && e.key === '\\') { e.preventDefault(); var ct = OS.currentTab(); if (ct && ct.kind === 'editor') OS.toggleSplit(ct.id); return; }
    if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === 'm') { e.preventDefault(); if (OS.toggleProblems) OS.toggleProblems(); return; }
    if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === 'o') { e.preventDefault(); if (OS.toggleFilemap) OS.toggleFilemap(); return; }
    if (e.key === 'F8' && !e.ctrlKey && !e.altKey && !e.metaKey) { e.preventDefault(); if (OS.problemNext) OS.problemNext(e.shiftKey ? -1 : 1); return; }
    if (e.ctrlKey && e.key.toLowerCase() === 'f' && !OS.$$('.overlay[data-open]').length) {
      var tab = OS.currentTab();
      if (tab && tab.kind === 'editor') {
        e.preventDefault();
        if (OS.toggleFindBar) OS.toggleFindBar();
      }
    }
  });

  // 通知弹层：点击内容区关闭；窗口尺寸变化时保持锚定
  document.addEventListener('mousedown', function (e) {
    var pop = OS.$('#notif-pop');
    if (!pop) return;
    if (pop.contains(e.target) || (e.target.closest && e.target.closest('[data-role="notif"]'))) return;
    pop.remove();
  });
  window.addEventListener('resize', function () {
    var pop = OS.$('#notif-pop');
    if (pop) OS.positionNotifPop(pop);
    OS.positionToastHost();
    var mmRoot = OS.$('#main-menu');
    if (mmRoot) { OS.positionMainMenu(mmRoot); var mmFly = mmRoot.querySelector('.main-menu-flyout'); if (mmFly && !mmFly.hidden && mmRoot._activeBtn) positionFlyout(mmRoot, mmFly, mmRoot._activeBtn); }
  });
  // 窗口尺寸变化时重绘原型控制面板位置由 CSS 固定，无需处理
})();

