// 侧栏面板：文件树 / 搜索 / 源代码管理 / 知识库 / 数据库
(function () {
  var OS = window.OS;

  // ===== 资源管理器 =====
  // 状态
  var treeCollapsed = {};   // path -> true 表示折叠
  var dirMarks = {};        // path -> 'source' | 'test' | 'resource' | 'none'（手动标记，优先级高于自动识别）
  var treeSelected = null;  // { type: 'dir'|'file', path }
  var treeInit = false;
  OS.treeOpen = {};         // 兼容旧引用（未使用）
  OS.collapseAllTree = function () {
    // 全部折叠：除根之外所有目录置为折叠
    treeCollapsed = {};
    OS.data.files.forEach(function (f) {
      var parts = f.path.split('/');
      for (var i = 1; i < parts.length; i++) treeCollapsed[parts.slice(0, i).join('/')] = true;
    });
    treeInit = true;
    OS.render();
  };

  // 树形列表层级规范（统一用于资源管理器 / 更改列表 / 大纲 / 分支树，详见 README「树形列表层级规范」）：
  // - 根节点 / 分组标题 depth 0；其子项 depth 1 起逐级 +1
  // - 缩进：padding-left = 2 + depth * 12（面板左边缘到首列 2px，每级 12px；只通过 padding 体现，不叠加 margin / 引导线）
  // - 列槽定宽：arrow 16px →（可选 check 14px）→ icon 16px → name，槽间距 3px；叶节点保留空箭头槽，保证同父级下文件夹与文件列对齐
  var TREE_DEPTH_STEP = 12;
  function treeIndent(depth) { return 2 + depth * TREE_DEPTH_STEP; }
  OS.treeIndent = treeIndent;

  // 文件夹图标规范（严格遵守）：全应用统一一种灰底圆角文件夹图标（OS.folderIcon），
  // 不设计「展开 / 收起」两种样式，展开或折叠只通过左侧箭头方向表示；.github 仅叠加 GitHub 徽标。
  // 根目录（order-service 等）同样使用该图标，不使用 folder-open / folder-closed 图标。
  // 颜色由 tokens.css 的 --folder-* 变量提供（亮/暗主题各自取值），此处只声明 class 映射
  var FOLDER_STYLE = {
    source:   { fill: 'var(--folder-source-fill)', stroke: 'var(--folder-source-stroke)' },
    test:     { fill: 'var(--folder-test-fill)', stroke: 'var(--folder-test-stroke)' },
    excluded: { fill: 'var(--folder-excluded-fill)', stroke: 'var(--folder-excluded-stroke)' },
    github:   { fill: 'var(--folder-fill)', stroke: 'var(--folder-stroke)' },
    hidden:   { fill: 'var(--folder-fill)', stroke: 'var(--folder-stroke)' },
    normal:   { fill: 'var(--folder-fill)', stroke: 'var(--folder-stroke)' }
  };
  OS.folderIcon = function (kind) {
    var st = FOLDER_STYLE[kind] || FOLDER_STYLE.normal;
    var badge = '';
    if (kind === 'github') {
      badge = '<span class="tree-fbadge">' + '<svg viewBox="0 0 1024 1024"><path d="' + window.OpenStarkIcons['github'] + '"/></svg>' + '</span>';
    }
    return '<span class="tree-folder">' +
      '<svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">' +
      '<path d="M1.5 4.2a1 1 0 0 1 1-1h3.1l1.2 1.2h6.7a1 1 0 0 1 1 1v6.3a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1Z" fill="' + st.fill + '" stroke="' + st.stroke + '" stroke-width="1.2" stroke-linejoin="round"/>' +
      '</svg>' + badge + '</span>';
  };

  // 目录类型：source / test / excluded / github 等
  function dirKind(path, name) {
    var p = path || '';
    if (dirMarks[p]) {
      var mk = dirMarks[p];
      return mk === 'resource' ? 'normal' : mk;
    }
    if (p === 'target' || p.indexOf('target/') === 0 || p === 'node_modules' || p.indexOf('node_modules/') === 0 || p === 'dist' || p === 'build' || p === '.openidea' || p === '.mvn' || p === 'data') return 'excluded';
    if (p === '.github' || p.indexOf('.github/') === 0) return 'github';
    // 测试源：src/test/java 及其下包，或顶层 test/tests 目录
    if (p === 'src/test/java' || p.indexOf('src/test/java/') === 0 || p === 'test' || p.indexOf('test/') === 0 || p === 'tests') return 'test';
    // 源码：src/main/java 及其下包，或顶层 src/main/java 这种源码根；普通目录（src、main、resources、docs、web 等）为 normal
    if (p === 'src/main/java' || p.indexOf('src/main/java/') === 0) return 'source';
    if (name && name.charAt(0) === '.') return 'hidden';
    return 'normal';
  }


  // ---- 文件/文件夹右键操作 ----
  function currentDirOfFile(path) { return path.indexOf('/') >= 0 ? path.slice(0, path.lastIndexOf('/')) : ''; }
  function applyRename(path, newName) {
    if (!newName || newName === path.split('/').pop()) return;
    // 演示：仅在树数据中更新显示名与路径
    var wasFile = !!OS.data.files.filter(function (f) { return f.path === path; })[0];
    if (wasFile) {
      var f = OS.data.files.filter(function (x) { return x.path === path; })[0];
      var dir = currentDirOfFile(path);
      var oldName = f.name;
      f.name = newName; f.path = dir ? dir + '/' + newName : newName;
      if (OS.data.code[oldName]) {
        var c = OS.data.code[oldName];
        OS.data.code[newName] = c; delete OS.data.code[oldName];
        OS.data.code[newName].path = f.path;
        Object.keys(OS.data.code).forEach(function (k) { if (k === newName) c.lines = c.lines; });
      }
      OS.toast('已重命名', oldName + ' → ' + newName, 'success');
    } else {
      OS.data.files.forEach(function (x) {
        if (x.path === path) x.path = newName;
        else if (x.path.indexOf(path + '/') === 0) x.path = newName + x.path.slice(path.length);
      });
      OS.toast('已重命名', path + ' → ' + newName, 'success');
    }
    OS.render();
  }
  function deletePath(path, isDir) {
    if (isDir) {
      OS.data.files = OS.data.files.filter(function (x) { return x.path !== path && x.path.indexOf(path + '/') !== 0; });
    } else {
      OS.data.files = OS.data.files.filter(function (x) { return x.path !== path; });
    }
    OS.toast(isDir ? '已删除文件夹' : '已删除文件', path, 'warn');
    OS.render();
  }
  function createEntry(dirPath, name, isDir) {
    var path = dirPath ? dirPath + '/' + name : name;
    if (isDir) OS.data.files.push({ path: path + '/.placeholder', name: '.placeholder', status: '' });
    else OS.data.files.push({ path: path, name: name, status: 'U' });
    OS.toast(isDir ? '已新建文件夹' : '已新建文件', path, 'success');
    OS.render();
  }
  function pasteInto(dirPath) {
    var cb = OS.clipboard;
    if (!cb) { OS.toast('粘贴', '剪贴板为空'); return; }
    var name = cb.name;
    var src = cb.path;
    var dst = dirPath ? dirPath + '/' + name : name;
    if (cb.op === 'cut') {
      OS.data.files.forEach(function (f) {
        if (f.path === src) { f.path = dst; f.name = name; }
        else if (f.path.indexOf(src + '/') === 0) f.path = dst + f.path.slice(src.length);
      });
    } else {
      OS.data.files.forEach(function (f) {
        if (f.path === src) OS.data.files.push(Object.assign({}, f, { path: dst, name: name }));
        else if (f.path.indexOf(src + '/') === 0) OS.data.files.push(Object.assign({}, f, { path: dst + f.path.slice(src.length) }));
      });
    }
    OS.clipboard = null;
    OS.toast('已粘贴', dst, 'success');
    OS.render();
  }
  function fileMenu(path, name, isDir, isRoot) {
    var items = [];
    if (!isRoot && isDir) {
      items.push({ label: '新建文件…', icon: 'file-plus', run: function () { OS.showInputDialog('新建文件', '', function (v) { createEntry(path, v, false); }, { label: '文件名', subject: '在 ' + path + ' 下新建文件', desc: '在 ' + path + ' 下新建文件，请输入文件名：' }); } });
      items.push({ label: '新建文件夹…', icon: 'folder-plus', run: function () { OS.showInputDialog('新建文件夹', '', function (v) { createEntry(path, v, true); }, { label: '文件夹名', desc: '在 ' + path + ' 下新建文件夹，请输入文件夹名：' }); } });
      if (OS.clipboard) items.push({ label: '粘贴', icon: 'copy', run: function () { pasteInto(path); } });
      items.push({ sep: true });
    }
    if (!isRoot && !isDir) {
      items.push({ label: '打开', run: function () { OS.openFile(name, { pin: true }); } });
    }
    if (!isRoot) {
      items.push({ label: '打开', icon: 'folder-open', children: OS.openMenuChildren(path, isDir) });
      if (!isDir) {
        var isPrev = /\.(md|html?|png|jpe?g|gif|svg|webp)$/i.test(name);
        if (isPrev) items.push({ label: '打开预览', icon: 'eye', run: function () { if (/\.md$/i.test(name)) OS.openPreview(name, { pin: true }); else if (/\.html?$/i.test(name)) OS.openTab({ id: 'htmlpreview:' + name, label: name + ' ⤢', kind: 'htmlpreview', payload: { path: path } }, { preview: false }); else OS.openFile(name, { pin: true }); } });
      }
      items.push({ sep: true });
      if (!isDir) {
        items.push({ label: '剪切', icon: 'minus', run: function () { OS.clipboard = { op: 'cut', path: path, name: name }; OS.toast('已剪切', path); } });
      }
      items.push({ label: '复制', icon: 'copy', run: function () { OS.clipboard = { op: 'copy', path: path, name: name }; OS.toast('已复制', path); } });
      items.push({ label: '复制路径', run: function () { OS.openCopyPathPopup(path, isDir); } });
      items.push({ sep: true });
      items.push({ label: '重命名…', icon: 'pencil', run: function () { OS.showInputDialog('重命名', name, function (v) { applyRename(path, v); }, { label: isDir ? '文件夹名' : '文件名', desc: '将 ' + name + ' 从其命名与用法修改为：' }); } });
      items.push({ label: '删除', icon: 'trash', run: function () { OS.confirm(isDir ? '删除文件夹' : '删除文件', '确定删除 <b>' + OS.esc(path) + '</b> 吗？' + (isDir ? '其下所有内容将一并删除。' : ''), function () { deletePath(path, isDir); }, '删除', true); } });
    }
    if (isRoot) {
      items.push({ label: '新建文件…', icon: 'file-plus', run: function () { OS.showInputDialog('新建文件', '', function (v) { createEntry('', v, false); }, { label: '文件名', desc: '在工作区根目录下新建文件，请输入文件名：' }); } });
      items.push({ label: '新建文件夹…', icon: 'folder-plus', run: function () { OS.showInputDialog('新建文件夹', '', function (v) { createEntry('', v, true); }, { label: '文件夹名', desc: '在工作区根目录下新建文件夹，请输入文件夹名：' }); } });
      if (OS.clipboard) items.push({ label: '粘贴', icon: 'copy', run: function () { pasteInto(''); } });
      items.push({ sep: true });
      items.push({ label: '打开', icon: 'folder-open', children: OS.openMenuChildren('', true) });
      items.push({ label: '复制路径', run: function () { OS.openCopyPathPopup('', true); } });

    }
    if (!isRoot && isDir) {
      items.push({ sep: true });
      var mk = dirMarks[path] || '';
      var markChildren = [
        { label: '源码根', run: function () { dirMarks[path] = 'source'; OS.toast('已标记为源码根', path, 'success'); OS.render(); } },
        { label: '测试根', run: function () { dirMarks[path] = 'test'; OS.toast('已标记为测试根', path, 'success'); OS.render(); } },
        { label: '资源根', run: function () { dirMarks[path] = 'normal'; OS.toast('已标记为资源根', path, 'success'); OS.render(); } },
        { sep: true },
        { label: '取消标记', run: function () { delete dirMarks[path]; OS.toast('已取消标记', path, 'info'); OS.render(); } }
      ];
      items.push({ label: '标记目录为', children: markChildren });
    }
    if (!isRoot && !isDir) {
      // Git 子菜单
      items.push({ sep: true });
      items.push({ label: 'Git', children: [
        { label: '查看历史', icon: 'git-branch', run: function () { OS.setStateScreen('git'); } },
        { label: '与 HEAD 比较', icon: 'file-diff', run: function () { OS.openTab({ id: 'view:git', label: 'Git 变更', kind: 'git', payload: { file: path } }, { preview: false }); } },
        { label: '暂存更改', icon: 'plus', run: function () { OS.toast('已暂存', path, 'success'); } },
        { label: '还原更改…', icon: 'rotate-ccw', run: function () { OS.confirm('还原更改', '确定丢弃 <b>' + OS.esc(path) + '</b> 的工作区修改吗？', function () { OS.toast('已还原', path, 'warn'); }, '还原', true); } },
        { label: 'Git Blame', icon: 'user', run: function () { OS.toast('Git Blame', path + '（演示）'); } }
      ] });
    }
    return items;
  }

  function loadTreeState() {
    // 初始化：默认展开源码/常规目录，折叠 excluded 目录；空文件夹链仅当展开时合并
    if (treeInit) return;
    treeInit = true;
    ['target', 'node_modules', 'dist', 'build', '.openidea', '.mvn', 'data', '.github'].forEach(function (k) { treeCollapsed[k] = true; });
  }

  function buildTree() {
    var root = { name: OS.data.workspace, path: '', children: {} };
    OS.data.files.forEach(function (f) {
      var parts = f.path.split('/');
      var cur = root;
      for (var i = 0; i < parts.length - 1; i++) {
        var p = parts[i];
        var key = (cur.path ? cur.path + '/' : '') + p;
        if (!cur.children[p]) cur.children[p] = { name: p, path: key, children: {}, dir: true };
        cur = cur.children[p];
      }
      cur.children[parts[parts.length - 1]] = { name: f.name, path: f.path, file: f };
    });
    return root;
  }

  // 合并单子目录链：把 n 沿唯一子目录向下合并，返回 { node, chain }；展开状态取链首：链首折叠则整体折叠
  function mergeChain(n) {
    var chain = [n];
    var cur = n;
    while (true) {
      var keys = Object.keys(cur.children).filter(function (k) { return cur.children[k].dir; });
      var total = Object.keys(cur.children);
      if (total.length === 1 && keys.length === 1) {
        var nxt = cur.children[keys[0]];
        // 不跨源码根合并（源码根单独成节点）
        if (/^src\/(main|test)\/(java|resources)$/.test(nxt.path)) break;
        cur = nxt;
        chain.push(cur);
      } else break;
    }
    return { node: cur, chain: chain };
  }

  function parentsExpand(filePath) {
    var parts = filePath.split('/');
    var cur = '';
    for (var i = 0; i < parts.length - 1; i++) {
      cur = cur ? cur + '/' + parts[i] : parts[i];
      delete treeCollapsed[cur];
    }
  }

  OS.locateInTree = function (filePath) {
    loadTreeState();
    parentsExpand(filePath);
    treeSelected = { type: 'file', path: filePath };
    OS.render();
    var body = OS.$('#side-body');
    if (!body) return;
    var name = filePath.split('/').pop();
    var target = null;
    OS.$$('[data-file]', body).forEach(function (b) { if (b.dataset.file === name) target = b; });
    if (target) {
      target.setAttribute('aria-current', 'true');
      target.scrollIntoView({ block: 'center' });
    }
    OS.toast('已定位', name);
  };

  OS.panels.files = {
    title: '资源管理器',
    headActions: '<button class="icon-btn" data-action="locate-file" title="定位当前文件" aria-label="定位当前文件">' + OS.icon('crosshair', 'ico-sm') + '</button>' +
      '<button class="icon-btn" data-action="collapse-folders" title="全部折叠" aria-label="全部折叠">' + OS.icon('list-collapse', 'ico-sm') + '</button>' +
      '<button class="icon-btn" data-action="refresh-tree" title="刷新" aria-label="刷新">' + OS.icon('refresh-cw', 'ico-sm') + '</button>',
    render: function (body) {
      loadTreeState();
      var tree = buildTree();

      function isPkgPath(p) {
        return p === 'src/main/java' || p === 'src/test/java' || p.indexOf('src/main/java/') === 0 || p.indexOf('src/test/java/') === 0;
      }

      // 空链合并：沿唯一子目录向下合并，直到遇到分叉、文件或达到最大深度
      // 规范：source root 以下的包路径（com.acme.order）与上面普通目录（src/main/java）各自合并；
      // 若某级目录本身是 source/test root 或普通目录，与其唯一子级包合并为点分隔（符合用户截图 java.com.acme.order）
      function mergeEmptyChain(n) {
        var chain = [n], cur = n;
        while (true) {
          var keys = Object.keys(cur.children);
          if (keys.length === 1 && cur.children[keys[0]].dir) {
            cur = cur.children[keys[0]];
            chain.push(cur);
          } else break;
        }
        return { node: cur, chain: chain };
      }

      // 渲染一个目录节点（含合并）
      function renderDir(n, depth, parentIsRoot) {
        // 第一层文件夹（工作区根行）已在 render 中固定渲染，所有目录节点均可折叠
        var open = !treeCollapsed[n.path];
        // 仅展开状态合并空链；折叠只显示自身
        var m = open ? mergeEmptyChain(n) : { node: n, chain: [n] };
        var merged = m.node, chain = m.chain;
        var topPath = chain[0].path;
        var deepPath = chain[chain.length - 1].path;
        var isJavaPkg = isPkgPath(topPath) || isPkgPath(deepPath);
        var label = chain.length > 1
          ? chain.map(function (x) { return x.name; }).join(isJavaPkg ? '.' : '/')
          : n.name;
        var kind = dirKind(topPath, chain[0].name);
        // 合并链中含源码/测试根时按根类型着色
        if (chain.some(function (x) { return x.path === 'src/main/java'; })) kind = 'source';
        if (chain.some(function (x) { return x.path === 'src/test/java'; })) kind = 'test';
        var sel = treeSelected && treeSelected.type === 'dir' && treeSelected.path === topPath;
        var kindClass = 'tree-dir-' + kind;
        var segs = chain.map(function (x, i) {
          var active = treeSelected && treeSelected.type === 'dir' && treeSelected.path === x.path;
          return '<span class="tree-chain-seg' + (active ? ' is-active' : '') + '" data-idx="' + i + '">' + OS.esc(x.name) + '</span>';
        }).join('<span class="tree-chain-dot">.</span>');
        var html = '<button class="tree-row tree-dir ' + kindClass + (open ? ' is-open' : '') + (sel ? ' is-selected' : '') + (chain.length > 1 ? ' is-merged' : '') + '" role="treeitem" aria-expanded="' + open + '" data-dir="' + OS.esc(topPath) + '" data-chain="' + OS.esc(chain.map(function (x) { return x.path; }).join('|')) + '" data-depth="' + depth + '" title="' + OS.esc(chain.map(function (x) { return x.name; }).join('/')) + '" style="padding-left:' + treeIndent(depth) + 'px">' +
          '<span class="tree-arrow' + (open ? ' is-open' : '') + '" data-arrow="1">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
          '<span class="tree-ico">' + OS.folderIcon(kind) + '</span>' +
          (chain.length > 1 ? '<span class="name tree-chain-name">' + segs + '</span>' : '<span class="name">' + OS.esc(label) + '</span>') +
          '</button>';
        if (open) {
          var keys = sortChildren(merged);
          keys.forEach(function (k) {
            var c = merged.children[k];
            html += c.dir ? renderDir(c, depth + 1, false) : renderFile(c, depth + 1);
          });
        }
        return html;
      }

      function sortChildren(node) {
        return Object.keys(node.children).sort(function (a, b) {
          var x = node.children[a], y = node.children[b];
          if (!!x.dir !== !!y.dir) return x.dir ? -1 : 1;
          return a.localeCompare(b, undefined, { numeric: true, sensitivity: 'base' });
        });
      }

      function renderFile(n, depth) {
        var f = n.file;
        var statusMap = { M: 'm-mark', A: 'm-add', U: 'm-untracked', D: 'm-del', I: 'm-ignored', '!': 'm-conflict' };
        var cls = statusMap[f.status] || '';
        var cur = OS.currentTab();
        var isCurrent = treeSelected && treeSelected.type === 'file' && treeSelected.path === f.path;
        if (!isCurrent && cur && cur.kind === 'editor' && cur.payload.name === f.name && !treeSelected) isCurrent = true;
        return '<button class="tree-row tree-file' + (isCurrent ? ' is-selected' : '') + '" role="treeitem" data-file="' + OS.esc(f.name) + '" data-path="' + OS.esc(f.path) + '" data-depth="' + depth + '" title="' + OS.esc(f.path) + '" style="padding-left:' + treeIndent(depth) + 'px">' +
          '<span class="tree-arrow is-leaf" aria-hidden="true">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
          '<span class="tree-ico">' + OS.fileIcon(f.name) + '</span>' +
          '<span class="name ' + cls + '">' + OS.esc(f.name) + '</span></button>';
      }

      var rendered = '';
      var rootKeys = sortChildren(tree);
      rootKeys.forEach(function (k) {
        var c = tree.children[k];
        rendered += c.dir ? renderDir(c, 1, true) : renderFile(c, 1);
      });

      var rootCollapsed = !!treeCollapsed['__root__'];
      var rootRow = '<div class="tree-row tree-root-row' + (rootCollapsed ? ' is-collapsed' : '') + '" role="treeitem" aria-expanded="' + (!rootCollapsed) + '" data-root="1" title="' + OS.esc(OS.data.workspacePath) + '">' +
        '<span class="tree-arrow' + (!rootCollapsed ? ' is-open' : '') + '" data-root-arrow="1">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
        '<span class="tree-ico">' + OS.folderIcon('normal') + '</span>' +
        '<span class="tree-root-name">' + OS.esc(OS.data.workspace) + '</span>' +
        '<span class="tree-root-path">' + OS.esc(OS.data.workspacePath) + '</span>' +
        '</div>';
      body.innerHTML =
        '<div class="tree" role="tree" aria-label="工作区文件">' + rootRow +
        (rootCollapsed ? '' : rendered) + '</div>';

      var rootEl = OS.$('.tree-root-row', body);
      if (rootEl) {
        var toggleRoot = function () {
          treeCollapsed['__root__'] = !treeCollapsed['__root__'];
          OS.render();
        };
        rootEl.addEventListener('click', function (e) {
          if (e.target.closest('[data-root-arrow]')) { toggleRoot(); }
        });
        rootEl.addEventListener('dblclick', function () { toggleRoot(); });
        rootEl.addEventListener('contextmenu', function (e) {
          e.preventDefault();
          OS.showMenu(e.clientX, e.clientY, fileMenu('', OS.data.workspace, true, true));
        });
      }

      var dirClickTimer = null;
      function toggleDir(chainStr, arrowOnly) {
        clearTimeout(dirClickTimer);
        var chain = (chainStr || '').split('|');
        var top = chain[0];
        treeCollapsed[top] = !treeCollapsed[top];
        // 展开/收起不选中任何目录或分段
        if (treeSelected && treeSelected.type === 'dir' && chain.indexOf(treeSelected.path) >= 0) {
          treeSelected = null;
        }
        OS.render();
      }
      function markSelected() {
        OS.$$('.tree-row', body).forEach(function (r) { r.classList.remove('is-selected'); });
        var selEl = null;
        if (treeSelected) {
          if (treeSelected.type === 'dir') {
            OS.$$('[data-dir]', body).forEach(function (r) {
              var ch = (r.dataset.chain || '').split('|');
              if (ch.indexOf(treeSelected.path) >= 0) selEl = r;
            });
          } else {
            selEl = body.querySelector('.tree-row[data-path="' + CSS.escape(treeSelected.path) + '"]');
          }
        }
        if (selEl) selEl.classList.add('is-selected');
      }

      OS.$$('[data-dir]', body).forEach(function (b) {
        b.addEventListener('mousedown', function (e) {
          if (e.button !== 2) return;
          var chain = b.dataset.chain.split('|');
          var sub = e.target.closest('.tree-chain-seg');
          var idx = chain.length > 1 ? (sub && sub.dataset.idx !== undefined ? +sub.dataset.idx : chain.length - 1) : 0;
          treeSelected = { type: 'dir', path: chain[idx] };
          markSelected();
          if (chain.length > 1) { OS.$$('.tree-chain-seg', body).forEach(function (s2) { s2.classList.remove('is-active'); }); if (sub) sub.classList.add('is-active'); }
        });
        b.addEventListener('click', function (e) {
          var chainStr = b.dataset.chain;
          var chain = chainStr.split('|');
          var merged = chain.length > 1;
          if (e.target.closest('[data-arrow]')) { toggleDir(chainStr, true); return; }
          if (merged) {
            // 双击的第二次 click 不触发选中，避免展开时误选中
            if (e.detail > 1) { clearTimeout(dirClickTimer); return; }
            var sub = e.target.closest('.tree-chain-seg');
            var idx = sub && sub.dataset.idx !== undefined ? +sub.dataset.idx : chain.length - 1;
            clearTimeout(dirClickTimer);
            dirClickTimer = setTimeout(function () {
              treeSelected = { type: 'dir', path: chain[idx] };
              OS.$$('.tree-row', body).forEach(function (r) { r.classList.remove('is-selected'); });
              OS.$$('.tree-chain-seg', body).forEach(function (s2) { s2.classList.remove('is-active'); });
              OS.$$('.tree-chain-seg', b).forEach(function (s2) { s2.classList.toggle('is-active', +s2.dataset.idx === idx); });
              markSelected();
            }, 220);
            return;
          }
          treeSelected = { type: 'dir', path: b.dataset.dir };
          markSelected();
        });
        b.addEventListener('dblclick', function (e) {
          if (e.target.closest('[data-arrow]')) return;
          clearTimeout(dirClickTimer);
          toggleDir(b.dataset.chain, false);
        });
        b.addEventListener('contextmenu', function (e) {
          e.preventDefault();
          var chain = b.dataset.chain.split('|');
          var targetPath;
          if (chain.length > 1) {
            var sub = e.target.closest('.tree-chain-seg');
            var idx = sub && sub.dataset.idx !== undefined ? +sub.dataset.idx : chain.length - 1;
            targetPath = chain[idx];
            treeSelected = { type: 'dir', path: targetPath };
            markSelected();
            OS.$$('.tree-chain-seg', body).forEach(function (s2) { s2.classList.remove('is-active'); });
          } else {
            targetPath = b.dataset.dir;
            treeSelected = { type: 'dir', path: targetPath };
            markSelected();
          }
          var nm = targetPath.split('/').pop();
          OS.showMenu(e.clientX, e.clientY, fileMenu(targetPath, nm, true, false));
        });
      });

      OS.$$('[data-file]', body).forEach(function (b) {
        b.addEventListener('mousedown', function (e) {
          if (e.button !== 2) return;
          treeSelected = { type: 'file', path: b.dataset.path };
          markSelected();
        });
        b.addEventListener('click', function () {
          treeSelected = { type: 'file', path: b.dataset.path };
          markSelected();
          OS.openFile(b.dataset.file);
        });
        b.addEventListener('dblclick', function () { OS.openFile(b.dataset.file, { pin: true }); });
        b.addEventListener('contextmenu', function (e) {
          e.preventDefault();
          treeSelected = { type: 'file', path: b.dataset.path };
          markSelected();
          var name = b.dataset.file;
          OS.showMenu(e.clientX, e.clientY, fileMenu(b.dataset.path, name, false, false));
        });
      });
    }
  };

  // 目录右键菜单：直接针对合并链最深层目录操作（不再弹出选择菜单）
  function showDirMenu(x, y, chainDirs) {
    var target = chainDirs[chainDirs.length - 1];
    var name = target.split('/').pop();
    OS.showMenu(x, y, [
      { title: name },
      { label: '新建文件…', icon: 'file-plus', run: function () { OS.toast('新建文件', '在 ' + target + ' 中新建（演示）'); } },
      { label: '新建文件夹…', icon: 'folder-plus', run: function () { OS.toast('新建文件夹', '在 ' + target + ' 中新建（演示）'); } },
      { sep: true },
      { label: '重命名…', icon: 'pencil', run: function () { OS.toast('重命名', target + '（演示）'); } },
      { label: '删除', icon: 'trash', run: function () { OS.confirm('删除文件夹', '确定删除 <b>' + OS.esc(target) + '</b> 吗？', function () { OS.toast('已删除', target + '（演示）', 'warn'); }, '删除', true); } },
      { sep: true },
      { label: '在资源管理器中显示', run: function () { OS.toast('已定位', target); } }
    ]);
  }

  // ===== 大纲 =====
  OS.outlineFilter = '';
  OS.outlineSort = 'order'; // order | alpha
  OS.outlineCurrentLine = 0;
  OS.outlineCollapseByFile = {};   // file -> { line: collapsedBool }
  OS.outlineLayoutFile = '';
  OS.outlineKindFilter = '';
  var OUTLINE_KIND_ICON = {
    class: 'braces', interface: 'braces', enum: 'tag', record: 'braces', annotation: 'asterisk',
    constructor: 'code', method: 'code', field: 'text-wrap', constant: 'tag',
    heading: 'file-text', tag: 'tag', key: 'file-text', text: 'text-wrap'
  };
  var OUTLINE_KIND_COLOR = {
    class: '#3b82f6', interface: '#0e7490', enum: '#b45309', record: '#3b82f6', annotation: '#7c3aed',
    constructor: '#0f766e', method: '#2563eb', field: '#64748b', constant: '#b45309',
    heading: '#7c3aed', tag: '#ea580c', key: '#0891b2', text: '#64748b'
  };
  var OUTLINE_KIND_LABEL = {
    class: '类', interface: '接口', enum: '枚举', record: '记录', annotation: '注解',
    constructor: '构造', method: '方法', field: '字段', constant: '常量',
    heading: '标题', tag: '标签', key: '键', text: '文本'
  };

  function buildOutlineTree(nodes) {
    var roots = [], stack = [];
    nodes.forEach(function (n) {
      var node = Object.assign({}, n, { children: [] });
      while (stack.length && stack[stack.length - 1].level >= node.level && node.kind !== 'method' && node.kind !== 'constructor' && node.kind !== 'field' && node.kind !== 'constant') stack.pop();
      if (node.kind === 'method' || node.kind === 'constructor' || node.kind === 'field' || node.kind === 'constant') {
        var owner = stack.length ? stack[stack.length - 1] : null;
        if (owner) { owner.children.push(node); node._parentNode = owner; return; }
      } else if (node.kind === 'heading') {
        while (stack.length && stack[stack.length - 1].level >= node.level) stack.pop();
      }
      if (stack.length && stack[stack.length - 1].level < node.level) {
        stack[stack.length - 1].children.push(node);
        node._parentNode = stack[stack.length - 1];
      } else roots.push(node);
      stack.push(node);
    });
    return roots;
  }
  function outlineQuery(q) {
    // 支持前缀过滤：# 方法 . 字段 @ 标题/注解 > 标签
    var prefix = '', term = q || '';
    var m = term.match(/^([#.@>])(.*)$/);
    if (m) { prefix = m[1]; term = m[2]; }
    return { prefix: prefix, term: term.toLowerCase() };
  }
  function outlineKindMatch(n, prefix) {
    if (!prefix) return true;
    if (prefix === '#') return n.kind === 'method' || n.kind === 'constructor';
    if (prefix === '.') return n.kind === 'field' || n.kind === 'constant';
    if (prefix === '@') return n.kind === 'heading' || n.kind === 'annotation';
    if (prefix === '>') return n.kind === 'tag';
    return true;
  }
  function outlineFilterNodes(nodes, query) {
    var res = [];
    nodes.forEach(function (n) {
      var matched = outlineKindMatch(n, query.prefix) && (!query.term || n.name.toLowerCase().indexOf(query.term) >= 0 || (n.detail || '').toLowerCase().indexOf(query.term) >= 0);
      var kids = n.children ? outlineFilterNodes(n.children, query) : [];
      if (matched || kids.length) res.push(Object.assign({}, n, { children: kids, _matched: matched }));
    });
    return res;
  }

  OS.panels.outline = {
    title: '大纲',
    render: function (body) {
      var tab = OS.currentTab();
      var name = tab && tab.kind === 'editor' ? tab.payload.name : null;
      if (!name) {
        body.innerHTML = '<div class="empty-state">' + OS.icon('list-tree', 'ico') + '<strong>没有打开的文件</strong><p>打开文件后这里显示类 / 方法 / 标题等符号。</p></div>';
        return;
      }
      var data = OS.data.code[name];
      var lang = data ? data.lang : 'Text';
      if (OS.outlineLayoutFile !== name) {
        OS.outlineLayoutFile = name;
        OS.outlineSort = 'order';
        OS.outlineFilter = '';
        OS.outlineCurrentLine = 0;
      }
      if (OS.state.scenario.editor === 'lsp-missing') {
        body.innerHTML = '<div class="empty-state">' + OS.icon('triangle-alert', 'ico') + '<strong>无法解析符号</strong><p>未找到语言服务器，大纲需要 LSP 支持；可在状态栏查看语言服务器状态。</p></div>';
        return;
      }
      var all = OS.outlineFor(name);
      if (!all.length) {
        var msg = lang === 'Text' ? '当前语言不支持符号大纲。' : '当前文件未解析出大纲。';
        body.innerHTML = '<div class="outline-search"><input class="input" id="outline-q" placeholder="筛选符号" autocomplete="off"></div>' +
          '<div class="empty-state">' + OS.icon('list-tree', 'ico') + '<strong>没有符号</strong><p>' + msg + '</p></div>';
        return;
      }
      var tree = buildOutlineTree(all);
      // 按文件持久化折叠状态
      var collapseMap = OS.outlineCollapseByFile[name] || (OS.outlineCollapseByFile[name] = {});
      function initCollapse(nodes) {
        nodes.forEach(function (n) {
          if (collapseMap[n.line] === undefined) collapseMap[n.line] = false; // 默认展开
          n._collapsed = !!collapseMap[n.line];
          if (n.children) initCollapse(n.children);
        });
      }
      initCollapse(tree);
      // 排序（只在根层排序，子层保持原顺序）
      var sortMode = OS.outlineSort;
      var viewTree = tree;
      if (sortMode === 'name') {
        viewTree = tree.slice().sort(function (a, b) { return a.name.localeCompare(b.name, undefined, { numeric: true }); }).map(function (n) { return n; });
      }
      var q = OS.outlineFilter || '';
      var query = outlineQuery(q);
      var filtered = q ? outlineFilterNodes(viewTree, query) : viewTree;
      function countNodes(nodes) { var c = 0; nodes.forEach(function (n) { c += 1 + (n.children ? countNodes(n.children) : 0); }); return c; }
      var total = countNodes(tree), shown = countNodes(filtered);

      var rowsHtml = [];
      function renderNodes(nodes, depth, out) {
        nodes.forEach(function (n) {
          var hasKids = n.children && n.children.length;
          var collapsed = n._collapsed && hasKids && !q;
          var line = n.line;
          var isCur = OS.outlineCurrentLine === line;
          var kindLabel = OUTLINE_KIND_LABEL[n.kind] || n.kind;
          out.push('<button class="outline-item' + (isCur ? ' is-current' : '') + (n._matched ? ' is-match' : '') + '" data-outline-line="' + line + '" data-outline-kind="' + n.kind + '" data-outline-depth="' + depth + '" style="padding-left:' + OS.treeIndent(depth) + 'px" title="' + OS.esc(kindLabel + ' · ' + n.name + (n.detail ? ' · ' + n.detail : '') + ' · 行 ' + line) + '">' +
            (hasKids ? '<span class="o-toggle' + (collapsed ? '' : ' is-open') + '" data-outline-toggle="1" aria-label="展开或折叠">' + OS.icon('chevron-right', 'ico-sm') + '</span>' : '<span class="o-toggle-spacer"></span>') +
            '<span class="o-kind" style="color:' + (OUTLINE_KIND_COLOR[n.kind] || '#64748b') + '">' + OS.icon(OUTLINE_KIND_ICON[n.kind] || 'code', 'ico-sm') + '</span>' +
            '<span class="o-name">' + OS.esc(n.name) + '</span>' +
            (n.detail ? '<span class="o-detail">' + OS.esc(n.detail) + '</span>' : '') +
            '<span class="o-line">' + line + '</span></button>');
          if (hasKids && !collapsed) renderNodes(n.children, depth + 1, out);
        });
      }
      renderNodes(filtered, 0, rowsHtml);
      var kindChip = q && query.prefix ? '<span class="outline-kind-active">' + ({'#': '方法', '.': '字段', '@': '标题', '>': '标签'}[query.prefix]) + '</span>' : '';

      body.innerHTML = '<div class="outline-search">' +
        '<input class="input" id="outline-q" placeholder="筛选符号（#方法 .字段 @标题 >标签）" value="' + OS.esc(OS.outlineFilter || '') + '" autocomplete="off"></div>' +
        '<div class="outline-head">' +
        '<span class="outline-file" title="' + OS.esc(name) + '">' + OS.esc(name) + '</span>' +
        '<span class="outline-lang">' + OS.esc(lang) + '</span>' +
        '<span class="grow"></span>' + kindChip +
        '<span class="outline-count" title="可见 / 总符号数">' + shown + ' / ' + total + '</span>' +
        '<button class="icon-btn" data-outline-act="locate" title="定位当前符号" aria-label="定位当前符号">' + OS.icon('crosshair', 'ico-sm') + '</button>' +
        '<button class="icon-btn" data-outline-act="collapse-all" title="全部折叠" aria-label="全部折叠">' + OS.icon('list-collapse', 'ico-sm') + '</button>' +
        '<button class="icon-btn" data-outline-act="expand-all" title="全部展开" aria-label="全部展开">' + OS.icon('list-tree', 'ico-sm') + '</button>' +
        '<button class="icon-btn" data-outline-act="sort" title="' + (sortMode === 'name' ? '按原文顺序' : '按名称排序') + '" aria-label="排序" aria-pressed="' + (sortMode === 'name') + '">' + OS.icon(sortMode === 'name' ? 'sort-ascending' : 'sort-descending', 'ico-sm') + '</button>' +
        '</div>' +
        '<div class="outline" id="outline-list">' + (rowsHtml.length ? rowsHtml.join('') : '<div class="empty-state" style="padding:16px 8px">没有匹配的符号</div>') + '</div>';

      var input = body.querySelector('#outline-q');
      function updateFilterList() {
        OS.outlineFilter = input.value;
        var query2 = outlineQuery(OS.outlineFilter);
        var filtered2 = OS.outlineFilter ? outlineFilterNodes(viewTree, query2) : viewTree;
        var shown2 = countNodes(filtered2);
        // 只更新列表与计数，不重建输入框（避免失焦/抖动）
        var listEl = body.querySelector('#outline-list');
        var rows2 = [];
        var qFlag = !!OS.outlineFilter;
        (function renderFiltered(nodes, depth) {
          nodes.forEach(function (n) {
            var hasKids = n.children && n.children.length;
            var collapsed = n._collapsed && hasKids && !qFlag;
            var line = n.line;
            var isCur = OS.outlineCurrentLine === line;
            rows2.push('<button class="outline-item' + (isCur ? ' is-current' : '') + (n._matched ? ' is-match' : '') + '" data-outline-line="' + line + '" data-outline-kind="' + n.kind + '" data-outline-depth="' + depth + '" style="padding-left:' + OS.treeIndent(depth) + 'px" title="' + OS.esc((OUTLINE_KIND_LABEL[n.kind] || n.kind) + ' · ' + n.name + (n.detail ? ' · ' + n.detail : '') + ' · 行 ' + line) + '">' +
              (hasKids ? '<span class="o-toggle' + (collapsed ? '' : ' is-open') + '" data-outline-toggle="1">' + OS.icon('chevron-right', 'ico-sm') + '</span>' : '<span class="o-toggle-spacer"></span>') +
              '<span class="o-kind" style="color:' + (OUTLINE_KIND_COLOR[n.kind] || '#64748b') + '">' + OS.icon(OUTLINE_KIND_ICON[n.kind] || 'code', 'ico-sm') + '</span>' +
              '<span class="o-name">' + OS.esc(n.name) + '</span>' +
              (n.detail ? '<span class="o-detail">' + OS.esc(n.detail) + '</span>' : '') +
              '<span class="o-line">' + line + '</span></button>');
            if (hasKids && !collapsed) renderFiltered(n.children, depth + 1);
          });
        })(filtered2, 0);
        listEl.innerHTML = rows2.length ? rows2.join('') : '<div class="empty-state" style="padding:16px 8px">没有匹配的符号</div>';
        var cnt = body.querySelector('.outline-count'); if (cnt) cnt.textContent = shown2 + ' / ' + total;
        // 重新绑定列表点击
        bindOutlineList(listEl, filtered2);
      }
      var flatNodes = [];
      function collectFlat(nodes) { nodes.forEach(function (n) { flatNodes.push(n); if (n.children) collectFlat(n.children); }); }
      collectFlat(tree);
      function bindOutlineList(listEl, _tree) {
        OS.$$('.outline-item', listEl).forEach(function (b) {
          b.addEventListener('click', function (e) {
            if (e.target.closest('[data-outline-toggle]')) {
              var node = flatNodes.find(function (n) { return n.line === +b.dataset.outlineLine; });
              if (node) {
                var now = !(!!collapseMap[node.line]);
                collapseMap[node.line] = now;
                node._collapsed = now;
                // 更新箭头与子项由重新渲染处理
                updateFilterList();
              }
              return;
            }
            OS.gotoLine(name, +b.dataset.outlineLine);
          });
          b.addEventListener('contextmenu', function (e) {
            e.preventDefault();
            OS.showMenu(e.clientX, e.clientY, [
              { label: '在编辑器中定位', icon: 'crosshair', run: function () { OS.gotoLine(name, +b.dataset.outlineLine); } },
              { label: '复制名称', icon: 'copy', run: function () { OS.copyText(b.querySelector('.o-name').textContent); } }
            ]);
          });
        });
      }
      input.addEventListener('input', updateFilterList);
      input.addEventListener('keydown', function (e) {
        if (e.key === 'Escape') { input.value = ''; OS.outlineFilter = ''; updateFilterList(); return; }
        if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
          e.preventDefault();
          var items = OS.$$('.outline-item', body);
          if (!items.length) return;
          var curIdx = items.findIndex(function (x) { return x.classList.contains('is-focused'); });
          var nextIdx = e.key === 'ArrowDown' ? Math.min(items.length - 1, curIdx + 1) : Math.max(0, curIdx - 1);
          items.forEach(function (x, i) { x.classList.toggle('is-focused', i === nextIdx); });
          items[nextIdx].scrollIntoView({ block: 'nearest' });
        }
        if (e.key === 'Enter') {
          var focused = body.querySelector('.outline-item.is-focused') || body.querySelector('.outline-item');
          if (focused) OS.gotoLine(name, +focused.dataset.outlineLine);
        }
      });
      // 初始绑定列表
      var listEl0 = body.querySelector('#outline-list');
      if (listEl0) bindOutlineList(listEl0, tree);
      // 头部动作
      OS.$$('[data-outline-act]', body).forEach(function (b) {
        b.addEventListener('click', function () {
          var act = b.dataset.outlineAct;
          if (act === 'collapse-all') { flatNodes.forEach(function (n) { collapseMap[n.line] = true; n._collapsed = true; }); updateFilterList(); }
          else if (act === 'expand-all') { flatNodes.forEach(function (n) { collapseMap[n.line] = false; n._collapsed = false; }); updateFilterList(); }
          else if (act === 'sort') { OS.outlineSort = OS.outlineSort === 'name' ? 'order' : 'name'; OS.render(); }
          else if (act === 'locate') { var row = body.querySelector('.outline-item.is-current'); if (row) row.scrollIntoView({ block: 'center' }); }
        });
      });
      var curEl = body.querySelector('.outline-item.is-current');
      if (curEl) curEl.scrollIntoView({ block: 'nearest' });
    }
  };

  // ===== 搜索 =====
  OS.lastSearch = OS.lastSearch || 'timeout';
  OS.searchState = {
    case: false, word: false, regex: false, include: '', exclude: '',
    listMode: false, collapsed: {}, replace: '', replaceOpen: false, preserveCase: false,
    history: [], sort: 'path', activeHit: -1, useCache: true
  };
  OS.searchCache = { key: '', result: null };
  OS.searchCorpus = null;

  // 统一可搜索语料：工作区文件列表 + 所有代码行（按文件、行号去重）
  OS.buildSearchCorpus = function () {
    var corpus = [];
    var seen = {};
    function add(file, dir, line, text) {
      var k = file + ':' + line;
      if (seen[k]) { // 已存在则更新文本（以代码数据为准）
        for (var i = 0; i < corpus.length; i++) { if (corpus[i].file === file && corpus[i].line === line) { corpus[i].text = text; break; } }
        return;
      }
      seen[k] = true;
      corpus.push({ file: file, dir: dir, line: line, text: text });
    }
    // 代码数据优先；仅对不在 code 里的文件使用 searchHits，避免同一文件行号/文本不一致
    Object.keys(OS.data.code).forEach(function (fname) {
      var d = OS.data.code[fname];
      if (!d || !d.lines) return;
      var dir = d.path.indexOf('/') >= 0 ? d.path.slice(0, d.path.lastIndexOf('/')) : '';
      d.lines.forEach(function (line, i) { add(fname, dir, i + 1, line); });
    });
    OS.data.searchHits.forEach(function (h) { if (!OS.data.code[h.file]) add(h.file, h.dir || '', h.line, h.text); });
    OS.searchCorpus = corpus;
    return corpus;
  };
  OS.searchGlobRegex = function (glob) {
    return new RegExp('^' + glob.replace(/[.+^${}()|[\]\\]/g, '\\$&').replace(/\*\*/g, '.*').replace(/\*/g, '[^/]*').replace(/\?/g, '.') + '$');
  };
  OS.searchPathAllowed = function (file, dir, include, exclude) {
    var full = dir ? dir + '/' + file : file;
    var inc = (include || '').trim(), exc = (exclude || '').trim();
    if (inc) {
      var okInc = inc.split(',').map(function (x) { return x.trim(); }).filter(Boolean).some(function (g) {
        var re = OS.searchGlobRegex(g);
        return re.test(file) || re.test(dir) || re.test(full) || (g.indexOf('/') < 0 && re.test(file));
      });
      if (!okInc) return false;
    }
    if (exc) {
      var hitExc = exc.split(',').map(function (x) { return x.trim(); }).filter(Boolean).some(function (g) {
        var re = OS.searchGlobRegex(g);
        return re.test(file) || re.test(dir) || re.test(full);
      });
      if (hitExc) return false;
    }
    return true;
  };
  // 返回 {re, invalid}
  OS.searchBuildRegex = function (q, ss) {
    var flags = ss.case ? 'g' : 'gi';
    var src = ss.regex ? q : q.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    if (ss.word) src = '(?<![\\w$])' + src + '(?![\\w$])';
    try { return { re: new RegExp(src, flags), invalid: false }; }
    catch (e) {
      // 正则语法错误时按普通文本搜索，并标记 invalid
      return { re: new RegExp(q.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), flags), invalid: !!ss.regex };
    }
  };
  OS.searchMatchText = function (text, q, ss) {
    if (!q) return { count: 0, html: OS.esc(text) };
    var b = OS.searchBuildRegex(q, ss);
    var re = new RegExp(b.re.source, b.re.flags);
    var count = 0;
    var html = OS.esc(text).replace(re, function (m) { count++; return '<span class="hit">' + m + '</span>'; });
    return { count: count, html: html, invalid: b.invalid };
  };
  // 命中上下文窗口：命中在长行右侧时以命中为中心截取
  OS.searchClipContext = function (text, firstIndex, q, ss) {
    var maxLen = 64;
    if (text.length <= maxLen) return null;
    if (firstIndex <= maxLen - 24) return null;
    var start = Math.max(0, firstIndex - 18);
    var end = Math.min(text.length, start + maxLen);
    return (start > 0 ? '…' : '') + text.slice(start, end) + (end < text.length ? '…' : '');
  };

  // 根据大小写选项生成替换文本
  function searchReplaceValue(matchText, replacement, preserveCase) {
    if (!preserveCase) return replacement;
    if (matchText === matchText.toUpperCase() && matchText !== matchText.toLowerCase()) return replacement.toUpperCase();
    if (matchText === matchText.toLowerCase()) return replacement.toLowerCase();
    if (matchText.charAt(0) === matchText.charAt(0).toUpperCase()) return replacement.charAt(0).toUpperCase() + replacement.slice(1);
    return replacement;
  }
  // 在 OS.data.code / searchHits 的文本中执行一次 or 全部替换
  OS.searchApplyReplace = function (q, replacement, ss, single) {
    var reInfo = OS.searchBuildRegex(q, ss);
    var countDone = 0, singleLeft = single ? 1 : Infinity;
    var seen = {};
    function applySmart(text, line, file) {
      if (singleLeft <= 0) return text;
      if (single && !(file === single.file && line === single.line)) return text;
      var re = new RegExp(reInfo.re.source, reInfo.re.flags);
      var key = file + ':' + line;
      return text.replace(re, function (m) {
        if (singleLeft <= 0) return m;
        singleLeft--;
        if (!seen[key]) { seen[key] = true; countDone++; }
        return searchReplaceValue(m, replacement, ss.preserveCase);
      });
    }
    if (single) {
      var singleIsCode = !!OS.data.code[single.file];
      if (singleIsCode) {
        var d = OS.data.code[single.file];
        if (d && d.lines && single.line >= 1 && single.line <= d.lines.length) d.lines[single.line - 1] = applySmart(d.lines[single.line - 1], single.line, single.file);
      } else {
        OS.data.searchHits.forEach(function (h) { if (h.file === single.file && h.line === single.line) h.text = applySmart(h.text, single.line, single.file); });
      }
    } else {
      Object.keys(OS.data.code).forEach(function (fname) {
        var d = OS.data.code[fname];
        if (!d || !d.lines) return;
        d.lines = d.lines.map(function (line, i) { return applySmart(line, i + 1, fname); });
      });
      OS.data.searchHits.forEach(function (h) { if (!OS.data.code[h.file]) h.text = applySmart(h.text, h.line, h.file); });
    }
    OS.searchCache = { key: '', result: null };
    OS.searchCorpus = null;
    return { count: countDone, file: single && single.file, line: single && single.line };
  };
  OS.searchSingleReplace = function (file, line, q, ss) {
    var res = OS.searchApplyReplace(q, ss.replace, ss, { file: file, line: line });
    if (res.count > 0) {
      OS.toast('已替换', file + ':' + line, 'success');
      // 如果该文件打开着，重渲染编辑器内容
      OS.render();
      OS.runSideSearch(q);
    }
  };
  OS.panels.search = {
    title: '搜索',
    render: function (body) {
      var ss = OS.searchState;
      var sc = OS.state.scenario.search;
      var incVal = ss.include, excVal = ss.exclude;
      var histHtml = '';
      if (ss.history.length) {
        histHtml = '<datalist id="ss-history">' + ss.history.map(function (h) { return '<option value="' + OS.esc(h) + '"></option>'; }).join('') + '</datalist>';
      }
      body.innerHTML =
        '<div class="side-search">' +
        histHtml +
        '<div class="ss-input-wrap">' + OS.icon('search', 'ico-sm ss-ico') +
        '<input class="ss-input" id="side-search-q" list="ss-history" placeholder="搜索工作区…" value="' + OS.esc(OS.lastSearch) + '" autocomplete="off">' +
        '<button class="ss-toggle" data-ss-toggle="case" title="区分大小写" aria-label="区分大小写" aria-pressed="' + ss.case + '">Aa</button>' +
        '<button class="ss-toggle" data-ss-toggle="word" title="全词匹配" aria-label="全词匹配" aria-pressed="' + ss.word + '">ab</button>' +
        '<button class="ss-toggle" data-ss-toggle="regex" title="正则表达式" aria-label="正则表达式" aria-pressed="' + ss.regex + '">.*</button>' +
        '</div>' +
        (ss.replaceOpen
          ? '<div class="ss-replace-row"><input class="ss-input ss-replace-input" id="ss-replace" placeholder="替换为…" value="' + OS.esc(ss.replace) + '" autocomplete="off">' +
            '<button class="ss-toggle" data-ss-toggle="preserveCase" title="保留大小写" aria-label="保留大小写" aria-pressed="' + ss.preserveCase + '">Aa↔</button>' +
            '<button class="ss-mini-btn" id="ss-replace-all-btn">全部替换</button></div>'
          : '') +
        '<div class="ss-filters-row"><button class="ss-mini-btn" id="ss-toggle-replace" aria-pressed="' + ss.replaceOpen + '">' + OS.icon('replace', 'ico-sm') + '替换</button></div>' +
        '<div class="ss-include-row"><input class="ss-mini" id="ss-include" placeholder="包含路径/文件（如 *.java, src/**）" value="' + OS.esc(incVal) + '" autocomplete="off">' +
        '<input class="ss-mini" id="ss-exclude" placeholder="排除（如 target/**, *.log）" value="' + OS.esc(excVal) + '" autocomplete="off"></div>' +
        '<div class="ss-results-head" id="ss-results-head"></div>' +
        '<div class="ss-msg" id="ss-msg"></div>' +
        '</div>' +
        '<div id="side-search-results"></div>';
      var input = body.querySelector('#side-search-q');
      var include = body.querySelector('#ss-include');
      var exclude = body.querySelector('#ss-exclude');
      var replaceInput = body.querySelector('#ss-replace');
      function applySearch(saveHist) {
        OS.lastSearch = input.value;
        ss.include = include.value; ss.exclude = exclude.value;
        if (saveHist || input.value.trim()) {
          var q = input.value.trim();
          if (q && ss.history.indexOf(q) < 0) { ss.history.unshift(q); ss.history = ss.history.slice(0, 8); }
        }
        ss.activeHit = -1;
        OS.runSideSearch(input.value);
      }
      input.addEventListener('input', function () { applySearch(false); });
      input.addEventListener('keydown', function (e) {
        if (e.key === 'Enter') { e.preventDefault(); applySearch(true); }
        if (e.key === 'Escape') { input.value = ''; applySearch(false); }
        if (e.key === 'ArrowDown') {
          e.preventDefault();
          var rows = OS.$$('#side-search-results .ss-hit-row');
          if (!rows.length) return;
          ss.activeHit = Math.min(rows.length - 1, ss.activeHit + 1);
          rows.forEach(function (r, i) { r.classList.toggle('is-active', i === ss.activeHit); });
          rows[ss.activeHit].scrollIntoView({ block: 'nearest' });
        }
        if (e.key === 'ArrowUp') {
          e.preventDefault();
          var rows2 = OS.$$('#side-search-results .ss-hit-row');
          if (!rows2.length) return;
          ss.activeHit = Math.max(0, ss.activeHit - 1);
          rows2.forEach(function (r, i) { r.classList.toggle('is-active', i === ss.activeHit); });
          rows2[ss.activeHit].scrollIntoView({ block: 'nearest' });
        }
      });
      include.addEventListener('change', function () { applySearch(true); });
      exclude.addEventListener('change', function () { applySearch(true); });
      if (replaceInput) replaceInput.addEventListener('input', function () { ss.replace = replaceInput.value; });
      body.querySelectorAll('[data-ss-toggle]').forEach(function (b) {
        b.addEventListener('click', function () {
          var k = b.dataset.ssToggle;
          ss[k] = !ss[k];
          b.setAttribute('aria-pressed', ss[k]);
          if (k === 'preserveCase') return;
          ss.activeHit = -1;
          OS.runSideSearch(input.value);
        });
      });
      var repBtn = body.querySelector('#ss-toggle-replace');
      if (repBtn) repBtn.addEventListener('click', function () {
        ss.replaceOpen = !ss.replaceOpen; OS.render();
      });
      var repAll = body.querySelector('#ss-replace-all-btn');
      if (repAll) repAll.addEventListener('click', function () {
        var rows = OS.$$('#side-search-results .ss-hit-row');
        if (!rows.length) { OS.toast('替换', '没有可替换的结果', 'info'); return; }
        var repText = ss.replace || '';
        if (!repText && !ss.replaceOpen) { OS.toast('替换', '请输入替换内容', 'info'); return; }
        OS.confirm('全部替换', '将把 “' + OS.esc(input.value) + '” 替换为 “' + OS.esc(repText) + '”，共 ' + rows.length + ' 处。此操作不可撤销。', function () {
          var done = OS.searchApplyReplace(input.value, repText, ss, null);
          OS.toast('已全部替换', done.count + ' 处', 'success');
          OS.render();
          OS.runSideSearch(input.value);
        }, '全部替换');
      });
      OS.runSideSearch(OS.lastSearch || 'timeout');
    }
  };

  OS.runSideSearch = function (q) {
    var host = OS.$('#side-search-results');
    var head = OS.$('#ss-results-head');
    var msg = OS.$('#ss-msg');
    if (!host) return;
    var sc = OS.state.scenario.search;
    var ss = OS.searchState;
    if (msg) msg.textContent = '';
    if (sc === 'loading') {
      if (head) head.innerHTML = '<span class="ss-count">搜索中…</span><span class="grow"></span><button class="ss-mini-btn" id="side-search-cancel">取消</button>';
      host.innerHTML = '<div class="empty-state"><span class="spinner" style="display:inline-block;margin-bottom:8px"></span><strong>正在搜索 ' + OS.esc(q) + '…</strong><p>后台线程执行，可取消 · 已扫描 12 个文件</p><button class="btn btn-sm" id="side-search-cancel2">取消</button></div>';
      var c = host.querySelector('#side-search-cancel2');
      if (c) c.addEventListener('click', function () { OS.state.scenario.search = 'normal'; OS.render(); });
      var c2 = head && head.querySelector('#side-search-cancel');
      if (c2) c2.addEventListener('click', function () { OS.state.scenario.search = 'normal'; OS.render(); });
      return;
    }
    if (sc === 'error') {
      if (head) head.innerHTML = '<span class="ss-count ss-error">搜索失败</span>';
      host.innerHTML = '<div class="empty-state">' + OS.icon('triangle-alert', 'ico') + '<strong>搜索失败</strong><p>无法读取工作区目录（权限不足）</p><button class="btn btn-sm" id="side-search-retry">重试</button></div>';
      var r = host.querySelector('#side-search-retry');
      if (r) r.addEventListener('click', function () { OS.state.scenario.search = 'normal'; OS.render(); });
      return;
    }
    if (!q.trim()) {
      if (head) head.innerHTML = '';
      host.innerHTML = '<div class="empty-state">' + OS.icon('search', 'ico') + '<strong>输入关键词开始搜索</strong><p>支持区分大小写、全词匹配、正则表达式与包含/排除范围。</p></div>';
      return;
    }
    // 构建/使用语料与缓存
    if (!OS.searchCorpus) OS.buildSearchCorpus();
    var key = [q, ss.case, ss.word, ss.regex, ss.include, ss.exclude].join('\u0001');
    var cached = ss.useCache && OS.searchCache.key === key ? OS.searchCache.result : null;
    var hits, invalidRegex = false, filteredCount = 0;
    if (cached) {
      hits = cached.hits; invalidRegex = cached.invalidRegex; filteredCount = cached.filteredCount;
    } else {
      hits = [];
      filteredCount = 0;
      if (sc !== 'empty') {
        var regexInfo = OS.searchBuildRegex(q, ss);
        invalidRegex = regexInfo.invalid;
        var re = regexInfo.re;
        OS.searchCorpus.forEach(function (h) {
          if (!OS.searchPathAllowed(h.file, h.dir || '', ss.include, ss.exclude)) { filteredCount++; return; }
          var flags = re.flags;
          var r2 = new RegExp(re.source, flags);
          var count = 0;
          var html = OS.esc(h.text).replace(r2, function (m) { count++; return '<span class="hit">' + m + '</span>'; });
          if (count > 0) {
            var firstIdx = h.text.search(new RegExp(re.source, flags.replace('g', '')));
            var ctx = OS.searchClipContext(h.text, firstIdx, q, ss);
            var ctxHtml = html;
            if (ctx) {
              // 重新以窗口文本生成高亮
              var wRe = new RegExp(re.source, flags);
              var wCount = 0;
              var winHtml = OS.esc(ctx).replace(wRe, function (m) { wCount++; return '<span class="hit">' + m + '</span>'; });
              hits.push({ file: h.file, dir: h.dir, line: h.line, text: h.text, _html: winHtml, _count: wCount, _clipped: true });
              return;
            }
            hits.push({ file: h.file, dir: h.dir, line: h.line, text: h.text, _html: html, _count: count });
          }
        });
      }
      if (ss.sort === 'count') {
        var fc = {};
        hits.forEach(function (h) { fc[h.file] = (fc[h.file] || 0) + h._count; });
        hits.sort(function (a, b) { return (fc[b.file] - fc[a.file]) || a.file.localeCompare(b.file) || (a.line - b.line); });
      } else {
        hits.sort(function (a, b) { return a.file.localeCompare(b.file) || (a.line - b.line); });
      }
      OS.searchCache = { key: key, result: { hits: hits, invalidRegex: invalidRegex, filteredCount: filteredCount } };
    }
    if (msg) {
      if (invalidRegex) msg.innerHTML = '<span class="ss-msg-warn">' + OS.icon('triangle-alert', 'ico-sm') + '正则无效，已按普通文本搜索</span>';
      else if (!hits.length && filteredCount) msg.innerHTML = '<span class="ss-msg-warn">' + OS.icon('filter', 'ico-sm') + '命中被包含/排除规则过滤（' + filteredCount + ' 个文件被过滤）</span>';
    }
    if (!hits.length) {
      if (head) head.innerHTML = '<span class="ss-count">0 个结果</span>';
      host.innerHTML = '<div class="empty-state">' + OS.icon('search', 'ico') + '<strong>无搜索结果</strong><p>没有找到与「' + OS.esc(q) + '」匹配的内容。</p></div>';
      return;
    }
    var groups = {}, groupOrder = [];
    hits.forEach(function (h) { if (!groups[h.file]) { groups[h.file] = []; groupOrder.push(h.file); } groups[h.file].push(h); });
    var totalHits = hits.reduce(function (sum, h) { return sum + h._count; }, 0);
    var fileCount = groupOrder.length;
    if (head) {
      head.innerHTML = '<span class="ss-count"><b>' + totalHits + '</b> 个结果 · <b>' + fileCount + '</b> 个文件</span>' +
        '<span class="grow"></span>' +
        '<button class="ss-mini-btn" data-ss-sort title="按命中数排序" aria-pressed="' + (ss.sort === 'count') + '">' + OS.icon('sort-descending', 'ico-sm') + '</button>' +
        '<button class="ss-mini-btn" data-ss-list title="切换列表视图" aria-pressed="' + !!ss.listMode + '">' + (ss.listMode ? '按文件' : '列表') + '</button>' +
        '<button class="ss-mini-btn" data-ss-collapse-all title="折叠全部">' + OS.icon('list-collapse', 'ico-sm') + '</button>';
    }
    var sortBtn = head && head.querySelector('[data-ss-sort]');
    if (sortBtn) sortBtn.addEventListener('click', function () { ss.sort = ss.sort === 'count' ? 'path' : 'count'; OS.searchCache.key = ''; OS.runSideSearch(q); });
    var listBtn = head && head.querySelector('[data-ss-list]');
    if (listBtn) listBtn.addEventListener('click', function () { ss.listMode = !ss.listMode; OS.runSideSearch(q); });
    var camb = head && head.querySelector('[data-ss-collapse-all]');
    if (camb) camb.addEventListener('click', function () {
      var allCollapsed = groupOrder.every(function (f) { return ss.collapsed[f]; });
      groupOrder.forEach(function (f) { ss.collapsed[f] = !allCollapsed; });
      OS.runSideSearch(q);
    });
    // 点击命中：固定标签打开并跳转到行
    function openHit(file, line) {
      var existing = OS.state.tabs.filter(function (t) { return t.kind === 'editor' && t.payload && t.payload.name === file; })[0];
      if (existing) { existing.preview = false; OS.selectTab(existing.id); }
      else OS.openFile(file, { pin: true });
      setTimeout(function () { OS.gotoLine(file, line); }, 0);
    }
    // 搜索结果沿用统一树形层级规范：分组头 depth 0（padding-left = OS.treeIndent(0)），
    // 固定列槽 箭头 16 → 图标 16 → 文件名；命中行 depth 1（OS.treeIndent(1)），保留空箭头+空图标槽使行号与文件名左对齐。
    if (ss.listMode) {
      host.innerHTML = '<div class="ss-flat">' + hits.map(function (h, i) {
        return '<button class="ss-hit-row ss-flat-row" data-ss-hit="' + i + '" data-file="' + OS.esc(h.file) + '" data-line="' + h.line + '" title="' + OS.esc(h.file + ':' + h.line) + '" style="padding-left:' + OS.treeIndent(0) + 'px">' +
          '<span class="ss-hit-file">' + OS.esc(h.file) + '</span>' +
          '<span class="ss-hit-line">:' + h.line + '</span>' +
          '<span class="ss-hit-code">' + h._html + '</span>' +
          (ss.replaceOpen ? '<span class="ss-hit-replace" data-ss-hit-replace="' + i + '" title="替换此处的 ' + OS.esc(q) + '">' + OS.icon('replace', 'ico-sm') + '</span>' : '') +
          '</button>';
      }).join('') + '</div>';
    } else {
      host.innerHTML = groupOrder.map(function (f) {
        var grp = groups[f];
        var collapsed = !!ss.collapsed[f];
        var rows = collapsed ? '' : grp.map(function (h) {
          return '<button class="ss-hit-row" data-file="' + OS.esc(f) + '" data-line="' + h.line + '" title="' + OS.esc(f + ':' + h.line) + '" style="padding-left:' + OS.treeIndent(1) + 'px">' +
            '<span class="ss-chev is-leaf" aria-hidden="true">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
            '<span class="ss-ico" aria-hidden="true"></span>' +
            '<span class="ss-hit-line">' + h.line + '</span><span class="ss-hit-code">' + h._html + '</span>' +
            (ss.replaceOpen ? '<span class="ss-hit-replace" data-file="' + OS.esc(f) + '" data-line="' + h.line + '" title="替换此处的 ' + OS.esc(q) + '">' + OS.icon('replace', 'ico-sm') + '</span>' : '') +
            '</button>';
        }).join('');
        return '<div class="ss-group">' +
          '<button class="ss-group-head" data-ss-group="' + OS.esc(f) + '" aria-expanded="' + (!collapsed) + '" title="' + OS.esc(f) + '" style="padding-left:' + OS.treeIndent(0) + 'px">' +
          '<span class="ss-chev' + (collapsed ? '' : ' is-open') + '">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
          '<span class="ss-ico">' + OS.fileIcon(f) + '</span>' +
          '<span class="ss-group-name">' + OS.esc(f) + '</span>' +
          '<span class="ss-group-dir">' + OS.esc(grp[0].dir || '') + '</span>' +
          '<span class="ss-group-count">' + grp.length + '</span></button>' + rows + '</div>';
      }).join('');
    }
    OS.$$('.ss-group-head', host).forEach(function (b) {
      b.addEventListener('click', function () {
        var f = b.dataset.ssGroup;
        ss.collapsed[f] = !ss.collapsed[f];
        OS.runSideSearch(q);
      });
      b.addEventListener('dblclick', function (e) { e.stopPropagation(); openHit(b.dataset.ssGroup, 1); });
      b.addEventListener('contextmenu', function (e) {
        e.preventDefault();
        var f = b.dataset.ssGroup;
        OS.showMenu(e.clientX, e.clientY, [
          { label: '打开文件', icon: 'file-text', run: function () { openHit(f, 1); } },
          { label: '复制路径', icon: 'copy', run: function () { OS.copyText(f); } },
          { label: '仅搜索此目录', icon: 'folder-open', run: function () { var d = f.indexOf('/') >= 0 ? f.slice(0, f.lastIndexOf('/')) + '/**' : f; ss.include = d; OS.render(); } },
          { label: '排除此文件', icon: 'ban', run: function () { ss.exclude = (ss.exclude ? ss.exclude + ', ' : '') + f; OS.render(); } }
        ]);
      });
    });
    OS.$$('.ss-hit-replace', host).forEach(function (btn) {
      btn.addEventListener('click', function (e) {
        e.stopPropagation();
        var file = btn.dataset.file, line = +btn.dataset.line;
        if (!file && btn.dataset.ssHitReplace !== undefined) { var h = hits[+btn.dataset.ssHitReplace]; if (h) { file = h.file; line = h.line; } }
        if (!file) return;
        OS.searchSingleReplace(file, line, q, ss);
      });
    });
    OS.$$('.ss-hit-row', host).forEach(function (b, i) {
      b.addEventListener('click', function () { openHit(b.dataset.file, +b.dataset.line); });
      b.addEventListener('contextmenu', function (e) {
        e.preventDefault();
        openHit(b.dataset.file, +b.dataset.line);
      });
      b.addEventListener('mouseenter', function () { ss.activeHit = i; OS.$$('.ss-hit-row', host).forEach(function (r, j) { r.classList.toggle('is-active', j === i); }); });
    });
    // 恢复活动项（键盘/点击）
    if (ss.activeHit >= 0) {
      var rows3 = OS.$$('.ss-hit-row', host);
      if (rows3[ss.activeHit]) { rows3[ss.activeHit].classList.add('is-active'); rows3[ss.activeHit].scrollIntoView({ block: 'nearest' }); }
    }
  };

  // ===== 源代码管理 =====
  OS.gitState = OS.gitState || { checked: {}, commitMsg: '', commitMenuOpen: false, stashOpen: true, branchFilter: '' };
  OS.gitState.checked = OS.gitState.checked || {};
  OS.gitState.collapsedSec = OS.gitState.collapsedSec || {};
  OS.gitState.collapsedFolders = OS.gitState.collapsedFolders || {};
  if (OS.gitState.selected === undefined) OS.gitState.selected = null;
  if (OS.gitState.selectedFolder === undefined) OS.gitState.selectedFolder = null;

  var GIT_CONFLICT_FILE = 'src/main/java/com/acme/order/OrderService.java';
  function gitIsChecked(file) { return OS.gitState.checked[file] !== false; }
  function gitCheckedCount() {
    return OS.data.git.changes.filter(function (c) { return gitIsChecked(c.file); }).length;
  }
  // Git 文件状态色规范（全应用唯一来源，详见 README「颜色规范」）：
  // M 已修改 / A 新增 → 绿；U 未跟踪 → 红；D 删除 → 灰；! 冲突 → 红加粗；忽略/排除目录 → 黄。
  OS.gitStatusCls = function (status) {
    if (status === 'M') return 'm-mark';
    if (status === 'A') return 'm-add';
    if (status === 'D') return 'm-del';
    if (status === '!') return 'm-conflict';
    if (status === 'I' || status === '!ignored') return 'm-ignored';
    return 'm-untracked';
  };
  OS.syncGitStatuses = function () {
    var map = {};
    OS.data.git.changes.forEach(function (c) { map[c.file] = c.status; });
    OS.data.files.forEach(function (f) { f.status = map[f.path] || ''; });
  };
  OS.syncGitStatuses();

  // 变更列表在侧栏与主区文件导航中的统一顺序：本地更改（已跟踪）在前，未跟踪的文件在后
  OS.gitOrderedChanges = function () {
    var g = OS.data.git;
    var conflictFile = OS.state.scenario.git === 'conflict' ? GIT_CONFLICT_FILE : '';
    var tracked = g.changes.filter(function (c) { return c.status !== 'U' && c.file !== conflictFile; });
    var untracked = g.changes.filter(function (c) { return c.status === 'U' && c.file !== conflictFile; });
    return tracked.concat(untracked);
  };

  function gitDiscardChanges(list, title) {
    if (!list.length) return;
    var g = OS.data.git;
    var allUntracked = list.every(function (c) { return c.status === 'U'; });
    var msg = list.length === 1
      ? (allUntracked ? '将删除未跟踪文件 <b>' + OS.esc(list[0].file) + '</b>，此操作不可恢复。' : '将丢弃 <b>' + OS.esc(list[0].file) + '</b> 的工作区修改，此操作不可恢复。')
      : '将' + (allUntracked ? '删除 ' : '丢弃 ') + list.length + ' 个文件的' + (allUntracked ? '' : '工作区') + '更改，此操作不可恢复。';
    OS.confirm(title || '放弃更改', msg, function () {
      var remove = {};
      list.forEach(function (c) {
        remove[c.file] = true;
        delete OS.gitState.checked[c.file];
        if (g.diffs) delete g.diffs[c.file];
      });
      g.changes = g.changes.filter(function (c) { return !remove[c.file]; });
      OS.syncGitStatuses();
      OS.render();
      OS.toast(list.length > 1 ? (allUntracked ? '已删除 ' + list.length + ' 个未跟踪文件' : '已放弃 ' + list.length + ' 个文件的更改') : (allUntracked ? '已删除未跟踪文件' : '已放弃更改'), list.length === 1 ? list[0].file : '', 'warn');
    }, allUntracked ? '删除' : (title || '放弃更改'), true);
  }

  function gitOpenDiff(file) {
    OS.gitState.selected = file;
    OS.gitState.selectedFolder = null;
    if (OS.gitView) OS.gitView.currentFile = file;
    OS.openTab({ id: 'view:git', label: 'Git 变更', kind: 'git', payload: { file: file } }, { preview: false });
  }
  OS.gitOpenDiff = gitOpenDiff;

  function gitFileMenu(c) {
    var checked = gitIsChecked(c.file);
    return [
      { label: '查看差异', icon: 'file-diff', run: function () { gitOpenDiff(c.file); } },
      { label: '打开文件', icon: 'file-text', run: function () { OS.openFile(c.name, { pin: true }); } },
      { label: '在资源管理器中显示', icon: 'folder-open', run: function () { OS.state.side = 'files'; OS.state.sideCollapsed = false; OS.render(); OS.locateInTree(c.file); } },
      { label: '复制路径 / 引用…', icon: 'copy', run: function () { OS.openCopyPathPopup(c.file, false); } },
      { sep: true },
      { label: checked ? '从提交中排除' : '包含到提交中', icon: checked ? 'minus' : 'check', run: function () { OS.gitState.checked[c.file] = !checked; OS.renderSidebarOnly(); OS.renderGitFootState(); } },
      { label: '放弃更改…', icon: 'rotate-ccw', run: function () { gitDiscardChanges([c]); } },
      { sep: true },
      { label: 'Git', children: [
        { label: '查看历史', icon: 'git-branch', run: function () { OS.openTab({ id: 'view:git', label: 'Git 变更', kind: 'git', payload: { view: 'log' } }, { preview: false }); } },
        { label: '与 HEAD 比较', icon: 'file-diff', run: function () { gitOpenDiff(c.file); } },
        { label: 'Git Blame', icon: 'user', run: function () { OS.toast('Git Blame', c.file + '（演示）', 'info'); } },
        { label: '复制文件路径', icon: 'copy', run: function () { OS.copyText(c.file); } }
      ] }
    ];
  }

  function gitFolderFiles(dir, list) {
    return list.filter(function (c) { return c.file.indexOf(dir + '/') === 0; });
  }
  function gitFolderMenu(dir, list, showCheck) {
    var files = gitFolderFiles(dir, list);
    var checked = files.filter(function (c) { return gitIsChecked(c.file); }).length;
    var allChecked = files.length > 0 && checked === files.length;
    return [
      { label: '包含此文件夹的改动到提交', icon: 'check', disabled: !showCheck || allChecked, run: function () { files.forEach(function (c) { OS.gitState.checked[c.file] = true; }); OS.renderSidebarOnly(); } },
      { label: '从此文件夹的提交中排除', icon: 'minus', disabled: !showCheck || checked === 0, run: function () { files.forEach(function (c) { OS.gitState.checked[c.file] = false; }); OS.renderSidebarOnly(); } },
      { sep: true },
      { label: '放弃此文件夹的更改…', icon: 'rotate-ccw', run: function () { gitDiscardChanges(files); } },
      { label: '复制路径 / 引用…', icon: 'copy', run: function () { OS.openCopyPathPopup(dir, true); } },
      { label: '在资源管理器中显示', icon: 'folder-open', run: function () { OS.state.side = 'files'; OS.state.sideCollapsed = false; OS.render(); if (files[0]) OS.locateInTree(files[0].file); } }
    ];
  }

  function gitBuildChangeTree(list) {
    var root = { name: '', path: '', children: {}, files: [] };
    list.forEach(function (c) {
      var dir = c.file.indexOf('/') >= 0 ? c.file.slice(0, c.file.lastIndexOf('/')) : '';
      var cur = root, acc = '';
      if (dir) {
        dir.split('/').forEach(function (seg) {
          acc = acc ? acc + '/' + seg : seg;
          if (!cur.children[seg]) cur.children[seg] = { name: seg, path: acc, children: {}, files: [] };
          cur = cur.children[seg];
        });
      }
      cur.files.push(c);
    });
    return root;
  }
  function gitTreeCount(node) {
    var n = node.files.length;
    Object.keys(node.children).forEach(function (k) { n += gitTreeCount(node.children[k]); });
    return n;
  }
  function gitMergeChain(node) {
    var chain = [node], cur = node;
    while (!cur.files.length && Object.keys(cur.children).length === 1) {
      cur = cur.children[Object.keys(cur.children)[0]];
      chain.push(cur);
    }
    return { leaf: cur, chain: chain };
  }
  function gitSortName(a, b) { return a.localeCompare(b, undefined, { numeric: true, sensitivity: 'base' }); }

  // 更改列表遵循统一树形层级规范（见文件顶部 treeIndent 说明与 README「树形列表层级规范」），缩进统一调用 OS.treeIndent(depth)。
  function gcIndent(depth) { return OS.treeIndent(depth); }
  function gitFileCountText(n) { return n + ' 个文件'; }
  function gitNodeFiles(node) {
    var out = node.files.slice();
    Object.keys(node.children).forEach(function (k) { out = out.concat(gitNodeFiles(node.children[k])); });
    return out;
  }
  function gitCheckState(files) {
    var checked = files.filter(function (c) { return gitIsChecked(c.file); }).length;
    if (!files.length || checked === 0) return 'false';
    return checked === files.length ? 'true' : 'mixed';
  }
  function gitCheckboxHtml(state, attrs, ariaLabel) {
    return '<button type="button" class="gc-check" role="checkbox" aria-checked="' + state + '" ' + attrs + ' aria-label="' + OS.esc(ariaLabel) + '"><span class="gc-check-mark">' + OS.icon('check', 'ico-sm') + '</span></button>';
  }

  function gitChangeFileRow(c, depth, showCheck) {
    var cls = c.conflict ? 'm-conflict' : OS.gitStatusCls(c.status);
    var checked = gitIsChecked(c.file);
    var sel = OS.gitState.selected === c.file;
    var checkHtml = showCheck
      ? gitCheckboxHtml(checked ? 'true' : 'false', 'data-gc-check="' + OS.esc(c.file) + '"', (checked ? '从提交中排除 ' : '包含到提交中 ') + c.name)
      : '<span class="gc-check-slot"></span>';
    return '<div class="gc-row gc-file' + (sel ? ' is-selected' : '') + '" role="treeitem" data-gc-file="' + OS.esc(c.file) + '"' + (c.conflict ? ' data-gc-conflict="1"' : '') + ' title="' + OS.esc(c.file) + '" style="padding-left:' + gcIndent(depth) + 'px">' +
      '<span class="gc-chev is-leaf" aria-hidden="true">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
      checkHtml +
      '<span class="gc-ico">' + OS.fileIcon(c.name) + '</span>' +
      '<span class="gc-name ' + cls + '">' + OS.esc(c.name) + '</span>' +
      '<button type="button" class="gc-act" data-gc-discard="' + OS.esc(c.file) + '" title="放弃更改" aria-label="放弃更改">' + OS.icon('rotate-ccw', 'ico-sm') + '</button>' +
      '</div>';
  }

  function gitChangeTreeHtml(list, showCheck, keyPrefix) {
    keyPrefix = keyPrefix || '';
    var root = gitBuildChangeTree(list);
    var out = '';
    function renderNode(node, depth) {
      var m = gitMergeChain(node);
      var leaf = m.leaf, chain = m.chain;
      var topPath = chain[0].path;
      var fkey = keyPrefix + topPath;
      var collapsed = !!OS.gitState.collapsedFolders[fkey];
      var label = chain.map(function (x) { return x.name; }).join('/');
      var allFiles = gitNodeFiles(leaf);
      var checkHtml = showCheck
        ? gitCheckboxHtml(gitCheckState(allFiles), 'data-gc-folder-check="' + OS.esc(fkey) + '"', '包含或排除文件夹 ' + label)
        : '<span class="gc-check-slot"></span>';
      var selF = OS.gitState.selectedFolder === fkey;
      out += '<div class="gc-row gc-folder' + (selF ? ' is-selected' : '') + (collapsed ? ' is-collapsed' : '') + '" role="treeitem" aria-expanded="' + (!collapsed) + '" data-gc-folder="' + OS.esc(fkey) + '" data-gc-toppath="' + OS.esc(topPath) + '" data-gc-dir="' + OS.esc(leaf.path) + '" data-gc-chain="' + OS.esc(chain.map(function (x) { return x.path; }).join('|')) + '" title="' + OS.esc(label) + '" style="padding-left:' + gcIndent(depth) + 'px">' +
        '<span class="gc-chev' + (collapsed ? '' : ' is-open') + '" data-gc-arrow="1">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
        checkHtml +
        '<span class="gc-folder-ico">' + OS.folderIcon('normal') + '</span>' +
        '<span class="gc-folder-name">' + OS.esc(label) + '</span>' +
        '<span class="gc-folder-count">' + gitFileCountText(allFiles.length) + '</span>' +
        '</div>';
      if (collapsed) return;
      var keys = Object.keys(leaf.children).sort(gitSortName);
      keys.forEach(function (k) { renderNode(leaf.children[k], depth + 1); });
      leaf.files.slice().sort(function (a, b) { return gitSortName(a.name, b.name); }).forEach(function (c) {
        out += gitChangeFileRow(c, depth + 1, showCheck);
      });
    }
    Object.keys(root.children).sort(gitSortName).forEach(function (k) { renderNode(root.children[k], 1); });
    root.files.slice().sort(function (a, b) { return gitSortName(a.name, b.name); }).forEach(function (c) { out += gitChangeFileRow(c, 1, showCheck); });
    return out;
  }

  function gitSecHead(key, o) {
    var collapsed = !!OS.gitState.collapsedSec[key];
    var checkHtml = o.checkable
      ? gitCheckboxHtml(gitCheckState(o.files || []), 'data-gc-sec-check="' + key + '"', '全选或取消全选 ' + o.title)
      : '<span class="gc-check-slot"></span>';
    return '<div class="gc-sec-head' + (o.static ? ' is-static' : '') + '" role="treeitem" aria-expanded="' + (!collapsed) + '" data-gc-sec="' + key + '" style="padding-left:' + OS.treeIndent(0) + 'px">' +
      '<span class="gc-sec-chev' + (o.static ? ' is-placeholder' : (collapsed ? '' : ' is-open')) + '">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
      checkHtml +
      '<span class="gc-sec-title' + (o.danger ? ' is-danger' : '') + '">' + OS.esc(o.title) + '</span>' +
      (o.countText ? '<span class="gc-sec-count">' + OS.esc(o.countText) + '</span>' : '') +
      '<span class="grow"></span>' +
      (o.extra ? '<span class="gc-sec-actions">' + o.extra + '</span>' : '') +
      '</div>';
  }

  OS.panels.git = {
    title: '源代码管理',
    render: function (body) {
      var st = OS.state;
      var sc = st.scenario.git;
      var g = OS.data.git;
      var html = '<div class="git-side-head">' +
        '<button class="branch-chip" id="git-branch-btn">' + OS.icon('git-branch', 'ico-sm') + '<span>' + OS.esc(g.branch) + '</span>' +
        OS.icon('chevron-down', 'ico-sm') + '</button>' +
        '</div>';
      // IDEA 风格工具栏：展开/折叠全部、刷新、全部包含/排除、储藏更改、更多操作
      if (sc !== 'loading') {
        var anyExpanded = !OS.gitState.collapsedSec.tracked || !OS.gitState.collapsedSec.untracked || !OS.gitState.collapsedSec.stash;
        var allChecked = g.changes.length > 0 && g.changes.every(function (c) { return gitIsChecked(c.file); });
        html += '<div class="git-toolbar-side" role="toolbar" aria-label="Git 操作">' +
          '<button class="icon-btn" data-gtool="toggle-expand" title="' + (anyExpanded ? '折叠全部' : '展开全部') + '" aria-label="' + (anyExpanded ? '折叠全部' : '展开全部') + '">' + OS.icon(anyExpanded ? 'list-collapse' : 'list-tree', 'ico-sm') + '</button>' +
          '<button class="icon-btn" data-gtool="refresh" title="刷新 Git 状态" aria-label="刷新 Git 状态">' + OS.icon('refresh-cw', 'ico-sm') + '</button>' +
          '<button class="icon-btn" data-gtool="check-all" title="' + (allChecked ? '全部从提交中排除' : '全部包含到提交') + '" aria-label="全选或取消全选" aria-pressed="' + allChecked + '">' + OS.icon(allChecked ? 'circle-check' : 'check', 'ico-sm') + '</button>' +
          '<button class="icon-btn" data-gtool="stash" title="储藏更改" aria-label="储藏更改"' + (sc === 'conflict' || !g.changes.length ? ' disabled' : '') + '>' + OS.icon('file-archive', 'ico-sm') + '</button>' +
          '<span class="grow"></span>' +
          '<button class="icon-btn" data-gtool="more" title="更多 Git 操作" aria-label="更多 Git 操作">' + OS.icon('ellipsis', 'ico-sm') + '</button>' +
          '</div>';
      }
      var canCheck = sc !== 'conflict';
      var conflictFile = sc === 'conflict' ? GIT_CONFLICT_FILE : '';
      var conflictList = sc === 'conflict' ? [{ file: GIT_CONFLICT_FILE, name: 'OrderService.java', status: '!', conflict: true }] : [];
      var trackedList = g.changes.filter(function (c) { return c.status !== 'U' && c.file !== conflictFile; });
      var untrackedList = g.changes.filter(function (c) { return c.status === 'U' && c.file !== conflictFile; });

      if (sc === 'loading') {
        html += '<div class="empty-state"><span class="spinner" style="display:inline-block;margin-bottom:8px"></span><strong>正在刷新 Git 状态…</strong></div>';
      } else if (sc === 'empty') {
        html += '<div class="empty-state">' + OS.icon('circle-check', 'ico') + '<strong>工作区干净</strong><p>没有待提交的更改。</p></div>';
      } else if (!conflictList.length && !trackedList.length && !untrackedList.length) {
        html += '<div class="empty-state">' + OS.icon('circle-check', 'ico') + '<strong>工作区干净</strong><p>没有待提交的更改。</p></div>';
      } else {
        if (conflictList.length) {
          html += gitSecHead('conflict', { title: '冲突', countText: gitFileCountText(conflictList.length), danger: true });
          if (!OS.gitState.collapsedSec.conflict) {
            html += '<div class="gc-tree" role="tree" aria-label="冲突文件" data-gc-list="conflict">' + gitChangeTreeHtml(conflictList, false, 'conflict:') + '</div>';
          }
        }
        if (trackedList.length) {
          html += gitSecHead('tracked', {
            title: '本地更改', countText: gitFileCountText(trackedList.length), checkable: canCheck, files: trackedList
          });
          if (!OS.gitState.collapsedSec.tracked) {
            html += '<div class="gc-tree" role="tree" aria-label="本地更改" data-gc-list="tracked">' + gitChangeTreeHtml(trackedList, canCheck, 'tracked:') + '</div>';
          }
        }
        if (untrackedList.length) {
          html += gitSecHead('untracked', { title: '未跟踪的文件', countText: gitFileCountText(untrackedList.length), checkable: canCheck, files: untrackedList });
          if (!OS.gitState.collapsedSec.untracked) {
            html += '<div class="gc-tree" role="tree" aria-label="未跟踪的文件" data-gc-list="untracked">' + gitChangeTreeHtml(untrackedList, canCheck, 'untracked:') + '</div>';
          }
        }
      }
      body.innerHTML = html;
      var br = body.querySelector('#git-branch-btn');
      if (br) br.addEventListener('click', function (e) { e.stopPropagation(); OS.openBranchPop(br); });
      function gitStashChanges() {
        var list = g.changes.filter(function (c) { return gitIsChecked(c.file); });
        if (!list.length) { OS.toast('储藏更改', '请先勾选要储藏的文件', 'info'); return; }
        OS.confirm('储藏更改', '将当前已勾选的 ' + list.length + ' 个文件更改保存到 stash，工作区恢复干净。', function () {
          g.stashes = g.stashes || [];
          var files = list.map(function (c) { return { file: c.file, name: c.name, status: c.status || 'M' }; });
          var sdiffs = {};
          list.forEach(function (c) {
            if (g.diffs && g.diffs[c.file]) sdiffs[c.file] = JSON.parse(JSON.stringify(g.diffs[c.file]));
            else if (c.file === 'src/main/java/com/acme/order/OrderService.java' && g.diff) sdiffs[c.file] = JSON.parse(JSON.stringify(g.diff));
          });
          g.stashes.unshift({
            id: 'stash@{0}',
            message: 'WIP on ' + g.branch + ': ' + list[0].name + (list.length > 1 ? ' 等 ' + list.length + ' 个文件' : ''),
            branch: g.branch, base: 'a72e536', who: '刘泽志', when: '刚刚', date: '2026/12/28 18:05',
            files: files, diffs: sdiffs
          });
          g.stashes.forEach(function (x, si) { x.id = 'stash@{' + si + '}'; });
          var remove = {};
          list.forEach(function (c) { remove[c.file] = true; delete OS.gitState.checked[c.file]; if (g.diffs) delete g.diffs[c.file]; });
          g.changes = g.changes.filter(function (c) { return !remove[c.file]; });
          OS.syncGitStatuses();
          OS.toast('已储藏更改', list.length + ' 个文件', 'success');
          OS.render();
        }, '储藏');
      }
      OS.$$('[data-gtool]', body).forEach(function (b) {
        b.addEventListener('click', function (e) {
          e.stopPropagation();
          var act = b.dataset.gtool;
          if (act === 'toggle-expand') {
            var expanded = !OS.gitState.collapsedSec.tracked || !OS.gitState.collapsedSec.untracked || !OS.gitState.collapsedSec.stash;
            ['tracked', 'untracked', 'conflict', 'stash'].forEach(function (k) { OS.gitState.collapsedSec[k] = expanded; });
            if (expanded) { OS.gitState.collapsedFolders = {}; }
            OS.renderSidebarOnly();
          } else if (act === 'refresh') {
            OS.state.scenario.git = 'loading';
            OS.renderSidebarOnly();
            setTimeout(function () { OS.state.scenario.git = 'normal'; OS.renderSidebarOnly(); OS.toast('已刷新', 'Git 状态已更新', 'info'); }, 600);
          } else if (act === 'check-all') {
            var allOn = g.changes.length > 0 && g.changes.every(function (c) { return gitIsChecked(c.file); });
            g.changes.forEach(function (c) { OS.gitState.checked[c.file] = !allOn; });
            OS.renderSidebarOnly();
          } else if (act === 'stash') {
            gitStashChanges();
          } else if (act === 'more') {
            var r = b.getBoundingClientRect();
            OS.showMenu(r.right - 200, r.bottom + 2, [
              { label: '拉取远程更改', icon: 'pull', run: function () { g.behind = 0; OS.toast('拉取', '已拉取远程更改（演示）', 'success'); OS.render(); } },
              { label: '推送本地提交', icon: 'push', run: function () { g.ahead = 0; OS.toast('推送', '已推送本地提交（演示）', 'success'); OS.render(); } },
              { label: '获取远程更新', icon: 'fetch', run: function () { OS.toast('获取', '已获取远程更新，未合并（演示）', 'info'); } },
              { sep: true },
              { label: '查看日志', icon: 'list-tree', run: function () { OS.openTab({ id: 'view:git', label: 'Git 变更', kind: 'git', payload: { view: 'log' } }, { preview: false }); } },
              { label: '打开 Git 变更视图', icon: 'file-diff', run: function () { OS.openTab({ id: 'view:git', label: 'Git 变更', kind: 'git', payload: {} }, { preview: false }); } },
              { sep: true },
              { label: '同步（拉取并推送）', icon: 'refresh-cw', run: function () { OS.gitDoSync(); } }
            ]);
          }
        });
      });

      function openConflict() {
        OS.openTab({ id: 'view:git', label: 'Git 冲突', kind: 'git', payload: { conflict: true } }, { preview: false });
      }
      function selectRow(row) {
        OS.$$('.gc-row.is-selected', body).forEach(function (r) { r.classList.remove('is-selected'); });
        if (row) row.classList.add('is-selected');
      }

      // 分组标题：折叠 / 全选 / 右键
      OS.$$('[data-gc-sec]', body).forEach(function (head) {
        var key = head.dataset.gcSec;
        head.addEventListener('click', function (e) {
          if (e.target.closest('[data-gc-sec-check]')) return;
          if (key === 'recent') return;
          OS.gitState.collapsedSec[key] = !OS.gitState.collapsedSec[key];
          OS.renderSidebarOnly();
        });
        head.addEventListener('contextmenu', function (e) {
          e.preventDefault();
          var list = key === 'tracked' ? trackedList : key === 'untracked' ? untrackedList : null;
          if (!list || !list.length) return;
          var items = [];
          if (canCheck) {
            items.push({ label: '全部包含到提交', icon: 'check', run: function () { list.forEach(function (c) { OS.gitState.checked[c.file] = true; }); OS.renderSidebarOnly(); } });
            items.push({ label: '全部从提交中排除', icon: 'minus', run: function () { list.forEach(function (c) { OS.gitState.checked[c.file] = false; }); OS.renderSidebarOnly(); } });
            items.push({ sep: true });
          }
          items.push({ label: key === 'untracked' ? '删除全部未跟踪文件…' : '放弃此分组的全部更改…', icon: 'rotate-ccw', run: function () { gitDiscardChanges(list, key === 'untracked' ? '删除未跟踪文件' : '放弃更改'); } });
          OS.showMenu(e.clientX, e.clientY, items);
        });
      });
      OS.$$('[data-gc-sec-check]', body).forEach(function (cb) {
        cb.addEventListener('click', function (e) {
          e.stopPropagation();
          var key = cb.dataset.gcSecCheck;
          var list = key === 'tracked' ? trackedList : untrackedList;
          var allChecked = list.every(function (c) { return gitIsChecked(c.file); });
          list.forEach(function (c) { OS.gitState.checked[c.file] = !allChecked; });
          OS.renderSidebarOnly();
        });
      });

      // 文件夹行：箭头切换、单击选中、双击展开收起、右键文件夹操作
      OS.$$('[data-gc-folder]', body).forEach(function (row) {
        var top = row.dataset.gcFolder;
        var dirPath = row.dataset.gcDir;
        var tree = row.closest('.gc-tree');
        var kind = tree && tree.dataset.gcList;
        var toggle = function () {
          OS.gitState.collapsedFolders[top] = !OS.gitState.collapsedFolders[top];
          if (OS.gitState.selectedFolder === top) OS.gitState.selectedFolder = null;
          OS.renderSidebarOnly();
        };
        row.addEventListener('mousedown', function (e) {
          if (e.button !== 2) return;
          OS.gitState.selectedFolder = top;
          OS.gitState.selected = null;
          selectRow(row);
        });
        row.addEventListener('click', function (e) {
          if (e.target.closest('[data-gc-arrow]')) { toggle(); return; }
          if (e.target.closest('[data-gc-folder-check]')) return;
          if (e.detail > 1) return;
          OS.gitState.selectedFolder = top;
          OS.gitState.selected = null;
          selectRow(row);
        });
        row.addEventListener('dblclick', function (e) {
          if (e.target.closest('[data-gc-arrow]')) return;
          toggle();
        });
        row.addEventListener('contextmenu', function (e) {
          e.preventDefault();
          OS.gitState.selectedFolder = top;
          OS.gitState.selected = null;
          selectRow(row);
          if (kind === 'conflict') {
            OS.showMenu(e.clientX, e.clientY, [
              { label: '打开冲突', icon: 'triangle-alert', run: function () { openConflict(); } },
              { label: '复制路径 / 引用…', icon: 'copy', run: function () { OS.openCopyPathPopup(GIT_CONFLICT_FILE, false); } }
            ]);
            return;
          }
          var list = kind === 'untracked' ? untrackedList : trackedList;
          OS.showMenu(e.clientX, e.clientY, gitFolderMenu(dirPath, list, canCheck));
        });
      });

      // 文件夹勾选框：三态，切换文件夹内全部文件
      OS.$$('[data-gc-folder-check]', body).forEach(function (cb) {
        cb.addEventListener('click', function (e) {
          e.stopPropagation();
          var row = cb.closest('[data-gc-folder]');
          var tree = cb.closest('.gc-tree');
          var kind = tree && tree.dataset.gcList;
          var list = kind === 'untracked' ? untrackedList : trackedList;
          var files = gitFolderFiles(row.dataset.gcDir, list);
          var next = cb.getAttribute('aria-checked') !== 'true';
          files.forEach(function (c) { OS.gitState.checked[c.file] = next; });
          OS.renderSidebarOnly();
        });
      });

      // 文件行：点击打开差异、右键文件操作、勾选、放弃更改
      OS.$$('[data-gc-file]', body).forEach(function (row) {
        var file = row.dataset.gcFile;
        var isConflict = !!row.dataset.gcConflict;
        var tree = row.closest('.gc-tree');
        var kind = tree && tree.dataset.gcList;
        var list = kind === 'untracked' ? untrackedList : trackedList;
        var c = (isConflict ? conflictList : list).filter(function (x) { return x.file === file; })[0];
        row.addEventListener('click', function (e) {
          if (e.target.closest('[data-gc-check]') || e.target.closest('[data-gc-discard]')) return;
          if (isConflict) { OS.gitState.selected = file; openConflict(); return; }
          gitOpenDiff(file);
        });
        row.addEventListener('contextmenu', function (e) {
          e.preventDefault();
          if (isConflict) {
            OS.showMenu(e.clientX, e.clientY, [
              { label: '打开冲突', icon: 'triangle-alert', run: function () { openConflict(); } },
              { label: '在资源管理器中显示', icon: 'folder-open', run: function () { OS.state.side = 'files'; OS.state.sideCollapsed = false; OS.render(); OS.locateInTree(file); } },
              { label: '复制路径 / 引用…', icon: 'copy', run: function () { OS.openCopyPathPopup(file, false); } }
            ]);
            return;
          }
          OS.gitState.selected = file;
          OS.gitState.selectedFolder = null;
          selectRow(row);
          OS.showMenu(e.clientX, e.clientY, gitFileMenu(c));
        });
      });
      OS.$$('[data-gc-check]', body).forEach(function (cb) {
        cb.addEventListener('click', function (e) {
          e.stopPropagation();
          var file = cb.dataset.gcCheck;
          OS.gitState.checked[file] = !gitIsChecked(file);
          OS.renderSidebarOnly();
        });
      });
      OS.$$('[data-gc-discard]', body).forEach(function (b) {
        b.addEventListener('click', function (e) {
          e.stopPropagation();
          var file = b.dataset.gcDiscard;
          var tree = b.closest('.gc-tree');
          var kind = tree && tree.dataset.gcList;
          var list = kind === 'untracked' ? untrackedList : trackedList;
          var c = list.filter(function (x) { return x.file === file; })[0];
          if (c) gitDiscardChanges([c]);
        });
      });

    },
    renderFoot: function (foot) {
      var st = OS.state;
      var g = OS.data.git;
      var conflicts = st.scenario.git === 'conflict';
      var empty = st.scenario.git === 'empty' || st.scenario.git === 'loading';
      var checkedCount = gitCheckedCount();
      var msg = OS.gitState.commitMsg;
      var disabledCommit = conflicts || empty || !checkedCount || !msg.trim();
      var featureList = '<div class="git-foot-links">' +
        '<button class="gf-link" data-gf-link="changes" title="查看全部变更的差异视图">' + OS.icon('file-diff', 'ico-sm') + '<span>更改列表</span></button>' +
        '<button class="gf-link" data-gf-link="log" title="查看提交历史与提交图">' + OS.icon('list-tree', 'ico-sm') + '<span>提交历史</span><span class="gf-count">' + g.log.length + '</span></button>' +
        '<button class="gf-link" data-gf-link="stash" title="查看与管理 Stash 列表">' + OS.icon('file-archive', 'ico-sm') + '<span>Stash 列表</span><span class="gf-count">' + (g.stashes ? g.stashes.length : 0) + '</span></button>' +
        '</div>';
      foot.innerHTML = featureList + '<div class="commit-box">' +
        '<textarea id="commit-msg" placeholder="提交信息（@ 可补全路径）" ' + (conflicts ? 'disabled' : '') + '>' + OS.esc(msg) + '</textarea>' +
        '<div class="commit-foot-row">' +
        '<button class="btn btn-primary btn-sm" id="commit-btn"' + (disabledCommit ? ' disabled' : '') + '>' + OS.icon('git-branch', 'ico-sm') + (conflicts ? '解决冲突后提交' : '提交') + '</button>' +
        '<button class="icon-btn" id="commit-more" title="提交设置" aria-label="提交设置"' + (conflicts || empty ? ' disabled' : '') + '>' + OS.icon('settings-2', 'ico-sm') + '</button>' +
        '</div>' +
        '</div>';
      foot.querySelectorAll('[data-gf-link]').forEach(function (b) {
        b.addEventListener('click', function () {
          var page = b.dataset.gfLink;
          if (page === 'changes') {
            if (OS.exitCommitScope && OS.gitView && OS.gitView.scope && OS.gitView.scope.type === 'commit') { OS.exitCommitScope('worktree'); }
            else OS.openTab({ id: 'view:git', label: 'Git 变更', kind: 'git', payload: { view: 'changes' } }, { preview: false });
          }
          else if (page === 'log') OS.openTab({ id: 'view:git', label: 'Git 变更', kind: 'git', payload: { view: 'log' } }, { preview: false });
          else if (page === 'stash') OS.openTab({ id: 'view:git', label: 'Git 变更', kind: 'git', payload: { view: 'stash' } }, { preview: false });
        });
      });
      var ta = foot.querySelector('#commit-msg');
      if (ta) {
        ta.addEventListener('input', function () { OS.gitState.commitMsg = ta.value; OS.gitState.commitMode = OS.gitState.commitMode || 'commit'; OS.renderGitFootState(); });
        ta.addEventListener('keydown', function (e) {
          if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') { e.preventDefault(); OS.openCommitConfirm(); }
        });
      }
      var btn = foot.querySelector('#commit-btn');
      if (btn) btn.addEventListener('click', function () { OS.openCommitConfirm(); });
      var more = foot.querySelector('#commit-more');
      if (more) more.addEventListener('click', function (e) {
        e.stopPropagation();
        OS.openGitCommitSettings(more);
      });
    }
  };
  // 只更新提交按钮状态（输入提交信息时避免整页重渲染失焦）
  OS.renderGitFootState = function () {
    var foot = OS.$('#side-foot');
    if (!foot) return;
    var ta = foot.querySelector('#commit-msg');
    var checkedCount = gitCheckedCount();
    var msg = ta ? ta.value.trim() : '';
    var btn = foot.querySelector('#commit-btn');
    if (btn) btn.disabled = !checkedCount || !msg || OS.state.scenario.git === 'conflict' || OS.state.scenario.git === 'empty';
  };
  // 提交设置弹层（IDEA Commit 选项：作者 / 签署 / 提交前检查 / 高级检查），只保留常用项
  OS.gitCommitSettings = OS.gitCommitSettings || {
    author: '',
    sign: false,
    reformat: true,
    optimizeImports: true,
    cleanup: false,
    runHooks: true,
    beforeCommit: 'reformat'
  };
  OS.openGitCommitSettings = function (anchor) {
    var existing = document.querySelector('.commit-settings-pop');
    if (existing) { existing.remove(); return; }
    var cs = OS.gitCommitSettings;
    var pop = document.createElement('div');
    pop.className = 'commit-settings-pop';
    pop.setAttribute('role', 'dialog');
    pop.setAttribute('aria-label', '提交设置');
    pop.innerHTML =
      '<div class="cs-title">Git 提交设置</div>' +
      '<div class="cs-field"><label>作者</label><input class="input" id="cs-author" placeholder="默认（Git 全局配置）" value="' + OS.esc(cs.author || '') + '" autocomplete="off"></div>' +
      '<div class="cs-field"><label>作者日期</label><input class="input cs-date" id="cs-date" placeholder="yyyy/mm/日 --:--:--" autocomplete="off"></div>' +
      '<label class="cs-check"><input type="checkbox" id="cs-sign"' + (cs.sign ? ' checked' : '') + '><span>签署提交（GPG / SSH）</span></label>' +
      '<div class="cs-group-title">提交前检查</div>' +
      '<label class="cs-check"><input type="checkbox" id="cs-reformat"' + (cs.reformat ? ' checked' : '') + '><span>重新格式化代码</span></label>' +
      '<label class="cs-check"><input type="checkbox" id="cs-imports"' + (cs.optimizeImports ? ' checked' : '') + '><span>优化导入</span></label>' +
      '<label class="cs-check"><input type="checkbox" id="cs-cleanup"' + (cs.cleanup ? ' checked' : '') + '><span>清理代码</span></label>' +
      '<label class="cs-check"><input type="checkbox" id="cs-hooks"' + (cs.runHooks ? ' checked' : '') + '><span>运行 Git 钩子</span></label>' +
      '<div class="cs-foot"><button class="btn btn-sm btn-primary" id="cs-run-checks">运行提交检查</button></div>';
    document.body.appendChild(pop);
    var r = anchor.getBoundingClientRect();
    var pr = pop.getBoundingClientRect();
    pop.style.left = Math.max(8, Math.min(window.innerWidth - pr.width - 8, r.left)) + 'px';
    pop.style.top = Math.max(8, r.top - pr.height - 4) + 'px';
    function save() {
      cs.author = pop.querySelector('#cs-author').value.trim();
      cs.sign = pop.querySelector('#cs-sign').checked;
      cs.reformat = pop.querySelector('#cs-reformat').checked;
      cs.optimizeImports = pop.querySelector('#cs-imports').checked;
      cs.cleanup = pop.querySelector('#cs-cleanup').checked;
      cs.runHooks = pop.querySelector('#cs-hooks').checked;
    }
    pop.querySelectorAll('input').forEach(function (inp) { inp.addEventListener('change', save); inp.addEventListener('input', save); });
    pop.querySelector('#cs-run-checks').addEventListener('click', function () {
      save();
      var enabled = [];
      if (cs.reformat) enabled.push('格式化代码');
      if (cs.optimizeImports) enabled.push('优化导入');
      if (cs.cleanup) enabled.push('清理代码');
      if (cs.runHooks) enabled.push('Git 钩子');
      OS.toast('提交检查', enabled.length ? '已运行：' + enabled.join('、') : '未勾选任何检查项', 'info');
      pop.remove();
    });
    document.addEventListener('click', function onDoc2(e) {
      if (!e.target.closest('.commit-settings-pop') && !e.target.closest('#commit-more')) {
        save();
        document.removeEventListener('click', onDoc2);
        var p2 = document.querySelector('.commit-settings-pop'); if (p2) p2.remove();
      }
    });
  };
  OS.gitDoSync = function () {
    var g = OS.data.git;
    OS.toast('同步', '已拉取远程更新并推送本地提交', 'success');
    g.behind = 0; g.ahead = 0;
    OS.render();
  };
  // 提交确认弹框：显示提交信息与已选文件，可勾选「提交并推送」
  OS.openCommitConfirm = function () {
    var g = OS.data.git;
    var msg = OS.gitState.commitMsg.trim();
    var list = g.changes.filter(function (c) { return gitIsChecked(c.file); });
    if (!msg) { OS.toast('无法提交', '请先填写提交信息', 'warn'); return; }
    if (!list.length) { OS.toast('无法提交', '请先勾选要提交的文件', 'warn'); return; }
    var subject = msg.split('\n')[0];
    var html = '<div class="dialog dialog-sm" role="dialog" aria-modal="true">' +
      '<div class="dialog-head"><h2>确认提交</h2><button class="icon-btn" data-close="1" aria-label="关闭对话框">' + OS.icon('close', 'ico-sm') + '</button></div>' +
      '<div class="dialog-body commit-confirm-body">' +
      '<p class="commit-confirm-msg">' + OS.esc(subject) + '</p>' +
      '<div class="commit-confirm-meta">将提交 ' + list.length + ' 个文件到分支 <code>' + OS.esc(g.branch) + '</code></div>' +
      '<label class="cs-check commit-confirm-push"><input type="checkbox" id="commit-push"' + (OS.gitState.commitPush ? ' checked' : '') + '><span>提交并推送（推送到 origin/' + OS.esc(g.branch) + '）</span></label>' +
      '</div>' +
      '<div class="dialog-foot"><button class="btn btn-ghost" data-close="1">取消</button>' +
      '<button class="btn btn-primary" data-ok="1" id="commit-confirm-ok">提交</button></div></div>';
    var ov = OS.openOverlay('confirm', html);
    var pushBox = ov.querySelector('#commit-push');
    var okBtn = ov.querySelector('#commit-confirm-ok');
    function sync() {
      okBtn.textContent = pushBox.checked ? '提交并推送' : '提交';
    }
    pushBox.addEventListener('change', function () { OS.gitState.commitPush = pushBox.checked; sync(); });
    sync();
    okBtn.addEventListener('click', function () {
      OS.closeOverlays();
      OS.simulateCommit(pushBox.checked);
    });
  };
  OS.gitState = OS.gitState || {};
  if (OS.gitState.commitPush === undefined) OS.gitState.commitPush = false;
  OS.simulateCommit = function (push, mode) {
    var msg = OS.gitState.commitMsg.trim();
    if (!msg) { OS.notify('提交失败', '提交信息不能为空', 'danger', { toast: true }); return; }
    var g = OS.data.git;
    var checkedList = g.changes.filter(function (c) { return gitIsChecked(c.file); });
    if (!checkedList.length) { OS.notify('提交失败', '没有勾选任何文件', 'danger', { toast: true }); return; }
    var subject = msg.split('\n')[0];
    if (mode !== 'amend' || g.log.length === 0) {
      g.log.unshift({ hash: Math.random().toString(16).slice(2, 8), subject: subject, who: '刘泽志', when: '刚刚', branch: g.branch, tag: '', merge: false, lane: 0, files: checkedList.map(function (c) { return c.name; }) });
    } else {
      g.log[0].subject = subject;
    }
    var remove = {};
    checkedList.forEach(function (c) { remove[c.file] = true; delete OS.gitState.checked[c.file]; if (g.diffs) delete g.diffs[c.file]; });
    g.changes = g.changes.filter(function (c) { return !remove[c.file]; });
    OS.syncGitStatuses();
    OS.gitState.commitMsg = '';
    if (push) g.ahead = (g.ahead || 0) + 1;
    else if (mode !== 'amend') g.ahead = (g.ahead || 0) + 1;
    // 提交成功为静默确认，不弹提示也不写入通知历史
    OS.render();
  };

  // 分支下拉：IDEA 风格综合操作面板（搜索 + 动作 + 本地/远程/标签分组 + 二级菜单）
  OS.openBranchPop = function (anchor) {
    var g = OS.data.git;
    var existing = document.querySelector('.branch-pop');
    if (existing) { existing.remove(); return; }
    var gs = OS.gitState;
    gs.favorites = gs.favorites || {};
    var pop = document.createElement('div');
    pop.className = 'menu-pop branch-pop';
    pop.setAttribute('role', 'dialog');
    pop.setAttribute('aria-label', '搜索分支和操作');
    pop.innerHTML =
      '<div class="bp-search"><span class="bp-search-ico">' + OS.icon('search', 'ico-sm') + '</span>' +
      '<input id="branch-filter" placeholder="搜索分支和操作" autocomplete="off" spellcheck="false">' +
      '<button class="icon-btn" id="bp-settings" title="分支设置" aria-label="分支设置">' + OS.icon('settings-2', 'ico-sm') + '</button>' +
      '</div>' +
      '<div class="bp-list" id="branch-list"></div>';
    document.body.appendChild(pop);
    var r = anchor.getBoundingClientRect();
    pop.style.left = Math.max(8, r.left) + 'px';
    pop.style.top = Math.min(window.innerHeight - 300, r.bottom + 4) + 'px';
    var list = pop.querySelector('#branch-list');

    function actionList() {
      return [
        { label: '更新项目', icon: 'download', key: 'Ctrl+T', run: function () { g.behind = 0; OS.toast('更新项目', '已拉取远程更新（演示）'); OS.render(); } },
        { label: '提交…', icon: 'check', key: 'Ctrl+K', run: function () { pop.remove(); if (OS.$('#commit-msg')) OS.$('#commit-msg').focus(); else OS.toast('提交', '请打开 Git 视图'); } },
        { label: '推送…', icon: 'push', key: 'Ctrl+Shift+K', run: function () { g.ahead = 0; OS.toast('推送', '已推送本地提交（演示）'); OS.render(); } },
        { label: '传入和传出的提交…', icon: 'refresh-cw', run: function () { OS.toast('传入和传出的提交', '领先 ' + (g.ahead || 0) + ' / 落后 ' + (g.behind || 0) + '（演示）'); } },
        { sep: true },
        { label: '新建工作树…', icon: 'folder-plus', run: function () { OS.toast('新建工作树', '演示原型中略过'); } },
        { label: '新建分支…', icon: 'plus', key: 'Ctrl+Alt+N', run: function () {
          pop.remove();
          OS.showInputDialog('新建分支', '', function (v) { g.branches.push(v); g.branch = v; OS.toast('已创建并签出分支', v, 'success'); OS.render(); }, { label: '分支名', desc: '从 ' + g.branch + ' 新建分支并签出：' });
        } },
        { label: '签出标签或修订…', icon: 'tag', run: function () { OS.toast('签出标签或修订', '演示原型中略过'); } }
      ];
    }
    function branchItems() {
      var local = g.branches.map(function (b) {
        return {
          label: b, icon: 'git-branch', active: b === g.branch,
          favorite: !!gs.favorites[b],
          children: branchMenu(b),
          run: function () {
            if (b === g.branch) { OS.toast('当前分支', b, 'info'); return; }
            OS.confirm('签出分支', '将签出分支 <b>' + OS.esc(b) + '</b>。未提交的工作区修改可能会与新分支冲突。', function () { g.branch = b; OS.toast('已切换分支', '签出 ' + b + '（演示）'); OS.render(); }, '签出');
          }
        };
      });
      var remote = (g.remoteBranches || []).map(function (rb) {
        var short = rb.replace(/^origin\//, '');
        return {
          label: rb, icon: 'server', tag: '远程',
          children: [
            { label: '签出为本地分支…', icon: 'git-branch', run: function () { OS.confirm('签出远程分支', '将创建本地分支 <b>' + OS.esc(short) + '</b> 并跟踪 ' + OS.esc(rb) + '。', function () { if (g.branches.indexOf(short) < 0) g.branches.push(short); g.branch = short; OS.toast('已签出', short, 'success'); OS.render(); }, '签出'); } },
            { label: '更新', icon: 'download', run: function () { OS.toast('更新', rb, 'info'); } },
            { label: '删除远程分支…', icon: 'trash', run: function () { OS.confirm('删除远程分支', '确定删除远程分支 <b>' + OS.esc(rb) + '</b> 吗？', function () { g.remoteBranches = (g.remoteBranches || []).filter(function (x) { return x !== rb; }); OS.toast('已删除远程分支', rb, 'warn'); OS.render(); }, '删除', true); } }
          ],
          run: function () { OS.toast('远程分支', rb, 'info'); }
        };
      });
      var tags = (g.remoteTags || []).map(function (t) {
        return {
          label: t, icon: 'tag', tag: '标签',
          children: [
            { label: '查看标签详情', icon: 'info', run: function () { OS.toast('标签', t, 'info'); } },
            { label: '在标签上创建分支…', icon: 'git-branch', run: function () { OS.showInputDialog('在标签上创建分支', '', function (v) { g.branches.push(v); OS.toast('已创建分支', v + ' @ ' + t, 'success'); }, { label: '分支名', desc: '基于标签 ' + t + ' 新建分支：' }); } },
            { label: '删除标签…', icon: 'trash', run: function () { OS.confirm('删除标签', '确定删除标签 <b>' + OS.esc(t) + '</b> 吗？', function () { g.remoteTags = g.remoteTags.filter(function (x) { return x !== t; }); OS.toast('已删除标签', t, 'warn'); OS.render(); }, '删除', true); } }
          ],
          run: function () { OS.toast('标签', t, 'info'); }
        };
      });
      return { local: local, remote: remote, tags: tags };
    }
    function branchMenu(b) {
      return [
        { label: b === g.branch ? '当前分支（已签出）' : '签出 “' + b + '”', icon: 'check', disabled: b === g.branch, run: function () {
          if (b === g.branch) return;
          OS.confirm('签出分支', '将签出分支 <b>' + OS.esc(b) + '</b>。未提交的工作区修改可能会与新分支冲突。', function () { g.branch = b; OS.toast('已切换分支', '签出 ' + b + '（演示）'); OS.render(); }, '签出');
        } },
        { sep: true },
        { label: '从 “' + b + '” 新建分支…', icon: 'git-branch', run: function () { OS.showInputDialog('新建分支', '', function (v) { g.branches.push(v); OS.toast('已创建分支', v, 'success'); OS.render(); }, { label: '分支名', desc: '从 ' + b + ' 新建分支：' }); } },
        { label: '从 “' + b + '” 新建工作树…', icon: 'folder-plus', run: function () { OS.toast('新建工作树', b + '（演示）'); } },
        { sep: true },
        { label: '显示与工作树的差异', icon: 'file-diff', run: function () { OS.gitView.mode = 'changes'; OS.toast('显示与工作树的差异', b + '（演示）'); } },
        { sep: true },
        { label: '更新', icon: 'download', run: function () { OS.toast('更新', b, 'info'); } },
        { label: '推送…', icon: 'push', run: function () { OS.toast('推送', b, 'info'); } },
        { label: '重命名…', icon: 'pencil', run: function () { OS.showInputDialog('重命名分支', b, function (v) { var i = g.branches.indexOf(b); if (i >= 0) g.branches[i] = v; if (g.branch === b) g.branch = v; OS.toast('已重命名分支', b + ' → ' + v, 'success'); OS.render(); }, { label: '分支名', desc: '将分支 ' + b + ' 重命名为：' }); } },
        { label: '删除分支…', icon: 'trash', disabled: b === g.branch, run: function () {
          if (b === g.branch) { OS.toast('无法删除', '不能删除当前分支', 'warn'); return; }
          OS.confirm('删除分支', '确定删除本地分支 <b>' + OS.esc(b) + '</b> 吗？' + (b === 'main' ? '（主分支建议谨慎删除）' : ''), function () {
            g.branches = g.branches.filter(function (x) { return x !== b; });
            OS.toast('已删除分支', b, 'success');
            OS.render();
          }, '删除', true);
        } },
        { sep: true },
        { label: '签出并变基到 “' + b + '”', icon: 'git-merge', disabled: b === g.branch, run: function () {
          if (b === g.branch) return;
          OS.confirm('变基', '将把当前分支 <b>' + OS.esc(g.branch) + '</b> 变基到 <b>' + OS.esc(b) + '</b>。此操作会重写提交历史，建议先提交或 Stash 工作区更改。', function () {
            OS.toast('变基', g.branch + ' → ' + b + '（演示）', 'success');
          }, '变基');
        } },
        { label: '合并 “' + b + '” 到当前分支', icon: 'git-merge', disabled: b === g.branch, run: function () {
          if (b === g.branch) return;
          OS.confirm('合并分支', '将把 <b>' + OS.esc(b) + '</b> 合并到当前分支 <b>' + OS.esc(g.branch) + '</b>。', function () {
            OS.toast('合并', b + ' → ' + g.branch + '（演示）', 'success');
          }, '合并');
        } },
        { sep: true },
        { label: '复制分支名称', icon: 'copy', run: function () { OS.copyText(b); } },
        { label: gs.favorites[b] ? '从收藏夹移除' : '添加到收藏夹', icon: 'star-fill', run: function () { gs.favorites[b] = !gs.favorites[b]; OS.toast(gs.favorites[b] ? '已添加收藏' : '已移除收藏', b, 'info'); } },
        { label: '显示历史记录', icon: 'list-tree', run: function () { OS.gitView.mode = 'log'; OS.gitView.logFilter = ''; OS.render(); } }
      ];
    }
    var subPop = null;
    function closeSub() { if (subPop) { subPop.remove(); subPop = null; } }
    function openSub(item, el) {
      closeSub();
      if (!item.children || !item.children.length) return;
      var sub = document.createElement('div');
      sub.className = 'menu-pop branch-sub';
      sub.setAttribute('role', 'menu');
      sub.innerHTML = item.children.map(function (it, i) {
        if (it.sep) return '<div class="menu-sep"></div>';
        return '<button class="menu-item" data-subi="' + i + '">' + OS.icon(it.icon || 'chevron-right', 'ico-sm') + '<span>' + OS.esc(it.label) + '</span></button>';
      }).join('');
      document.body.appendChild(sub);
      var er = el.getBoundingClientRect();
      var sr = sub.getBoundingClientRect();
      var sx = er.right + 2;
      if (sx + sr.width > window.innerWidth - 8) sx = er.left - sr.width - 2;
      sub.style.left = Math.max(8, sx) + 'px';
      sub.style.top = Math.max(8, Math.min(window.innerHeight - sr.height - 8, er.top - 4)) + 'px';
      subPop = sub;
      OS.$$('[data-subi]', sub).forEach(function (sb) {
        sb.addEventListener('click', function (e) {
          e.stopPropagation();
          var it = item.children[+sb.dataset.subi];
          sub.remove(); subPop = null; pop.remove();
          if (it.run) it.run();
        });
      });
      sub.addEventListener('mouseenter', function () {});
      sub.addEventListener('mouseleave', function () { setTimeout(function () { if (subPop === sub && !sub.matches(':hover')) { sub.remove(); subPop = null; } }, 180); });
    }
    // 分支层级树：chore/gitignore -> chore 文件夹 + gitignore 子项
    var bpTree = OS.branchPopTree || (OS.branchPopTree = {});
    function buildBranchTree(list, stripPrefix) {
      var root = { children: {} };
      list.forEach(function (full) {
        var display = stripPrefix ? full.replace(stripPrefix, '') : full;
        var parts = display.split('/');
        var cur = root;
        for (var i = 0; i < parts.length - 1; i++) {
          var key = (stripPrefix || '') + parts.slice(0, i + 1).join('/');
          if (!cur.children[parts[i]]) cur.children[parts[i]] = { name: parts[i], fullPath: key, display: parts.slice(0, i + 1).join('/'), children: {}, folder: true };
          cur = cur.children[parts[i]];
        }
        cur.children[parts[parts.length - 1]] = { name: parts[parts.length - 1], fullPath: full, display: display, leaf: true };
      });
      return root;
    }
    function initTreeOpen(node, path) {
      // 默认只展开当前分支所在目录
      Object.keys(node.children).forEach(function (k) {
        var c = node.children[k];
        if (c.folder) {
          var fp = c.fullPath;
          if (bpTree[fp] === undefined) bpTree[fp] = g.branch.indexOf(fp + '/') === 0;
          initTreeOpen(c, fp);
        }
      });
    }
    function render(filter) {
      var q = (filter || '').toLowerCase();
      var match = function (txt) { return !q || txt.toLowerCase().indexOf(q) >= 0; };
      var rows = [];
      var items = actionList();
      var actions = items.filter(function (it) { return it.sep || match(it.label); });
      if (actions.some(function (x) { return !x.sep; })) {
        rows = rows.concat(actions).concat([{ sep: true }]);
      }
      // 本地分支层级树
      var localTree = buildBranchTree(g.branches, '');
      initTreeOpen(localTree, '');
      function filterTree(node) {
        var out = {};
        Object.keys(node.children).forEach(function (k) {
          var c = node.children[k];
          var o;
          if (c.folder) {
            var kids = filterTree(c);
            if (Object.keys(kids).length) out[k] = { name: c.name, fullPath: c.fullPath, children: kids, folder: true };
          } else if (match(c.fullPath)) {
            out[k] = c;
          }
        });
        return out;
      }
      var shownLocal = q ? filterTree(localTree) : localTree;
      function countTree(node) { var n = 0; Object.keys(node.children).forEach(function (k) { var c = node.children[k]; if (c.folder) n += countTree(c); else n++; }); return n; }
      var localCount = countTree(shownLocal);
      if (localCount) {
        rows.push({ groupTitle: '本地分支', count: localCount, groupKey: 'local', collapsed: !!bpTree.__localCollapsed && !q });
      }
      function pushLocalNodes(node, depth) {
        var keys = Object.keys(node.children).sort(function (a, b) {
          var ca = node.children[a], cb = node.children[b];
          if (!!ca.folder !== !!cb.folder) return ca.folder ? 1 : -1; // 根级叶子分支（如 main）排在最前
          return a.localeCompare(b, undefined, { numeric: true });
        });
        keys.forEach(function (k) {
          var c = node.children[k];
          if (c.folder) {
            var collapsed = bpTree[c.fullPath] === false && !q;
            rows.push({ folder: true, label: c.name, key: c.fullPath, depth: depth, collapsed: collapsed, count: countTree(c) });
            if (!collapsed) pushLocalNodes(c, depth + 1);
          } else {
            var active = c.fullPath === g.branch;
            rows.push({
              label: c.name, fullPath: c.fullPath, icon: active ? 'git-branch' : 'git-branch', active: active,
              favorite: !!gs.favorites[c.fullPath], depth: depth, children: branchMenu(c.fullPath),
              run: function () {
                if (c.fullPath === g.branch) { OS.toast('当前分支', c.fullPath, 'info'); return; }
                OS.confirm('签出分支', '将签出分支 <b>' + OS.esc(c.fullPath) + '</b>。未提交的工作区修改可能会与新分支冲突。', function () { g.branch = c.fullPath; OS.toast('已切换分支', '签出 ' + c.fullPath + '（演示）'); OS.render(); }, '签出');
              }
            });
          }
        });
      }
      if (localCount && !(rows.find(function (r) { return r.groupKey === 'local'; }).collapsed)) pushLocalNodes(shownLocal, 1);

      function groupCollapsedToggle(title) { var key = '__' + title + 'Collapsed'; return bk(key); }
      function bk(key) { return !!bpTree[key]; }
      // 远程分支（同样支持多级路径） & 标签默认收起
      var remoteList = (g.remoteBranches || []).filter(function (rb) { return match(rb); });
      var remoteTree = buildBranchTree(remoteList, '');
      function filterTree2(node) {
        var out = {};
        Object.keys(node.children).forEach(function (k) {
          var c = node.children[k];
          if (c.folder) {
            var kids = filterTree2(c);
            if (Object.keys(kids).length) out[k] = { name: c.name, fullPath: c.fullPath, display: c.display, children: kids, folder: true };
          } else if (match(c.display)) out[k] = c;
        });
        return out;
      }
      var shownRemote = q ? filterTree2(remoteTree) : remoteTree;
      var remoteCount = countTree(shownRemote);
      if (remoteCount) rows.push({ groupTitle: '远程分支', count: remoteCount, groupKey: 'remote', collapsed: !q && bpTree.__remoteOpen !== true });
      function pushRemoteNodes(node, depth) {
        var keys = Object.keys(node.children).sort(function (a, b) { return a.localeCompare(b, undefined, { numeric: true }); });
        keys.forEach(function (k) {
          var c = node.children[k];
          if (c.folder) {
            var collapsed = bpTree['r:' + c.fullPath] === false && !q;
            rows.push({ folder: true, label: c.name, key: 'r:' + c.fullPath, depth: depth, collapsed: collapsed, count: countTree(c), remoteFolder: true });
            if (!collapsed) pushRemoteNodes(c, depth + 1);
          } else {
            var rb = c.fullPath;
            var short = c.display;
            rows.push({
              label: c.name, icon: 'server', depth: depth, remoteFull: rb,
              children: [
                { label: '签出为本地分支…', icon: 'git-branch', run: function () { OS.confirm('签出远程分支', '将创建本地分支 <b>' + OS.esc(short) + '</b> 并跟踪 ' + OS.esc(rb) + '。', function () { if (g.branches.indexOf(short) < 0) g.branches.push(short); g.branch = short; OS.toast('已签出', short, 'success'); OS.render(); }, '签出'); } },
                { label: '更新', icon: 'download', run: function () { OS.toast('更新', rb, 'info'); } },
                { label: '删除远程分支…', icon: 'trash', run: function () { OS.confirm('删除远程分支', '确定删除远程分支 <b>' + OS.esc(rb) + '</b> 吗？', function () { g.remoteBranches = (g.remoteBranches || []).filter(function (x) { return x !== rb; }); OS.toast('已删除远程分支', rb, 'warn'); OS.render(); }, '删除', true); } }
              ],
              run: function () { OS.toast('远程分支', rb, 'info'); }
            });
          }
        });
      }
      if (remoteCount && !rows.find(function (r) { return r.groupKey === 'remote'; }).collapsed) {
        // 远程分组展开时只显示 origin 文件夹（默认收起，不自动展开全部）
        var originNode = remoteTree.children['origin'];
        if (originNode) {
          var oCollapsed = bpTree['r:origin'] !== true && !q;
          rows.push({ folder: true, label: 'origin', key: 'r:origin', depth: 1, collapsed: oCollapsed, count: countTree(originNode), remoteFolder: true });
          if (!oCollapsed) pushRemoteNodes(originNode, 2);
        } else pushRemoteNodes(shownRemote, 1);
      }
      var tagList = (g.remoteTags || []).filter(function (t) { return match(t); });
      if (tagList.length) rows.push({ groupTitle: '标签', count: tagList.length, groupKey: 'tags', collapsed: !q && bpTree.__tagsOpen !== true });
      if (!rows.find(function (r) { return r.groupKey === 'tags'; }).collapsed) {
        tagList.forEach(function (t) {
          rows.push({
            label: t, icon: 'tag', depth: 1,
            children: [
              { label: '查看标签详情', icon: 'info', run: function () { OS.toast('标签', t, 'info'); } },
              { label: '在标签上创建分支…', icon: 'git-branch', run: function () { OS.showInputDialog('在标签上创建分支', '', function (v) { g.branches.push(v); OS.toast('已创建分支', v + ' @ ' + t, 'success'); }, { label: '分支名', desc: '基于标签 ' + t + ' 新建分支：' }); } },
              { label: '删除标签…', icon: 'trash', run: function () { OS.confirm('删除标签', '确定删除标签 <b>' + OS.esc(t) + '</b> 吗？', function () { g.remoteTags = g.remoteTags.filter(function (x) { return x !== t; }); OS.toast('已删除标签', t, 'warn'); OS.render(); }, '删除', true); } }
            ],
            run: function () { OS.toast('标签', t, 'info'); }
          });
        });
      }
      if (!rows.some(function (r) { return !r.sep && !r.groupTitle && !r.folder; })) {
        list.innerHTML = '<div class="bp-empty">没有匹配的分支或操作</div>';
        return;
      }
      // 树形层级规范：分组标题 depth 0，树内内容 depth 1 起逐级 +12；固定列槽 箭头 16 → 图标 18 → 名称，
      // 树内叶节点保留空箭头槽（与更改列表 / 资源管理器 / 大纲一致）。顶部动作条目为独立平级列表：无箭头槽，图标从 8px 起。
      function branchIndent(depth) { return OS.treeIndent(depth); }
      var firstGroupIdx = rows.findIndex(function (r) { return !!r.groupTitle; });
      list.innerHTML = rows.map(function (it, i) {
        if (it.sep) return '<div class="menu-sep"></div>';
        if (it.groupTitle) {
          return '<div class="menu-title bp-group-title" data-bpgroup="' + it.groupKey + '" style="cursor:pointer;padding-left:6px">' +
            '<span class="bp-chev' + (it.collapsed ? '' : ' is-open') + '">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
            '<span class="bp-group-name">' + OS.esc(it.groupTitle) + '</span></div>';
        }
        if (firstGroupIdx < 0 || i < firstGroupIdx) {
          return '<button class="menu-item bp-item bp-action" data-bi="' + i + '" style="padding-left:6px">' +
            '<span class="bp-ico">' + OS.icon(it.icon || 'git-branch', 'ico-sm') + '</span>' +
            '<span class="bp-label">' + OS.esc(it.label) + '</span>' +
            (it.key ? '<span class="mi-key">' + OS.esc(it.key) + '</span>' : '') + '</button>';
        }
        if (it.folder) {
          return '<button class="menu-item bp-item bp-folder" style="padding-left:' + branchIndent(it.depth) + 'px" data-bifolder="' + OS.esc(it.key) + '">' +
            '<span class="bp-chev' + (it.collapsed ? '' : ' is-open') + '">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
            '<span class="bp-ico">' + OS.folderIcon('normal') + '</span>' +
            '<span class="bp-label">' + OS.esc(it.label) + '</span></button>';
        }
        var star = it.favorite ? '<span class="bp-star">' + OS.icon('star-fill', 'ico-sm') + '</span>' : '';
        var hasChildren = !!(it.children && it.children.length);
        return '<button class="menu-item bp-item' + (it.active ? ' is-current' : '') + '" data-bi="' + i + '" style="padding-left:' + branchIndent(it.depth || 1) + 'px"' + (hasChildren ? ' aria-haspopup="menu"' : '') + '>' +
          '<span class="bp-chev is-leaf" aria-hidden="true">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
          star + '<span class="bp-ico">' + OS.icon(it.icon || 'git-branch', 'ico-sm') + '</span>' +
          '<span class="bp-label">' + OS.esc(it.label) + '</span>' +
          (it.active ? '<span class="bp-tag">当前</span>' : '') +
          (hasChildren ? '<span class="mi-key">›</span>' : (it.key ? '<span class="mi-key">' + OS.esc(it.key) + '</span>' : '')) + '</button>';
      }).join('');
      OS.$$('[data-bpgroup]', list).forEach(function (el) {
        el.addEventListener('click', function (e) {
          e.stopPropagation();
          var key = el.dataset.bpgroup;
          closeSub();
          if (key === 'local') bpTree.__localCollapsed = !bpTree.__localCollapsed;
          else if (key === 'remote') bpTree.__remoteOpen = !bpTree.__remoteOpen;
          else if (key === 'tags') bpTree.__tagsOpen = !bpTree.__tagsOpen;
          render(input.value);
        });
      });
      OS.$$('[data-bifolder]', list).forEach(function (el) {
        el.addEventListener('click', function (e) {
          e.stopPropagation();
          closeSub();
          var key = el.dataset.bifolder;
          bpTree[key] = bpTree[key] === false ? true : false;
          render(input.value);
        });
      });
      OS.$$('[data-bi]', list).forEach(function (b) {
        var it = rows[+b.dataset.bi];
        b.addEventListener('click', function (e) {
          e.stopPropagation();
          if (it.children && it.children.length) { openSub(it, b); return; }
          pop.remove(); closeSub();
          if (it.run) it.run();
        });

      });
    }
    render('');
    var input = pop.querySelector('#branch-filter');
    input.addEventListener('input', function () { closeSub(); render(input.value); });
    input.addEventListener('keydown', function (e) {
      if (e.key === 'Escape') { pop.remove(); closeSub(); }
      if (e.key === 'Enter') {
        var first = list.querySelector('[data-bi]');
        if (first) first.click();
      }
    });
    var setBtn = pop.querySelector('#bp-settings');
    if (setBtn) setBtn.addEventListener('click', function (e) {
      e.stopPropagation();
      var r2 = setBtn.getBoundingClientRect();
      OS.showMenu(r2.right + 2, r2.bottom, [
        { label: '显示标签', icon: 'tag', run: function () { OS.toast('分支设置', '显示标签（演示）'); } },
        { label: '按时间排序分支', icon: 'sort-ascending', run: function () { OS.toast('分支设置', '按时间排序（演示）'); } },
        { label: '跟踪远程分支…', icon: 'git-branch', run: function () { OS.toast('分支设置', '跟踪远程分支（演示）'); } }
      ]);
    });
    setTimeout(function () { input.focus(); }, 0);
    document.addEventListener('click', function onDoc(e) {
      if (!e.target.closest('.branch-pop') && !e.target.closest('.branch-sub') && !e.target.closest('#git-branch-btn')) {
        document.removeEventListener('click', onDoc);
        closeSub();
        var p = document.querySelector('.branch-pop'); if (p) p.remove();
      }
    });
  };

  // ===== 知识库 =====
  OS.kbLevel = 'list';
  OS.kbCurrent = 'order-timeout';
  OS.kbCurrentKb = 'personal';
  OS.kbState = OS.kbState || { collapsed: {}, selected: null };
  OS.data.kbs = OS.data.kbs || [{ id: 'personal', name: '个人知识库', folders: [] }];
  function kbNotesOf(kb) {
    return OS.data.notes.filter(function (n) { return kb.id === 'personal' ? !n.kb || n.kb === 'personal' : n.kb === kb.id; });
  }
  function kbNotePath(n) { return n.path || n.title; }
  function kbNoteExt(n) { return (n && n.ext) || 'md'; }
  function kbNoteFileTitle(n) { return n.title + '.' + kbNoteExt(n); }
  function kbBuildTree(kb) {
    var root = { name: '', path: '', children: {} };
    function ensureDir(path) {
      var parts = path.split('/');
      var cur = root, acc = '';
      parts.forEach(function (seg) {
        acc = acc ? acc + '/' + seg : seg;
        if (!cur.children[seg]) cur.children[seg] = { name: seg, path: acc, dir: true, children: {} };
        cur = cur.children[seg];
      });
      return cur;
    }
    (kb.folders || []).forEach(function (fp) { ensureDir(fp); });
    kbNotesOf(kb).forEach(function (n) {
      var np = kbNotePath(n);
      var parts = np.split('/');
      var title = parts.pop();
      var dir = parts.join('/');
      var parent = dir ? ensureDir(dir) : root;
      parent.children[title] = { name: title, path: np, dir: false, note: n };
    });
    return root;
  }
  function kbSortChildren(node) {
    return Object.keys(node.children).sort(function (a, b) {
      var x = node.children[a], y = node.children[b];
      if (!!x.dir !== !!y.dir) return x.dir ? -1 : 1;
      return a.localeCompare(b, undefined, { numeric: true, sensitivity: 'base' });
    });
  }
  OS.kbBuildTree = kbBuildTree;
  OS.kbSortChildren = kbSortChildren;
  OS.kbNotePath = kbNotePath;
  OS.kbNotesOf = kbNotesOf;
  OS.panels.kb = {
    title: '知识库',
    render: function (body) {
      var st = OS.state;
      var ks = OS.kbState;
      function openNote(id, opts) {
        ks.selected = OS.kbNotePath(OS.kbNoteById(id) || {});
        OS.openKbNote(id, opts);
      }
      function newNoteIn(dir, ext) {
        ext = ext || 'md';
        OS.showInputDialog('新建笔记', '', function (title) {
          var id = 'note-' + Date.now();
          var clean = title.replace(/[\\/]+/g, '-').replace(/\.(md|txt|html)$/i, '');
          var path = dir ? dir + '/' + clean : clean;
          OS.data.notes.push({ id: id, title: clean, ext: ext, path: path, tags: [], excerpt: '', updated: '刚刚', kb: OS.kbCurrentKb === 'personal' ? '' : OS.kbCurrentKb });
          var first = ext === 'html' ? '<!doctype html>\n<html lang="zh-CN">\n<head><meta charset="utf-8"><title>' + OS.esc(clean) + '</title></head>\n<body>\n  <h1>' + OS.esc(clean) + '</h1>\n  <p></p>\n</body>\n</html>' : (ext === 'txt' ? clean + '\n\n' : '# ' + clean + '\n\n');
          OS.data.noteBody[id] = { title: clean, tags: [], source: first, backlinks: [] };
          delete ks.collapsed[dir];
          ks.selected = path;
          if (st.scenario.kb === 'empty') st.scenario.kb = 'normal';
          OS.toast('已创建笔记', path + '.' + ext, 'success');
          openNote(id, { pin: true });
        }, { label: '标题', desc: (dir ? '在 ' + dir + ' 下新建笔记：' : '新建一篇 ' + (ext === 'html' ? 'HTML' : ext === 'txt' ? '纯文本' : 'Markdown') + ' 笔记：'), okLabel: '创建' });
      }
      function newFolderIn(dir) {
        OS.showInputDialog('新建文件夹', '', function (name) {
          var clean = name.replace(/[\\/]+/g, '-');
          var fp = dir ? dir + '/' + clean : clean;
          var kb = OS.data.kbs.filter(function (x) { return x.id === OS.kbCurrentKb; })[0];
          kb.folders = kb.folders || [];
          if (!kb.folders.some(function (f) { return f === fp || f.indexOf(fp + '/') === 0; })) kb.folders.push(fp);
          delete ks.collapsed[dir];
          ks.selected = fp;
          OS.toast('已创建文件夹', fp, 'success');
          OS.render();
        }, { label: '名称', desc: dir ? '在 ' + dir + ' 下新建文件夹：' : '新建文件夹：', okLabel: '创建' });
      }
      // 笔记重命名：同步重命名笔记同名附件目录（附件按 noteId 归属，随笔记移动）
      function renameKbNote(n) {
        var oldPath = kbNotePath(n);
        OS.showInputDialog('重命名笔记', n.title, function (v) {
          var clean = v.replace(/[\\/]+/g, '-').replace(/\.(md|txt|html)$/i, '');
          var dir = oldPath.indexOf('/') >= 0 ? oldPath.slice(0, oldPath.lastIndexOf('/')) : '';
          n.title = clean;
          n.path = dir ? dir + '/' + clean : clean;
          var body2 = OS.data.noteBody[n.id];
          if (body2) {
            body2.title = clean;
            if (kbNoteExt(n) === 'md') body2.source = (body2.source || '').replace(/^#\s+.*$/m, '# ' + clean);
          }
          OS.toast('已重命名', oldPath + ' → ' + n.path, 'success');
          OS.render();
        }, { label: '标题', desc: '将「' + n.title + '」重命名为：', okLabel: '重命名' });
      }
      function renameKbFolder(fp) {
        OS.showInputDialog('重命名文件夹', fp.split('/').pop(), function (v) {
          var clean = v.replace(/[\\/]+/g, '-');
          var parent = fp.indexOf('/') >= 0 ? fp.slice(0, fp.lastIndexOf('/')) : '';
          var np = parent ? parent + '/' + clean : clean;
          var kb = OS.data.kbs.filter(function (x) { return x.id === OS.kbCurrentKb; })[0];
          (kb.folders || []).forEach(function (f, i) {
            if (f === fp || f.indexOf(fp + '/') === 0) kb.folders[i] = np + f.slice(fp.length);
          });
          kbNotesOf(kb).forEach(function (n) {
            var p2 = kbNotePath(n);
            if (p2 === fp || p2.indexOf(fp + '/') === 0) {
              n.path = np + p2.slice(fp.length);
              n.title = n.path.split('/').pop();
            }
          });
          if (ks.selected && (ks.selected === fp || ks.selected.indexOf(fp + '/') === 0)) ks.selected = np + ks.selected.slice(fp.length);
          OS.toast('已重命名', fp + ' → ' + np, 'success');
          OS.render();
        }, { label: '名称', desc: '将文件夹「' + fp + '」重命名为：', okLabel: '重命名' });
      }
      function closeTabsForNotes(ids) {
        OS.state.tabs = OS.state.tabs.filter(function (t) {
          if (t.kind === 'note' && ids[t.payload.noteId]) return false;
          if (t.kind === 'attachment') {
            var a = OS.kbAttachmentById(t.payload.attId);
            return a && !ids[a.noteId];
          }
          return true;
        });
        if (!OS.state.tabs.some(function (t) { return t.id === OS.state.activeTab; })) OS.state.activeTab = OS.state.tabs[0] ? OS.state.tabs[0].id : null;
      }
      function deleteKbNote(n) {
        var atts = OS.kbAttachmentsOf(n.id);
        OS.confirm('删除笔记', '确定删除 <b>' + OS.esc(kbNotePath(n)) + '.' + kbNoteExt(n) + '</b> 吗？' + (atts.length ? '其同名附件目录中的 ' + atts.length + ' 个附件将一并删除。' : '') + '此操作不可恢复。', function () {
          OS.data.attachments = (OS.data.attachments || []).filter(function (a) { return a.noteId !== n.id; });
          OS.data.notes = OS.data.notes.filter(function (x) { return x.id !== n.id; });
          delete OS.data.noteBody[n.id];
          if (ks.selected === kbNotePath(n)) ks.selected = null;
          if (OS.kbCurrent === n.id) OS.kbCurrent = OS.data.notes[0] ? OS.data.notes[0].id : null;
          var ids = {}; ids[n.id] = true;
          closeTabsForNotes(ids);
          OS.toast('已删除笔记及附件', n.title, 'warn');
          OS.render();
        }, '删除', true);
      }
      function deleteKbFolder(fp) {
        var kb = OS.data.kbs.filter(function (x) { return x.id === OS.kbCurrentKb; })[0];
        var victims = kbNotesOf(kb).filter(function (n) { var p2 = kbNotePath(n); return n.path ? (p2 === fp || p2.indexOf(fp + '/') === 0) : false; });
        OS.confirm('删除文件夹', '确定删除 <b>' + OS.esc(fp) + '</b> 吗？' + (victims.length ? '其下 ' + victims.length + ' 篇笔记及其附件将一并删除。' : ''), function () {
          var ids = {};
          victims.forEach(function (n) { ids[n.id] = true; delete OS.data.noteBody[n.id]; });
          OS.data.attachments = (OS.data.attachments || []).filter(function (a) { return !ids[a.noteId]; });
          OS.data.notes = OS.data.notes.filter(function (n) { return !ids[n.id]; });
          kb.folders = (kb.folders || []).filter(function (f) { return f !== fp && f.indexOf(fp + '/') !== 0; });
          closeTabsForNotes(ids);
          if (ks.selected && (ks.selected === fp || ks.selected.indexOf(fp + '/') === 0)) ks.selected = null;
          OS.toast('已删除文件夹', fp, 'warn');
          OS.render();
        }, '删除', true);
      }
      function addAttachmentsTo(noteId, dirHint) {
        var note = OS.kbNoteById(noteId);
        if (!note) return;
        OS.showInputDialog('添加附件', '', function (v) {
          var names = v.split(/[;,，；\n]+/).map(function (x) { return x.trim(); }).filter(Boolean);
          if (!names.length) return;
          names.forEach(function (name) { OS.kbAddAttachment(noteId, name); });
          var nb = OS.data.noteBody[noteId];
          if (nb && kbNoteExt(note) === 'md') {
            names.forEach(function (name) {
              var ref = '![[' + name + ']]';
              if ((nb.source || '').indexOf(ref) < 0) nb.source = (nb.source || '') + '\n\n' + ref;
            });
          }
          OS.toast('已添加附件', names.length + ' 个 · 存放于 ' + OS.kbAttachDir(note) + '/', 'success');
          OS.render();
        }, { label: '文件名', desc: '添加到「' + note.title + '」的同名附件目录（' + OS.kbAttachDir(note) + '/），多个用分号分隔：', okLabel: '添加' });
      }
      function kbToolbar() {
        return '<div class="git-toolbar-side kb-toolbar">' +
          '<button class="icon-btn" data-kb-act="new-kb" title="新建知识库" aria-label="新建知识库">' + OS.icon('folder-plus', 'ico-sm') + '</button>' +
          '<button class="icon-btn" data-kb-act="refresh" title="刷新" aria-label="刷新">' + OS.icon('refresh-cw', 'ico-sm') + '</button>' +
          '</div>';
      }
      function kbHasCollapsedTree() {
        return Object.keys(ks.collapsed || {}).some(function (k) { return ks.collapsed[k]; });
      }
      function kbToggleFold() {
        if (kbHasCollapsedTree()) { ks.collapsed = {}; }
        else {
          ks.collapsed = {};
          var tr = kbBuildTree(OS.data.kbs.filter(function (x) { return x.id === OS.kbCurrentKb; })[0] || OS.data.kbs[0]);
          (function walk(node) {
            kbSortChildren(node).forEach(function (k) {
              var c = node.children[k];
              if (c.dir) { ks.collapsed[c.path] = true; walk(c); }
            });
          })(tr);
        }
        OS.render();
      }
      function kbRenameCurrentKb() {
        var kbSel = OS.data.kbs.filter(function (x) { return x.id === OS.kbCurrentKb; })[0] || OS.data.kbs[0];
        if (!kbSel) return;
        OS.showInputDialog('重命名知识库', kbSel.name, function (v) {
          kbSel.name = v;
          OS.toast('已重命名知识库', v, 'success');
          OS.render();
        }, { label: '名称', desc: '将知识库重命名为：', okLabel: '重命名' });
      }
      function bindToolbar() {
        OS.$$('[data-kb-act]', body).forEach(function (b) {
          b.addEventListener('click', function (e) {
            e.stopPropagation();
            var act = b.dataset.kbAct;
            if (act === 'new-kb') {
              OS.showInputDialog('新建知识库', '', function (name) {
                var kb = { id: 'kb-' + Date.now(), name: name, folders: [] };
                OS.data.kbs.push(kb);
                OS.kbCurrentKb = kb.id;
                OS.kbLevel = 'notes';
                OS.kbState.selected = null;
                OS.toast('已创建知识库', name, 'success');
                OS.render();
              }, { label: '名称', desc: '为该知识库起一个名称：', okLabel: '创建' });
            } else if (act === 'new-note') {
              newNoteIn('', b.dataset.kbExt || 'md');
            } else if (act === 'new-folder') {
              newFolderIn('');
            } else if (act === 'refresh') {
              OS.toast('已刷新', '知识库索引已更新', 'info');
            } else if (act === 'collapse-all') {
              kbToggleFold();
            } else if (act === 'expand-all') {
              ks.collapsed = {};
              OS.render();
            } else if (act === 'add-attachment') {
              OS.openKbAttachments(null);
            } else if (act === 'more') {
              var r = b.getBoundingClientRect();
              OS.showMenu(r.right - 200, r.bottom + 2, [
                { label: '新建笔记', icon: 'file-plus', run: function () { newNoteIn('', 'md'); } },
                { label: '新建文件夹', icon: 'folder-plus', run: function () { newFolderIn(''); } },
                { sep: true },
                { label: '重命名知识库…', icon: 'pencil', run: function () { kbRenameCurrentKb(); } },
                { sep: true },
                { label: '重建索引', icon: 'refresh-cw', run: function () { OS.toast('重建索引', '知识库索引已重建（演示）', 'success'); } }
              ]);
            }
          });
        });
      }
      if (st.scenario.kb === 'empty') {
        body.innerHTML = '<div class="empty-state"><strong>知识库为空</strong><p>还没有知识库，新建一个开始记录。</p><button class="btn btn-sm" id="kb-new">新建知识库</button></div>';
        body.querySelector('#kb-new').addEventListener('click', function () { OS.toast('新建知识库', '演示原型中略过'); });
        return;
      }
      if (OS.kbLevel === 'list') {
        var kbRows = OS.data.kbs.map(function (kb) {
          var count = kbNotesOf(kb).length;
          return '<div class="card"><button class="kb-row" data-kb-enter="' + OS.esc(kb.id) + '">' + OS.icon('book-open', 'ico-sm') +
            '<span style="flex:1;font-weight:500;color:var(--fg)">' + OS.esc(kb.name) + '</span><span class="meta">' + count + ' 篇</span>' + OS.icon('chevron-right', 'ico-sm') + '</button></div>';
        }).join('');
        body.innerHTML = kbToolbar() + '<div class="kb-pad">' + kbRows + '</div>';
        bindToolbar();
        OS.$$('[data-kb-enter]', body).forEach(function (b) {
          b.addEventListener('click', function () {
            OS.kbCurrentKb = b.dataset.kbEnter;
            OS.kbLevel = 'notes';
            ks.selected = null;
            OS.render();
          });
        });
        return;
      }
      var kb = OS.data.kbs.filter(function (x) { return x.id === OS.kbCurrentKb; })[0] || OS.data.kbs[0];
      var kbTree = kbBuildTree(kb);
      function renderKbNode(node, depth) {
        var out = '';
        kbSortChildren(node).forEach(function (k) {
          var c = node.children[k];
          if (c.dir) {
            var open = !ks.collapsed[c.path];
            var sel = ks.selected === c.path;
            out += '<button class="tree-row tree-dir kb-tree-row' + (open ? ' is-open' : '') + (sel ? ' is-selected' : '') + '" role="treeitem" aria-expanded="' + open + '" data-kb-folder="' + OS.esc(c.path) + '" title="' + OS.esc(c.path) + '" style="padding-left:' + OS.treeIndent(depth) + 'px">' +
              '<span class="tree-arrow' + (open ? ' is-open' : '') + '" data-kb-arrow="1">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
              '<span class="tree-ico">' + OS.folderIcon('normal') + '</span>' +
              '<span class="name">' + OS.esc(c.name) + '</span></button>';
            if (open) out += renderKbNode(c, depth + 1);
          } else {
            var n = c.note;
            var ext = kbNoteExt(n);
            var nSel = ks.selected ? ks.selected === c.path : OS.kbCurrent === n.id;
            var attCount = (OS.kbAttachmentsOf(n.id) || []).length;
            var extBadge = ext !== 'md' ? '<span class="kb-ext-pill">' + ext.toUpperCase() + '</span>' : '';
            var attDot = attCount ? '<span class="kb-att-count" title="附件 ' + attCount + ' 个">' + OS.icon('paperclip', 'ico-sm') + attCount + '</span>' : '';
            out += '<button class="tree-row tree-file kb-tree-row' + (nSel ? ' is-selected' : '') + '" role="treeitem" data-kb-note="' + OS.esc(n.id) + '" data-kb-path="' + OS.esc(c.path) + '" title="' + OS.esc(c.path + '.' + ext) + '" style="padding-left:' + OS.treeIndent(depth) + 'px">' +
              '<span class="tree-arrow is-leaf" aria-hidden="true">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
              '<span class="tree-ico">' + OS.fileIcon(n.title + '.' + ext) + '</span>' +
              '<span class="name">' + OS.esc(n.title) + '</span>' + extBadge + attDot + '</button>';
          }
        });
        return out;
      }
      var treeHtml = renderKbNode(kbTree, 0);
      var folded = kbHasCollapsedTree();
      body.innerHTML = '<div class="kb-nav-row"><button class="icon-btn" id="kb-back" title="返回知识库列表" aria-label="返回知识库列表">' + OS.icon('arrow-left', 'ico-sm') + '</button><span class="kb-nav-title">' + OS.esc(kb.name) + '</span><span class="grow"></span>' +
        '<button class="icon-btn" data-kb-act="new-note" data-kb-ext="md" title="新建笔记" aria-label="新建笔记">' + OS.icon('file-plus', 'ico-sm') + '</button>' +
        '<button class="icon-btn" data-kb-act="new-folder" title="新建文件夹" aria-label="新建文件夹">' + OS.icon('folder-plus', 'ico-sm') + '</button>' +
        '<button class="icon-btn" data-kb-act="collapse-all" title="' + (folded ? '展开全部' : '折叠全部') + '" aria-label="' + (folded ? '展开全部' : '折叠全部') + '">' + OS.icon(folded ? 'expand-all' : 'collapse-all', 'ico-sm') + '</button>' +
        '<button class="icon-btn" data-kb-act="more" title="更多操作" aria-label="更多操作">' + OS.icon('ellipsis', 'ico-sm') + '</button></div>' +
        '<div class="kb-pad kb-tree-pad">' + (treeHtml ? '<div class="tree kb-tree" role="tree" aria-label="知识库笔记">' + treeHtml + '</div>' : '<div class="empty-state" style="padding:16px 8px">还没有笔记，点击上方按钮新建笔记。</div>') + '</div>';
      bindToolbar();
      body.querySelector('#kb-back').addEventListener('click', function () { OS.kbLevel = 'list'; OS.render(); });
      // 文件夹：单击折叠 / 双击展开，右键菜单
      OS.$$('[data-kb-folder]', body).forEach(function (b) {
        var fp = b.dataset.kbFolder;
        b.addEventListener('click', function (e) {
          if (e.target.closest('[data-kb-arrow]')) {
            ks.collapsed[fp] = !ks.collapsed[fp];
            ks.selected = fp;
            OS.render();
            return;
          }
          ks.selected = fp;
          OS.render();
        });
        b.addEventListener('dblclick', function (e) {
          if (e.target.closest('[data-kb-arrow]')) return;
          ks.collapsed[fp] = !ks.collapsed[fp];
          OS.render();
        });
        b.addEventListener('contextmenu', function (e) {
          e.preventDefault();
          ks.selected = fp;
          OS.showMenu(e.clientX, e.clientY, [
            { title: fp },
            { label: '新建笔记', icon: 'file-plus', run: function () { newNoteIn(fp, 'md'); } },
            { label: '新建纯文本', icon: 'file-text', run: function () { newNoteIn(fp, 'txt'); } },
            { label: '新建 HTML 笔记', icon: 'file-html', run: function () { newNoteIn(fp, 'html'); } },
            { label: '新建文件夹', icon: 'folder-plus', run: function () { newFolderIn(fp); } },
            { sep: true },
            { label: '重命名…', icon: 'pencil', run: function () { renameKbFolder(fp); } },
            { label: '删除', icon: 'trash', run: function () { deleteKbFolder(fp); } },
            { sep: true },
            { label: '在此文件夹中打开', icon: 'folder-open', run: function () { OS.toast('打开文件夹', fp + '（演示）', 'info'); } }
          ]);
        });
      });
      // 笔记：单击临时标签、双击固定标签；右键菜单
      OS.$$('[data-kb-note]', body).forEach(function (b) {
        var id = b.dataset.kbNote;
        var n = OS.data.notes.filter(function (x) { return x.id === id; })[0];
        if (!n) return;
        b.addEventListener('click', function () {
          ks.selected = kbNotePath(n);
          openNote(id);
        });
        b.addEventListener('dblclick', function () {
          ks.selected = kbNotePath(n);
          openNote(id, { pin: true });
        });
        b.addEventListener('contextmenu', function (e) {
          e.preventDefault();
          ks.selected = kbNotePath(n);
          var attCount = OS.kbAttachmentsOf(n.id).length;
          OS.showMenu(e.clientX, e.clientY, [
            { title: n.title + '.' + kbNoteExt(n) },
            { label: '打开', icon: 'external-link', run: function () { openNote(id, { pin: true }); } },
            { label: '添加附件…', icon: 'paperclip', run: function () { addAttachmentsTo(n.id); } },
            { label: '管理附件（' + attCount + '）…', icon: 'file-archive', run: function () { OS.openKbAttachments(n.id); } },
            { sep: true },
            { label: '重命名…', icon: 'pencil', run: function () { renameKbNote(n); } },
            { label: '复制路径', icon: 'copy', run: function () { OS.copyText(kbNotePath(n) + '.' + kbNoteExt(n)); } },
            { label: '在文件管理器中显示', icon: 'folder-open', run: function () { OS.toast('在文件管理器中显示', (OS.kbAttachDir(n) ? OS.kbAttachDir(n) + '/' : '') + kbNoteFileTitle(n), 'info'); } },
            { sep: true },
            { label: '删除', icon: 'trash', run: function () { deleteKbNote(n); } }
          ]);
        });
      });
    }
  };

  // ===== 数据库侧栏面板（逻辑在 views/db.js）=====
  OS.panels.db = {
    title: '数据库',
    get headActions() { return OS.dbPanel ? OS.dbPanel.headActions : ''; },
    bind: function () { if (OS.dbPanel && OS.dbPanel.bind) OS.dbPanel.bind(); },
    render: function (body) { if (OS.dbPanel) OS.dbPanel.render(body); }
  };

  // ===== 连接侧栏面板（逻辑在 views/connections.js）=====
  OS.panels.connections = {
    title: '连接',
    get headActions() { return OS.connPanel ? OS.connPanel.headActions : ''; },
    render: function (body) { if (OS.connPanel) OS.connPanel.render(body); }
  };

  OS.openPreview = function (name, opts) {
    var map = { 'README.md': 'index', '订单超时关闭方案.md': 'order-timeout' };
    var id = map[name] || 'index';
    OS.openTab({ id: 'preview:' + id, label: name, kind: 'preview', payload: { noteId: id } }, opts || { preview: false });
  };
})();
