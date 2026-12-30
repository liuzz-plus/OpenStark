// 问题面板：汇总工作区诊断，按严重级别筛选与关键词搜索，点击或 F8 / Shift+F8 跳转定位
(function () {
  var OS = window.OS;

  OS.problemsState = {
    open: false,
    h: 240,
    filter: { err: true, warn: true, info: true },
    query: '',
    collapsed: {},
    selectedKey: null
  };

  var SEV_LABEL = { err: '错误', warn: '警告', info: '提示' };
  var SEV_ICON = { err: 'circle-x', warn: 'triangle-alert', info: 'info' };
  var SEV_RANK = { err: 0, warn: 1, info: 2 };
  var docKeydown = null;

  function fileOrder() {
    var order = {};
    var list = [];
    (OS.data.files || []).forEach(function (f) {
      if (OS.data.code && OS.data.code[f.name] && order[f.name] === undefined) {
        order[f.name] = list.length;
        list.push(f.name);
      }
    });
    Object.keys(OS.data.code || {}).forEach(function (n) {
      if (order[n] === undefined) { order[n] = list.length; list.push(n); }
    });
    return list;
  }

  function normSev(sev) {
    return sev === 'err' ? 'err' : sev === 'info' ? 'info' : 'warn';
  }

  function sourceForFile(name) {
    var data = OS.data.code[name];
    var lang = data ? data.lang : '';
    if (OS.state.scenario && OS.state.scenario.editor === 'lsp-missing' && lang === 'Java') return '内置检查';
    var key = OS.lspForLang ? OS.lspForLang(lang) : '';
    var srv = (OS.lspServers || []).filter(function (x) { return x.lang === key && x.state === 'running'; })[0];
    if (!srv) return '内置检查';
    return String(srv.name || '').replace(/（.*$/, '');
  }

  // 汇总工作区全部文件的诊断，按工作区文件顺序与行号升序
  OS.collectProblems = function () {
    var out = [];
    fileOrder().forEach(function (name) {
      var data = OS.data.code[name];
      if (!data) return;
      var probs = (data.problems || []).slice().sort(function (a, b) {
        return (a.line - b.line) || ((a.col || 0) - (b.col || 0));
      });
      var src = sourceForFile(name);
      var dir = (data.path || '').indexOf('/') >= 0 ? data.path.slice(0, data.path.lastIndexOf('/')) : '';
      probs.forEach(function (p, i) {
        var sev = normSev(p.sev);
        out.push({
          key: name + ':' + p.line + ':' + (p.col || 0) + ':' + sev + ':' + i,
          file: name,
          path: data.path || name,
          dir: dir,
          line: p.line,
          col: p.col || 0,
          sev: sev,
          msg: p.msg || '',
          source: src
        });
      });
    });
    return out;
  };

  OS.problemStats = function () {
    var list = OS.collectProblems();
    var s = { total: list.length, err: 0, warn: 0, info: 0, list: list };
    list.forEach(function (p) { s[p.sev]++; });
    return s;
  };

  function visibleProblems() {
    var ps = OS.problemsState;
    var q = String(ps.query || '').trim().toLowerCase();
    return OS.collectProblems().filter(function (p) {
      if (!ps.filter[p.sev]) return false;
      if (!q) return true;
      var hay = (p.msg + ' ' + p.file + ' ' + p.path + ' ' + p.source + ' ' + p.line + ':' + (p.col + 1) + ' ' + SEV_LABEL[p.sev]).toLowerCase();
      return hay.indexOf(q) >= 0;
    });
  }

  function grouped(list) {
    var groups = [];
    var map = {};
    list.forEach(function (p) {
      if (!map[p.file]) {
        map[p.file] = { file: p.file, path: p.path, dir: p.dir, items: [] };
        groups.push(map[p.file]);
      }
      map[p.file].items.push(p);
    });
    return groups;
  }

  function bannerHtml() {
    if (OS.state.scenario.editor !== 'lsp-missing') return '';
    var hasJava = Object.keys(OS.data.code || {}).some(function (n) { return OS.data.code[n].lang === 'Java'; });
    if (!hasJava) return '';
    return '<div class="pd-banner">' + OS.icon('triangle-alert', 'ico-sm') +
      '<span class="grow">未在本机找到 Java 语言服务器（jdtls），当前仅显示内置检查结果。</span>' +
      '<button class="btn btn-sm" data-pd-act="lsp-settings">打开设置</button></div>';
  }

  function emptyHtml() {
    if (!OS.collectProblems().length) {
      return '<div class="empty-state pd-empty-ok">' + OS.icon('circle-check', 'ico') +
        '<strong>没有问题</strong><p>当前工作区没有错误、警告或提示。</p></div>';
    }
    return '<div class="empty-state">' + OS.icon('search', 'ico') +
      '<strong>没有匹配的问题</strong><p>调整严重级别筛选或关键词。</p>' +
      '<button class="btn btn-sm" data-pd-act="clear-filter">清除筛选</button></div>';
  }

  function bodyHtml() {
    var ps = OS.problemsState;
    var list = visibleProblems();
    var html = bannerHtml();
    if (!list.length) return html + emptyHtml();
    grouped(list).forEach(function (g) {
      var collapsed = !!ps.collapsed[g.file];
      var rows = '';
      if (!collapsed) {
        rows = g.items.map(function (p) {
          return '<button class="pd-row' + (ps.selectedKey === p.key ? ' is-active' : '') + '" data-pd-key="' + OS.esc(p.key) + '" data-file="' + OS.esc(p.file) + '" data-line="' + p.line + '" data-sev="' + p.sev + '" title="' + OS.esc(p.msg + ' · 行 ' + p.line + '，列 ' + (p.col + 1)) + '" style="padding-left:' + OS.treeIndent(1) + 'px">' +
            '<span class="pd-chev is-leaf" aria-hidden="true">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
            '<span class="pd-sev sev-' + p.sev + '">' + OS.icon(SEV_ICON[p.sev], 'ico-sm') + '</span>' +
            '<span class="pd-msg">' + OS.esc(p.msg) + '</span>' +
            '<span class="pd-loc">' + p.line + ':' + (p.col + 1) + '</span>' +
            '<span class="pd-src">' + OS.esc(p.source) + '</span>' +
            '</button>';
        }).join('');
      }
      html += '<div class="pd-group">' +
        '<button class="pd-group-head" data-pd-group="' + OS.esc(g.file) + '" aria-expanded="' + (!collapsed) + '" title="' + OS.esc(g.path) + '" style="padding-left:' + OS.treeIndent(0) + 'px">' +
        '<span class="pd-chev' + (collapsed ? '' : ' is-open') + '">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
        '<span class="pd-gico">' + OS.fileIcon(g.file) + '</span>' +
        '<span class="pd-gname">' + OS.esc(g.file) + '</span>' +
        '<span class="pd-gdir">' + OS.esc(g.dir) + '</span>' +
        '<span class="pd-gcount">' + g.items.length + '</span></button>' + rows + '</div>';
    });
    return html;
  }

  function headHtml() {
    var ps = OS.problemsState;
    var stats = OS.problemStats();
    function chip(sev) {
      var on = !!ps.filter[sev];
      return '<button class="pd-chip" data-pd-sev="' + sev + '" aria-pressed="' + (on ? 'true' : 'false') + '" title="' + (on ? '隐藏' : '显示') + SEV_LABEL[sev] + '（' + stats[sev] + '）">' +
        '<span class="pd-dot"></span><span>' + SEV_LABEL[sev] + '</span><span class="pd-n">' + stats[sev] + '</span></button>';
    }
    var groups = grouped(visibleProblems());
    var allCollapsed = groups.length > 0 && groups.every(function (g) { return !!ps.collapsed[g.file]; });
    var q = ps.query || '';
    return '<div class="pd-resizer" id="pd-resizer" title="拖动调整高度，双击恢复默认"></div>' +
      '<div class="pd-head">' +
      '<span class="pd-title">' + OS.icon('circle-alert', 'ico-sm') + '问题</span>' +
      '<div class="pd-filters" role="group" aria-label="按严重级别筛选">' + chip('err') + chip('warn') + chip('info') + '</div>' +
      '<span class="grow"></span>' +
      '<div class="pd-search">' + OS.icon('search', 'ico-sm') +
      '<input id="pd-q" placeholder="筛选问题" autocomplete="off" value="' + OS.esc(q) + '" aria-label="筛选问题">' +
      '<button class="pd-search-clear" type="button" aria-label="清空筛选" data-pd-act="clear-q"' + (q ? '' : ' hidden') + '>' + OS.icon('close', 'ico-sm') + '</button></div>' +
      '<button class="icon-btn" data-pd-act="collapse-all" title="' + (allCollapsed ? '展开全部' : '折叠全部') + '" aria-label="' + (allCollapsed ? '展开全部' : '折叠全部') + '">' + OS.icon(allCollapsed ? 'list-tree' : 'list-collapse', 'ico-sm') + '</button>' +
      '<button class="icon-btn" data-pd-act="close" title="关闭问题面板" aria-label="关闭问题面板">' + OS.icon('close', 'ico-sm') + '</button>' +
      '</div>';
  }

  function refreshBody(dock) {
    var body = OS.$('#pd-body', dock);
    if (!body) return;
    body.innerHTML = bodyHtml();
    body.scrollTop = 0;
    bindBody(dock);
    bindActions(dock);
  }

  function setQuery(dock, value) {
    OS.problemsState.query = value;
    var q = OS.$('#pd-q', dock);
    if (q) q.value = value;
    var clr = OS.$('[data-pd-act="clear-q"]', dock);
    if (clr) clr.hidden = !value;
    refreshBody(dock);
  }

  function bindBody(dock) {
    OS.$$('.pd-group-head', dock).forEach(function (b) {
      b.addEventListener('click', function () {
        var f = b.dataset.pdGroup;
        OS.problemsState.collapsed[f] = !OS.problemsState.collapsed[f];
        OS.renderProblemsDock();
      });
    });
    OS.$$('.pd-row', dock).forEach(function (b) {
      b.addEventListener('click', function () {
        var p = OS.collectProblems().filter(function (x) { return x.key === b.dataset.pdKey; })[0];
        if (p) OS.gotoProblem(p);
      });
      b.addEventListener('contextmenu', function (e) {
        e.preventDefault();
        var p = OS.collectProblems().filter(function (x) { return x.key === b.dataset.pdKey; })[0];
        if (!p) return;
        OS.showMenu(e.clientX, e.clientY, [
          { label: '转到位置', icon: 'crosshair', run: function () { OS.gotoProblem(p); } },
          { label: '复制消息', icon: 'copy', run: function () { OS.copyText(p.msg); } },
          { label: '复制位置', icon: 'copy', run: function () { OS.copyText(p.file + ':' + p.line + ':' + (p.col + 1)); } },
          { label: '在资源管理器中显示', icon: 'folder-open', run: function () {
            OS.state.side = 'files'; OS.state.sideCollapsed = false; OS.render(); OS.locateInTree(p.path);
          } }
        ]);
      });
    });
  }

  function bindActions(dock) {
    var ps = OS.problemsState;
    OS.$$('[data-pd-act]', dock).forEach(function (b) {
      if (b._pdBound) return;
      b._pdBound = true;
      b.addEventListener('click', function () {
        var act = b.dataset.pdAct;
        if (act === 'close') { OS.closeProblems(); return; }
        if (act === 'clear-q') { setQuery(dock, ''); var q = OS.$('#pd-q', dock); if (q) q.focus(); return; }
        if (act === 'clear-filter') {
          ps.filter = { err: true, warn: true, info: true };
          ps.query = '';
          OS.renderProblemsDock();
          return;
        }
        if (act === 'lsp-settings') {
          OS.setStateScreen('settings');
          setTimeout(function () { if (OS.showSettingsCat) OS.showSettingsCat('lsp'); }, 0);
          return;
        }
        if (act === 'collapse-all') {
          var groups = grouped(visibleProblems());
          var allCollapsed = groups.length > 0 && groups.every(function (g) { return !!ps.collapsed[g.file]; });
          groups.forEach(function (g) { ps.collapsed[g.file] = !allCollapsed; });
          OS.renderProblemsDock();
          return;
        }
      });
    });
  }

  function bindDock(dock) {
    var ps = OS.problemsState;
    var rz = OS.$('#pd-resizer', dock);
    if (rz) {
      rz.addEventListener('mousedown', function (e) {
        e.preventDefault();
        var startY = e.clientY;
        var startH = dock.getBoundingClientRect().height;
        var mc = OS.$('.main-col').getBoundingClientRect();
        var maxH = Math.max(140, Math.round((mc.height - 36) * 0.6));
        rz.classList.add('is-dragging');
        document.body.style.userSelect = 'none';
        document.body.style.cursor = 'row-resize';
        function move(ev) {
          var h = Math.max(140, Math.min(maxH, startH + (startY - ev.clientY)));
          dock.style.height = h + 'px';
          ps.h = Math.round(h);
        }
        function up() {
          rz.classList.remove('is-dragging');
          document.body.style.userSelect = '';
          document.body.style.cursor = '';
          document.removeEventListener('mousemove', move);
          document.removeEventListener('mouseup', up);
        }
        document.addEventListener('mousemove', move);
        document.addEventListener('mouseup', up);
      });
      rz.addEventListener('dblclick', function () {
        ps.h = 240;
        OS.renderProblemsDock();
      });
    }
    OS.$$('.pd-chip', dock).forEach(function (b) {
      b.addEventListener('click', function () {
        var sev = b.dataset.pdSev;
        ps.filter[sev] = !ps.filter[sev];
        OS.renderProblemsDock();
      });
    });
    bindActions(dock);
    var q = OS.$('#pd-q', dock);
    if (q) {
      q.addEventListener('input', function () { setQuery(dock, q.value); });
      q.addEventListener('keydown', function (e) {
        if (e.key === 'Escape') {
          if (q.value) { e.stopPropagation(); setQuery(dock, ''); setTimeout(function () { q.focus(); }, 0); }
        } else if (e.key === 'Enter') {
          e.preventDefault();
          var first = visibleProblems()[0];
          if (first) OS.gotoProblem(first);
          else OS.toast('没有可跳转的问题', '当前筛选条件下没有诊断', 'info');
        }
      });
    }
    bindBody(dock);
    dock.onkeydown = function (e) {
      if (e.target && e.target.id === 'pd-q') return;
      if (e.key === 'Escape') return;
      var rows = OS.$$('.pd-row', dock);
      if (!rows.length) return;
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        var cur = rows.findIndex(function (r) { return r.classList.contains('is-active'); });
        var next = e.key === 'ArrowDown' ? Math.min(rows.length - 1, cur < 0 ? 0 : cur + 1) : Math.max(0, cur < 0 ? rows.length - 1 : cur - 1);
        ps.selectedKey = rows[next].dataset.pdKey;
        rows.forEach(function (r, i) { r.classList.toggle('is-active', i === next); });
        rows[next].scrollIntoView({ block: 'nearest' });
        rows[next].focus({ preventScroll: true });
      } else if (e.key === 'Enter') {
        var active = rows.filter(function (r) { return r.classList.contains('is-active'); })[0];
        if (active) {
          e.preventDefault();
          var p = OS.collectProblems().filter(function (x) { return x.key === active.dataset.pdKey; })[0];
          if (p) OS.gotoProblem(p);
        }
      }
    };
    // 面板内容整体可聚焦（点击分组标题等非焦点元素后仍可用方向键与 F8 继续导航）
    dock.tabIndex = -1;
    docKeydown = dock.onkeydown;
  }

  // 全局兜底：问题面板打开且焦点不在面板内时，方向键仍可导航（不抢输入框焦点）
  document.addEventListener('keydown', function (e) {
    var dock = OS.$('#problems-dock');
    if (!dock || dock.hidden || !docKeydown) return;
    if (dock.contains(e.target)) return;
    var tag = e.target && e.target.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || (e.target && e.target.isContentEditable)) return;
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') docKeydown(e);
  });

  OS.renderProblemsDock = function () {
    var dock = OS.$('#problems-dock');
    if (!dock) return;
    var ps = OS.problemsState;
    if (!ps.open) {
      dock.hidden = true;
      dock.innerHTML = '';
      dock.onkeydown = null;
      docKeydown = null;
      return;
    }
    var body = OS.$('#pd-body', dock);
    var scroll = body ? body.scrollTop : 0;
    var mc = OS.$('.main-col');
    var maxH = mc ? Math.max(140, Math.round((mc.getBoundingClientRect().height - 36) * 0.6)) : 600;
    var h = Math.max(140, Math.min(ps.h || 240, maxH));
    dock.hidden = false;
    dock.style.height = h + 'px';
    dock.innerHTML = headHtml() + '<div class="pd-body" id="pd-body" tabindex="-1">' + bodyHtml() + '</div>';
    bindDock(dock);
    var nb = OS.$('#pd-body', dock);
    if (nb) {
      nb.scrollTop = scroll;
      var active = nb.querySelector('.pd-row.is-active');
      if (active) active.scrollIntoView({ block: 'nearest' });
    }
  };

  OS.markProblemsActive = function () {
    var dock = OS.$('#problems-dock');
    if (!dock) return;
    var key = OS.problemsState.selectedKey;
    var rows = OS.$$('.pd-row', dock);
    rows.forEach(function (r) { r.classList.toggle('is-active', r.dataset.pdKey === key); });
    var active = rows.filter(function (r) { return r.dataset.pdKey === key; })[0];
    if (active) {
      active.scrollIntoView({ block: 'nearest' });
      if (dock.contains(document.activeElement)) active.focus({ preventScroll: true });
    }
  };

  OS.gotoProblem = function (p) {
    if (!p) return;
    var ps = OS.problemsState;
    ps.selectedKey = p.key;
    var st = OS.state;
    var tab = st.tabs.filter(function (t) { return t.kind === 'editor' && t.payload && t.payload.name === p.file; })[0];
    function reveal() {
      OS.gotoLine(p.file, p.line);
      if (OS.renderStatusbar) OS.renderStatusbar();
      OS.markProblemsActive();
    }
    if (tab) {
      tab.preview = false;
      if (tab.id === st.activeTab) reveal();
      else { OS.selectTab(tab.id); setTimeout(reveal, 0); }
    } else {
      OS.openFile(p.file, { pin: true });
      setTimeout(reveal, 0);
    }
  };

  OS.problemNext = function (dir) {
    dir = dir < 0 ? -1 : 1;
    var all = OS.collectProblems();
    if (!all.length) { OS.toast('没有可跳转的问题', '当前工作区没有诊断', 'info'); return; }
    var ps = OS.problemsState;
    var idx = all.findIndex(function (p) { return p.key === ps.selectedKey; });
    var target = null;
    if (idx >= 0) {
      target = all[(idx + dir + all.length) % all.length];
    } else {
      var tab = OS.currentTab();
      var file = tab && tab.kind === 'editor' ? tab.payload.name : null;
      var line = OS.outlineCurrentLine || 1;
      if (file) {
        var inFile = all.filter(function (p) { return p.file === file; });
        if (inFile.length) {
          if (dir > 0) target = inFile.filter(function (p) { return p.line > line; })[0] || inFile[0];
          else target = inFile.filter(function (p) { return p.line < line; }).pop() || inFile[inFile.length - 1];
        }
      }
      if (!target) target = dir > 0 ? all[0] : all[all.length - 1];
    }
    OS.gotoProblem(target);
  };

  OS.openProblems = function () {
    OS.problemsState.open = true;
    OS.renderProblemsDock();
    if (OS.renderStatusbar) OS.renderStatusbar();
  };

  OS.closeProblems = function () {
    OS.problemsState.open = false;
    OS.renderProblemsDock();
    if (OS.renderStatusbar) OS.renderStatusbar();
  };

  OS.toggleProblems = function (force) {
    OS.problemsState.open = typeof force === 'boolean' ? force : !OS.problemsState.open;
    OS.renderProblemsDock();
    if (OS.renderStatusbar) OS.renderStatusbar();
  };
})();
