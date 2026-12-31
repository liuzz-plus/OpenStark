// 文件地图：整工程关系地图（节点 + 连线）。以工程目录树为骨架，节点为目录 / 文件 / 类 / 方法，
// 连线表示包含 / 调用 / 实现关系；支持缩放平移、点节点聚焦调用链、点用法跳到调用处并高亮。
// 底部状态栏按钮、命令面板或 Ctrl+Shift+O 打开（覆盖在编辑区下方），Esc 或再点按钮关闭。
(function () {
  var OS = window.OS;

  OS.filemapState = {
    open: false,
    h: 420,
    zoom: 1,
    tx: 0,
    ty: 0,
    selected: null,   // 节点 id
    filter: '',
    showCalls: true
  };

  var COL = {
    dir: '#7a879c',
    file: '#64748b',
    class: '#2563eb',
    interface: '#0e7490',
    enum: '#b45309',
    method: '#7c3aed',
    field: '#64748b'
  };
  var LABEL = { dir: '目录', file: '文件', class: '类', interface: '接口', enum: '枚举', method: '方法', field: '字段' };
  var ICON = { dir: 'folder-closed', file: 'file', class: 'braces', interface: 'braces', enum: 'tag', method: 'code', field: 'text-wrap' };

  // ---------- 模型构建 ----------
  // 从演示数据与源码解析出工程图：目录 → 文件 → 类 / 接口 / 枚块 → 方法 / 字段；再扫描方法体提取调用边。
  function buildGraph() {
    var files = (OS.data.files || []).filter(function (f) { return OS.data.code && OS.data.code[f.name]; });
    var nodes = {};
    var edges = [];
    var nodeRoot = { id: 'dir:root', kind: 'dir', name: OS.data.workspace || 'workspace', parent: null, depth: 0, line: 0 };
    nodes[nodeRoot.id] = nodeRoot;

    function ensureDir(path) {
      if (!path || path === '.') return nodeRoot.id;
      var id = 'dir:' + path;
      if (nodes[id]) return id;
      var idx = path.lastIndexOf('/');
      var parent = idx >= 0 ? ensureDir(path.slice(0, idx)) : nodeRoot.id;
      nodes[id] = { id: id, kind: 'dir', name: path.slice(idx + 1), parent: parent, path: path, depth: 0 };
      edges.push({ from: parent, to: id, kind: 'contain' });
      return id;
    }

    var methodsByFile = {};   // file -> [{id,name}]
    var typesByFile = {};

    files.forEach(function (f) {
      var data = OS.data.code[f.name];
      var path = data.path || f.path;
      var dirPath = path.indexOf('/') >= 0 ? path.slice(0, path.lastIndexOf('/')) : '';
      var dirId = ensureDir(dirPath);
      var fileId = 'file:' + f.name;
      nodes[fileId] = { id: fileId, kind: 'file', name: f.name, parent: dirId, path: path, file: f.name, lang: data.lang, lines: data.lines.length, depth: 2 };
      edges.push({ from: dirId, to: fileId, kind: 'contain' });

      var symbols = OS.outlineFor ? OS.outlineFor(f.name) : [];
      var types = symbols.filter(function (s) { return s.kind === 'class' || s.kind === 'interface' || s.kind === 'enum' || s.kind === 'record' || s.kind === 'annotation'; });
      var members = symbols.filter(function (s) { return s.kind !== 'class' && s.kind !== 'interface' && s.kind !== 'enum' && s.kind !== 'record' && s.kind !== 'annotation' && s.kind !== 'heading' && s.kind !== 'tag' && s.kind !== 'key'; });
      typesByFile[f.name] = [];
      methodsByFile[f.name] = [];

      if (!types.length) {
        // 没有类型声明的文件（xml / md / yml）：文件本身为叶节点，方法不可从符号得到
        return;
      }
      types.forEach(function (t) {
        var tid = 'type:' + f.name + ':' + t.name;
        if (nodes[tid]) return;
        nodes[tid] = { id: tid, kind: t.kind, name: t.name, parent: fileId, file: f.name, line: t.line, depth: 3, detail: t.detail || '' };
        edges.push({ from: fileId, to: tid, kind: 'contain' });
        typesByFile[f.name].push({ id: tid, name: t.name });
      });
      members.forEach(function (m) {
        var owner = types.filter(function (t) { return m.line >= t.line; }).pop() || types[0];
        var oid = 'type:' + f.name + ':' + owner.name;
        var kind = (m.kind === 'constructor') ? 'method' : (m.kind === 'constant' ? 'field' : m.kind);
        var mid = 'mem:' + f.name + ':' + owner.name + ':' + m.name + ':' + m.line;
        nodes[mid] = { id: mid, kind: kind, name: m.name, parent: oid, file: f.name, line: m.line, depth: 4, detail: m.detail || '', params: m.params || '' };
        edges.push({ from: oid, to: mid, kind: 'contain' });
        if (kind === 'method') methodsByFile[f.name].push({ id: mid, name: m.name, type: owner.name });
      });
    });

    // 目录链合并：只有一个子目录且没有文件子项的单链目录合并为一行（与资源管理器一致）
    var merged = true;
    while (merged) {
      merged = false;
      Object.keys(nodes).forEach(function (id) {
        var n = nodes[id];
        if (!n) return;
        if (n.kind !== 'dir' || id === nodeRoot.id) return;
        var kids = edges.filter(function (e) { return e.kind === 'contain' && e.from === id; }).map(function (e) { return e.to; });
        var child = kids.length === 1 ? nodes[kids[0]] : null;
        if (child && child.kind === 'dir') {
          n.name = n.name + '/' + child.name;
          n.path = child.path;
          edges.forEach(function (e) { if (e.kind === 'contain' && e.from === kids[0]) e.from = id; });
          delete nodes[kids[0]];
          edges = edges.filter(function (e) { return !(e.kind === 'contain' && e.to === kids[0]); });
          merged = true;
        }
      });
    }
    // 深度 = 父深度 + 1（根 0）
    (function assign(id, d) {
      nodes[id].depth = d;
      edges.forEach(function (e) { if (e.kind === 'contain' && e.from === id) assign(e.to, d + 1); });
    })(nodeRoot.id, 0);

    // 调用边：对每个方法，扫描方法体（从声明行到下一个同级声明或文件尾），匹配其他方法的简单名 `name(` 或 `x.name(`
    var bySimple = {};   // simpleName -> [{file, methodId, typeName}]
    files.forEach(function (f) {
      (methodsByFile[f.name] || []).forEach(function (m) {
        (bySimple[m.name] = bySimple[m.name] || []).push({ file: f.name, id: m.id, type: m.type });
      });
    });
    var seenEdge = {};
    files.forEach(function (f) {
      var data = OS.data.code[f.name];
      var lines = data.lines;
      (methodsByFile[f.name] || []).forEach(function (m) {
        var mn = nodes[m.id];
        var end = lines.length;
        var nextDecl = (methodsByFile[f.name] || []).filter(function (x) { return nodes[x.id].line > mn.line; }).sort(function (a, b) { return nodes[a.id].line - nodes[b.id].line; })[0];
        if (nextDecl) end = nodes[nextDecl.id].line - 1;
        for (var li = mn.line; li <= end && li <= lines.length; li++) {
          var code = lines[li - 1].replace(/\/\/.*$/, '').replace(/"(?:[^"\\]|\\.)*"/g, '""');
          // 匹配方法调用（排除声明行自身）
          var re = /\b([A-Za-z_]\w*)\s*\(/g, mm;
          while ((mm = re.exec(code))) {
            var callee = mm[1];
            if (li === mn.line && callee === m.name) continue;
            (bySimple[callee] || []).forEach(function (t) {
              if (t.id === m.id) return;
              var key = m.id + '->' + t.id;
              if (seenEdge[key]) return;
              seenEdge[key] = true;
              // 取调用行号作为边标签（调用的落点），并标记是否 else-if 递归调用自身
              edges.push({ from: m.id, to: t.id, kind: 'call', line: li, callee: callee });
              // 反向字段/引用关系：同一文件内通过字段调用其它类方法时，把字段所属类型的“依赖”也连上
            });
          }
        }
      });
    });

    // 类型依赖（imports / 字段类型 / 参数类型出现其它类型名）→ 虚线依赖边，便于看模块关系
    files.forEach(function (f) {
      var data = OS.data.code[f.name];
      var lines = data.lines.join('\n');
      (typesByFile[f.name] || []).forEach(function (t) {
        Object.keys(nodes).forEach(function (id) {
          var n = nodes[id];
          if (n.kind !== 'class' && n.kind !== 'interface') return;
          if (n.file === f.name) return;
          var re = new RegExp('\\b' + n.name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&') + '\\b');
          if (re.test(lines)) {
            var key = 'dep:' + t.id + '->' + id;
            if (!seenEdge[key]) { seenEdge[key] = true; edges.push({ from: t.id, to: id, kind: 'dep' }); }
          }
        });
      });
    });

    return { nodes: nodes, edges: edges, root: nodeRoot.id };
  }

  // ---------- 布局 ----------
  // 横向树（左 → 右）：目录 / 文件 / 类型 / 成员 逐层向右展开；目录按“子树大小”占位，避免重叠。
  // 调用关系用跨层弧线连接。
  var COL_W = 200, NODE_H = 28, NODE_W = 176, H_GAP = 26;

  function layout(rootId, nodes, edges) {
    var children = {};
    edges.forEach(function (e) {
      if (e.kind !== 'contain') return;
      (children[e.from] = children[e.from] || []).push(e.to);
    });
    // 稳定排序：目录在前，文件在后；同层按名称
    Object.keys(children).forEach(function (k) {
      children[k].sort(function (a, b) {
        var na = nodes[a], nb = nodes[b];
        var ra = na.kind === 'dir' ? 0 : na.kind === 'file' ? 1 : 2;
        var rb = nb.kind === 'dir' ? 0 : nb.kind === 'file' ? 1 : 2;
        return ra - rb || na.name.localeCompare(nb.name, undefined, { numeric: true });
      });
    });
    var pos = {};
    var cursor = 0;
    var maxDepth = 0;
    function walk(id) {
      var n = nodes[id];
      var kids = children[id] || [];
      maxDepth = Math.max(maxDepth, n.depth || 0);
      if (!kids.length) {
        pos[id] = { x: 0, y: cursor };
        cursor += NODE_H + 8;
        return pos[id].y;
      }
      var firstY = null;
      kids.forEach(function (k, i) {
        var y = walk(k);
        if (i === 0) firstY = y;
      });
      var lastY = null;
      // 返回子树中心
      var ys = kids.map(function (k) { return pos[k].y; });
      var cy = (ys[0] + ys[ys.length - 1]) / 2;
      pos[id] = { x: 0, y: cy };
      return cy;
    }
    walk(rootId);
    // 按深度分配 x
    Object.keys(pos).forEach(function (id) {
      var n = nodes[id];
      pos[id].x = (n.depth || 0) * (NODE_W + H_GAP) + 30;
      pos[id].y = pos[id].y + 20;
    });
    var maxX = (maxDepth + 1) * (NODE_W + H_GAP) + 30;
    return { pos: pos, width: maxX, height: cursor + 40, children: children };
  }

  // ---------- 渲染 ----------
  function nodeKindClass(k) {
    if (k === 'dir') return 'dir';
    if (k === 'file') return 'file';
    if (k === 'method') return 'method';
    if (k === 'field') return 'field';
    if (k === 'interface') return 'interface';
    if (k === 'enum') return 'enum';
    return 'class';
  }

  function buildSvgHtml(g, lay, st) {
    var nodes = g.nodes, pos = lay.pos;
    var hitSet = null;
    if (st.filter) {
      var q = st.filter.toLowerCase();
      hitSet = {};
      Object.keys(nodes).forEach(function (id) {
        var n = nodes[id];
        if (n.name.toLowerCase().indexOf(q) >= 0 || (LABEL[n.kind] || '').toLowerCase().indexOf(q) >= 0) hitSet[id] = true;
      });
    }
    // 选中节点的相邻（调用链前后）
    var related = null;
    if (st.selected) {
      related = {};
      edgesOf(g, st.selected).forEach(function (e) { related[e.from] = true; related[e.to] = true; });
    }
    var svg = '<svg class="fm-svg" xmlns="http://www.w3.org/2000/svg" width="' + lay.width + '" height="' + lay.height + '" viewBox="0 0 ' + lay.width + ' ' + lay.height + '">';
    svg += '<defs>' +
      '<marker id="fm-arrow-call" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0 0 L10 5 L0 10 z" fill="#2563eb"/></marker>' +
      '<marker id="fm-arrow-dep" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="6" markerHeight="6" orient="auto-start-reverse"><path d="M0 0 L10 5 L0 10 z" fill="#7a879c"/></marker>' +
      '<marker id="fm-arrow-call-hl" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="8" markerHeight="8" orient="auto-start-reverse"><path d="M0 0 L10 5 L0 10 z" fill="#7c3aed"/></marker>' +
      '</defs>';

    // 边：先画依赖/包含（细灰），再画调用（带箭头）
    function fromXY(id) { var p = pos[id]; var n = nodes[id]; var h = nodeHeight(n); return { x: p.x + NODE_W, y: p.y + h / 2 }; }
    function toXY(id) { var p = pos[id]; var n = nodes[id]; var h = nodeHeight(n); return { x: p.x, y: p.y + h / 2 }; }

    g.edges.forEach(function (e, i) {
      if (!pos[e.from] || !pos[e.to]) return;
      var nf = nodes[e.from], nt = nodes[e.to];
      var a = fromXY(e.from), b = toXY(e.to);
      var hl = st.selected && (e.from === st.selected || e.to === st.selected);
      var dim = (hitSet && !hitSet[e.from] && !hitSet[e.to]) || (related && !hl);
      if (e.kind === 'contain') {
        // 树状连接：正交折线
        var midX = (a.x + b.x) / 2;
        var path = 'M' + a.x + ' ' + a.y + ' C' + midX + ' ' + a.y + ' ' + midX + ' ' + b.y + ' ' + b.x + ' ' + b.y;
        svg += '<path class="fm-edge fm-edge-contain' + (hl ? ' is-hl' : '') + (dim ? ' is-dim' : '') + '" d="' + path + '"/>';
      } else if (e.kind === 'call') {
        if (!st.showCalls) return;
        // 跨层弧线：控制点向上/下弯曲
        var sameCol = Math.abs(a.x - b.x) < 2;
        var lift = Math.max(40, Math.abs(b.y - a.y) / 2);
        var c1 = { x: a.x + 70, y: a.y - lift };
        var c2 = { x: b.x - 70, y: b.y };
        var d = sameCol
          ? 'M' + a.x + ' ' + a.y + ' C' + (a.x + 90) + ' ' + (a.y - 60) + ' ' + (b.x - 90) + ' ' + (b.y - 60) + ' ' + b.x + ' ' + b.y
          : 'M' + a.x + ' ' + a.y + ' C' + c1.x + ' ' + c1.y + ' ' + (b.x - 60) + ' ' + (b.y + 20) + ' ' + b.x + ' ' + b.y;
        svg += '<path class="fm-edge fm-edge-call' + (hl ? ' is-hl' : '') + (dim ? ' is-dim' : '') + '" d="' + d + '" marker-end="url(#' + (hl ? 'fm-arrow-call-hl' : 'fm-arrow-call') + ')"/>';
      } else if (e.kind === 'dep') {
        var midX2 = (a.x + b.x) / 2;
        var d2 = 'M' + a.x + ' ' + a.y + ' C' + midX2 + ' ' + a.y + ' ' + midX2 + ' ' + b.y + ' ' + b.x + ' ' + b.y;
        svg += '<path class="fm-edge fm-edge-dep' + (hl ? ' is-hl' : '') + (dim ? ' is-dim' : '') + '" d="' + d2 + '" marker-end="url(#fm-arrow-dep)"/>';
      }
    });

    // 节点
    Object.keys(nodes).forEach(function (id) {
      var n = nodes[id], p = pos[id];
      if (!p) return;
      var h = nodeHeight(n);
      var kc = nodeKindClass(n.kind);
      var dim = hitSet && !hitSet[id] ? ' is-dim' : '';
      var rel = related && related[id] ? ' is-related' : '';
      var sel = st.selected === id ? ' is-selected' : '';
      var col = COL[n.kind] || COL.class;
      svg += '<g class="fm-node fm-n-' + kc + dim + rel + sel + '" data-fm-node="' + OS.esc(id) + '" transform="translate(' + p.x + ',' + p.y + ')" style="--fm-k:' + col + '">' +
        '<rect class="fm-node-box" width="' + NODE_W + '" height="' + h + '" rx="8"/>' +
        '<g class="fm-node-icon" transform="translate(9,' + Math.round(h / 2 - 6.5) + ')">' + nodeIconSvg(ICON[n.kind] || 'file', col) + '</g>' +
        '<text class="fm-node-name" x="28" y="' + (h / 2 + 4) + '">' + OS.esc(trunc(n.name, 20)) + '</text>' +
        (n.kind === 'method' || n.kind === 'field' ? '<text class="fm-node-line" x="' + (NODE_W - 8) + '" y="' + (h / 2 + 4) + '" text-anchor="end">' + n.line + '</text>' : '') +
        '</g>';
    });
    svg += '</svg>';
    return svg;
  }

  // SVG 内联图标：用固定尺寸的嵌套 <svg> + 图标路径（外层 CSS 尺寸对内嵌 svg 不生效）
  function iconPath(name) {
    return (window.OpenStarkIcons && window.OpenStarkIcons[name]) || (window.OpenStarkIcons && window.OpenStarkIcons['file']) || '';
  }
  function nodeIconSvg(name, color) {
    return '<svg class="fm-ico" x="0" y="0" width="13" height="13" viewBox="0 0 1024 1024" fill="' + (color || 'currentColor') + '" aria-hidden="true"><path d="' + iconPath(name) + '"/></svg>';
  }
  function nodeHeight(n) { return n.kind === 'dir' ? 26 : 28; }
  function trunc(s, n) { return s.length > n ? s.slice(0, n - 1) + '…' : s; }

  function edgesOf(g, id) {
    var out = [];
    g.edges.forEach(function (e) { if (e.from === id || e.to === id) out.push(e); });
    return out;
  }

  // 选中节点的调用关系清单：调用了谁 / 被谁调用
  function callsOf(g, id) {
    var out = [], inn = [];
    g.edges.forEach(function (e) {
      if (e.kind !== 'call') return;
      if (e.from === id) out.push(e);
      if (e.to === id) inn.push(e);
    });
    return { out: out, in: inn };
  }

  OS.renderFilemap = function () {
    var dock = OS.$('#filemap-dock');
    if (!dock) return;
    var st = OS.filemapState;
    if (!st.open) { dock.hidden = true; dock.innerHTML = ''; return; }
    var dockH = Math.max(200, st.h || 420);

    var g = OS.filemapGraph;
    if (!g || g._stale) {
      g = OS.filemapGraph = buildGraph();
      g._stale = false;
    }
    var lay = g._layout;
    if (!lay || lay._stale) { lay = g._layout = layout(g.root, g.nodes, g.edges); lay._stale = false; }

    var selected = st.selected && g.nodes[st.selected] ? st.selected : null;
    var html = '<div class="fm-resizer" id="fm-resizer" title="拖动调整高度，双击恢复"></div>';
    html += '<div class="fm-head">' +
      '<span class="fm-title">' + OS.icon('layout-dashboard', 'ico-sm') + '工程地图</span>' +
      '<span class="fm-proj" title="' + OS.esc(OS.data.workspacePath || '') + '">' + OS.esc(OS.data.workspace) + '</span>' +
      '<span class="fm-count" title="节点 / 连线">' + Object.keys(g.nodes).length + ' 节点 · ' + g.edges.filter(function (e) { return e.kind === 'call'; }).length + ' 调用 · ' + g.edges.filter(function (e) { return e.kind === 'dep'; }).length + ' 依赖</span>' +
      '<span class="grow"></span>' +
      '<div class="fm-search"><span class="fm-search-ico">' + OS.icon('search', 'ico-sm') + '</span>' +
      '<input id="fm-q" placeholder="查找节点（类 / 方法 / 文件）" value="' + OS.esc(st.filter || '') + '" autocomplete="off" spellcheck="false"></div>' +
      '<button class="icon-btn" data-fm-act="zoom-out" title="缩小" aria-label="缩小">' + OS.icon('zoom-out', 'ico-sm') + '</button>' +
      '<span class="fm-zoom" id="fm-zoom">' + Math.round(st.zoom * 100) + '%</span>' +
      '<button class="icon-btn" data-fm-act="zoom-in" title="放大" aria-label="放大">' + OS.icon('zoom-in', 'ico-sm') + '</button>' +
      '<button class="icon-btn" data-fm-act="fit" title="适应窗口" aria-label="适应窗口">' + OS.icon('maximize', 'ico-sm') + '</button>' +
      '<button class="icon-btn" data-fm-act="reset" title="复位视图" aria-label="复位视图">' + OS.icon('rotate-ccw', 'ico-sm') + '</button>' +
      '<button class="icon-btn" data-fm-act="close" title="关闭（Esc）" aria-label="关闭工程地图">' + OS.icon('close', 'ico-sm') + '</button>' +
      '</div>';

    html += '<div class="fm-body" id="fm-body">';
    html += '<div class="fm-stage" id="fm-stage">' +
      '<div class="fm-canvas" id="fm-canvas" style="transform:translate(' + st.tx + 'px,' + st.ty + 'px) scale(' + st.zoom + ')">' + buildSvgHtml(g, lay, st) + '</div>' +
      '</div>';
    // 右侧详情：选中节点信息 + 调用链 + 图例
    html += '<aside class="fm-side" id="fm-side">' + renderSide(g, selected) + '</aside>';
    html += '</div>';

    dock.hidden = false;
    dock.style.height = dockH + 'px';
    dock.innerHTML = html;
    bindDock(dock, g, lay);

    var qEl = OS.$('#fm-q', dock);
    if (qEl && !st._focusedOnce && !selected) {
      st._focusedOnce = true;
      setTimeout(function () { var el = OS.$('#fm-q'); if (el) { el.focus(); el.setSelectionRange(el.value.length, el.value.length); } }, 0);
    }
  };

  function renderSide(g, selected) {
    var h = '';
    if (!selected) {
      h += '<div class="fm-side-card"><div class="fm-side-title">' + OS.icon('info', 'ico-sm') + '工程关系图</div>' +
        '<p class="fm-side-p">以工程目录为骨架展开到文件、类与方法；连线表示包含（灰线）、调用（蓝箭头）与依赖（虚线）。</p>' +
        '<p class="fm-side-p">点击节点查看它的调用链；点击下方调用项跳到调用处。</p></div>';
      h += '<div class="fm-legend">' +
        '<div class="fm-legend-row"><span class="fm-legend-line l-contain"></span>包含（目录 / 文件 / 类 / 成员）</div>' +
        '<div class="fm-legend-row"><span class="fm-legend-line l-call"></span>调用（方法调用其他方法，箭头指向被调用方）</div>' +
        '<div class="fm-legend-row"><span class="fm-legend-line l-dep"></span>依赖（类型间引用）</div>' +
        '</div>';
      return h;
    }
    var n = g.nodes[selected];
    var calls = callsOf(g, selected);
    h += '<div class="fm-side-card">' +
      '<div class="fm-side-title" style="color:' + (COL[n.kind] || COL.class) + '">' + OS.icon(ICON[n.kind] || 'file', 'ico-sm') + '<span>' + OS.esc(n.name) + '</span></div>' +
      '<div class="fm-kv"><span>类型</span><b>' + (LABEL[n.kind] || n.kind) + '</b></div>' +
      (n.file ? '<div class="fm-kv"><span>文件</span><b class="fm-mono">' + OS.esc(n.file) + '</b></div>' : '') +
      (n.line ? '<div class="fm-kv"><span>行号</span><b class="fm-mono">' + n.line + '</b></div>' : '') +
      (n.kind === 'method' || n.kind === 'field' ? '' : '') +
      '<div class="fm-side-actions">' +
      (n.kind !== 'dir' ? '<button class="btn btn-ghost btn-sm" data-fm-side="goto">' + OS.icon('crosshair', 'ico-sm') + '在编辑器中打开</button>' : '') +
      '<button class="btn btn-ghost btn-sm" data-fm-side="clear">' + OS.icon('close', 'ico-sm') + '取消选中</button>' +
      '</div>' +
      '</div>';
    if (n.kind === 'method' || n.kind === 'field' || n.kind === 'class' || n.kind === 'interface' || n.kind === 'enum') {
      h += '<div class="fm-side-card"><div class="fm-side-sub">调用（' + calls.out.length + '）</div>' +
        (calls.out.length ? calls.out.map(function (e) {
          var t = g.nodes[e.to];
          return '<button class="fm-call" data-fm-node="' + OS.esc(e.to) + '" data-fm-line="' + (e.line || '') + '" data-fm-file="' + OS.esc(n.file || '') + '" title="' + OS.esc('调用 ' + t.name + (e.line ? ' · 调用处行 ' + e.line : '')) + '">' +
            '<span class="fm-call-dir">→</span><span class="fm-call-name">' + OS.esc(t.name) + '</span>' +
            '<span class="fm-call-file">' + OS.esc((n.file || '').replace(/\.java$/, '')) + (e.line ? ':' + e.line : '') + '</span></button>';
        }).join('') : '<div class="fm-side-empty">没有向下调用</div>') + '</div>';
      h += '<div class="fm-side-card"><div class="fm-side-sub">被调用（' + calls.in.length + '）</div>' +
        (calls.in.length ? calls.in.map(function (e) {
          var t = g.nodes[e.from];
          return '<button class="fm-call" data-fm-node="' + OS.esc(e.from) + '" data-fm-line="' + (e.line || '') + '" data-fm-file="' + OS.esc(t.file || '') + '" title="' + OS.esc(t.name + ' 调用 ' + n.name) + '">' +
            '<span class="fm-call-dir">←</span><span class="fm-call-name">' + OS.esc(t.name) + '</span>' +
            '<span class="fm-call-file">' + OS.esc((t.file || '').replace(/\.java$/, '') + (e.line ? ':' + e.line : '')) + '</span></button>';
        }).join('') : '<div class="fm-side-empty">没有调用方</div>') + '</div>';
      // 类型级依赖
      var deps = g.edges.filter(function (e) { return e.kind === 'dep' && e.from === selected; });
      if (deps.length) {
        h += '<div class="fm-side-card"><div class="fm-side-sub">依赖（' + deps.length + '）</div>' +
          deps.map(function (e) {
            var t = g.nodes[e.to];
            return '<button class="fm-call" data-fm-node="' + OS.esc(e.to) + '"><span class="fm-call-dir">·</span><span class="fm-call-name">' + OS.esc(t.name) + '</span><span class="fm-call-file">' + OS.esc(t.file || '') + '</span></button>';
          }).join('') + '</div>';
      }
    }
    return h;
  }

  function bindDock(dock, g, lay) {
    var st = OS.filemapState;
    var stage = OS.$('#fm-stage', dock);
    var canvas = OS.$('#fm-canvas', dock);

    // 节点点击：选中并高亮调用链；双击跳转
    OS.$$('.fm-node', dock).forEach(function (el) {
      el.addEventListener('click', function (e) {
        e.stopPropagation();
        OS.selectFilemapNode(el.dataset.fmNode);
      });
      el.addEventListener('dblclick', function (e) { e.stopPropagation(); OS.selectFilemapNode(el.dataset.fmNode); jumpToNode(g, el.dataset.fmNode); });
    });
    // 点空白取消选中
    if (stage) {
      stage.addEventListener('click', function (e) {
        if (e.target.closest('.fm-node') || e.target.closest('.fm-edge')) return;
        if (st.selected) { st.selected = null; OS.renderFilemap(); }
      });
      // 拖动平移
      var drag = null;
      stage.addEventListener('mousedown', function (e) {
        if (e.target.closest('.fm-node') || e.target.closest('.fm-side') || e.target.closest('.fm-head') || e.target.closest('.fm-resizer')) return;
        if (e.button !== 0) return;
        drag = { sx: e.clientX, sy: e.clientY, tx: st.tx, ty: st.ty };
        stage.classList.add('is-dragging');
      });
      document.addEventListener('mousemove', function (e) {
        if (!drag) return;
        st.tx = drag.tx + (e.clientX - drag.sx);
        st.ty = drag.ty + (e.clientY - drag.sy);
        if (canvas) canvas.style.transform = 'translate(' + st.tx + 'px,' + st.ty + 'px) scale(' + st.zoom + ')';
      });
      document.addEventListener('mouseup', function () {
        if (!drag) return;
        drag = null; stage.classList.remove('is-dragging');
      });
      // 滚轮缩放（Ctrl / 普通滚轮统一缩放地图，避免抢面板滚动）
      stage.addEventListener('wheel', function (e) {
        e.preventDefault();
        var dir = e.deltaY < 0 ? 1 : -1;
        setZoom(st.zoom * (dir > 0 ? 1.1 : 1 / 1.1));
      }, { passive: false });
    }

    function setZoom(z) {
      st.zoom = Math.max(0.35, Math.min(2, Math.round(z * 100) / 100));
      if (canvas) canvas.style.transform = 'translate(' + st.tx + 'px,' + st.ty + 'px) scale(' + st.zoom + ')';
      var zEl = OS.$('#fm-zoom', dock); if (zEl) zEl.textContent = Math.round(st.zoom * 100) + '%';
    }

    // 搜索
    var q = OS.$('#fm-q', dock);
    if (q) {
      q.addEventListener('input', function () {
        st.filter = q.value;
        var pos = q.selectionStart;
        OS.renderFilemap();
        var nq = OS.$('#fm-q');
        if (nq) { nq.focus(); nq.setSelectionRange(pos, pos); }
      });
      q.addEventListener('keydown', function (e) {
        if (e.key === 'Enter') {
          e.preventDefault();
          var hit = findNode(g, st.filter);
          if (hit) {
            OS.selectFilemapNode(hit);
            centerOn(g, lay, hit);
            jumpToNode(g, hit);
          } else if (st.filter) OS.toast('没有匹配', '未找到节点：' + st.filter, 'info');
        } else if (e.key === 'Escape') {
          e.stopPropagation();
          if (q.value) { q.value = ''; st.filter = ''; OS.renderFilemap(); } else OS.closeFilemap();
        }
      });
    }

    OS.$$('[data-fm-act]', dock).forEach(function (b) {
      b.addEventListener('click', function () {
        var act = b.dataset.fmAct;
        if (act === 'close') OS.closeFilemap();
        else if (act === 'zoom-in') setZoom(st.zoom * 1.2);
        else if (act === 'zoom-out') setZoom(st.zoom / 1.2);
        else if (act === 'fit') { fitView(g, lay, canvas, dock, st); }
        else if (act === 'reset') { st.zoom = 1; st.tx = 0; st.ty = 0; OS.renderFilemap(); }
      });
    });
    // 侧栏按钮
    OS.$$('[data-fm-side]', dock).forEach(function (b) {
      b.addEventListener('click', function () {
        var act = b.dataset.fmSide;
        if (act === 'clear') { st.selected = null; OS.renderFilemap(); }
        else if (act === 'goto') { if (st.selected) jumpToNode(g, st.selected); }
      });
    });
    // 侧栏调用项点击：跳调用处并选中目标
    OS.$$('.fm-call[data-fm-node]', dock).forEach(function (b) {
      b.addEventListener('click', function () {
        var id = b.dataset.fmNode;
        OS.selectFilemapNode(id);
        if (b.dataset.fmFile && b.dataset.fmLine) jumpToFileLine(b.dataset.fmFile, +b.dataset.fmLine);
        else jumpToNode(g, id);
      });
    });

    // 顶部拖动条
    var rz = OS.$('#fm-resizer', dock);
    if (rz) {
      rz.addEventListener('mousedown', function (e) {
        e.preventDefault();
        var startY = e.clientY, startH = dock.getBoundingClientRect().height;
        var mc = OS.$('.main-col');
        var maxH = mc ? Math.max(200, Math.round((mc.getBoundingClientRect().height - 36) * 0.82)) : 700;
        rz.classList.add('is-dragging');
        document.body.style.userSelect = 'none';
        document.body.style.cursor = 'row-resize';
        function move(ev) { st.h = Math.round(Math.max(200, Math.min(maxH, startH + (startY - ev.clientY)))); dock.style.height = st.h + 'px'; }
        function up() {
          rz.classList.remove('is-dragging');
          document.body.style.userSelect = '';
          document.body.style.cursor = '';
          document.removeEventListener('mousemove', move);
          document.removeEventListener('mouseup', up);
          OS.renderFilemap();
        }
        document.addEventListener('mousemove', move);
        document.addEventListener('mouseup', up);
      });
      rz.addEventListener('dblclick', function () { st.h = 420; OS.renderFilemap(); });
    }
  }

  function findNode(g, raw) {
    var q = (raw || '').trim().toLowerCase();
    if (!q) return null;
    var ids = Object.keys(g.nodes);
    for (var i = 0; i < ids.length; i++) {
      var n = g.nodes[ids[i]];
      if (n.kind !== 'dir' && n.name.toLowerCase() === q) return ids[i];
    }
    for (var j = 0; j < ids.length; j++) {
      var m = g.nodes[ids[j]];
      if (m.kind !== 'dir' && m.name.toLowerCase().indexOf(q) >= 0) return ids[j];
    }
    return null;
  }

  function centerOn(g, lay, id) {
    var st = OS.filemapState, dock = OS.$('#filemap-dock');
    var canvas = OS.$('#fm-canvas', dock);
    var stage = OS.$('#fm-stage', dock);
    var p = lay.pos[id];
    if (!p || !canvas || !stage) return;
    var sw = stage.clientWidth, sh = stage.clientHeight;
    st.tx = Math.round(sw / 2 - (p.x + NODE_W / 2) * st.zoom);
    st.ty = Math.round(sh / 2 - (p.y + NODE_H / 2) * st.zoom);
    canvas.style.transform = 'translate(' + st.tx + 'px,' + st.ty + 'px) scale(' + st.zoom + ')';
  }

  function fitView(g, lay, canvas, dock, st) {
    var stage = OS.$('#fm-stage', dock);
    if (!stage || !canvas) return;
    var sw = stage.clientWidth, sh = stage.clientHeight;
    var z = Math.min(1, sw / lay.width, sh / lay.height);
    st.zoom = Math.max(0.35, Math.round(z * 100) / 100);
    st.tx = Math.round((sw - lay.width * st.zoom) / 2);
    st.ty = Math.round((sh - lay.height * st.zoom) / 2);
    canvas.style.transform = 'translate(' + st.tx + 'px,' + st.ty + 'px) scale(' + st.zoom + ')';
    var zEl = OS.$('#fm-zoom', dock); if (zEl) zEl.textContent = Math.round(st.zoom * 100) + '%';
  }

  // 跳到节点所在文件的对应行并高亮；若节点无行号（目录 / 文件）则打开该文件
  function jumpToFileLine(file, line) {
    if (!file) return;
    var st = OS.state;
    var open = st.tabs.some(function (t) { return t.id === 'file:' + file; });
    if (!open) {
      OS.openFile(file, { pin: true });
      setTimeout(function () { OS.filemapLineFile = file; if (OS.gotoLine) OS.gotoLine(file, line); if (OS.renderStatusbar) OS.renderStatusbar(); }, 0);
    } else {
      OS.filemapLineFile = file;
      if (OS.gotoLine) OS.gotoLine(file, line);
      if (OS.renderStatusbar) OS.renderStatusbar();
    }
  }

  function jumpToNode(g, id) {
    var n = g.nodes[id];
    if (!n) return;
    if (!n.file) return;
    if (n.line) jumpToFileLine(n.file, n.line);
    else OS.openFile(n.file, { pin: true });
  }

  OS.selectFilemapNode = function (id) {
    var st = OS.filemapState;
    st.selected = id;
    OS.renderFilemap();
  };

  OS.openFilemap = function () {
    var st = OS.filemapState;
    st.open = true;
    st.filter = '';
    st._focusedOnce = false;
    st.selected = null;
    // 首次打开适应窗口
    OS.renderFilemap();
    var dock = OS.$('#filemap-dock');
    if (dock && OS.filemapGraph && OS.filemapGraph._layout) fitView(OS.filemapGraph, OS.filemapGraph._layout, OS.$('#fm-canvas', dock), dock, st);
    if (OS.renderStatusbar) OS.renderStatusbar();
  };

  OS.closeFilemap = function () {
    OS.filemapState.open = false;
    OS.filemapState._focusedOnce = false;
    OS.renderFilemap();
    if (OS.renderStatusbar) OS.renderStatusbar();
  };

  OS.toggleFilemap = function (force) {
    var st = OS.filemapState;
    var next = typeof force === 'boolean' ? force : !st.open;
    if (next) return OS.openFilemap();
    return OS.closeFilemap();
  };

  OS.filemapSyncView = function () {};   // 地图不随编辑器滚动联动，保留接口兼容
})();
