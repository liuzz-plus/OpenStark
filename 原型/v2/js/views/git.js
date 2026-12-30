// Git 视图：IDEA 风格整页变更（并排/统一 Diff、hunk 导航、文件切换计数、日志图、提交详情）
(function () {
  var OS = window.OS;
  OS.gitView = OS.gitView || { mode: 'changes', diffStyle: 'split', collapsedHunks: {}, currentFile: null, hunkIndex: -1, selectedLogCommit: null, logFilter: '', ignoreWhitespace: false, wordHl: true, splitRatio: 0.5, hunkEdgeArmed: false, scope: { type: 'worktree' } };

  function esc(s) { return OS.esc(s); }

  function langOfFile(file) {
    var f = (file || '').toLowerCase();
    if (/\.java$/.test(f)) return 'Java';
    if (/\.xml$/.test(f)) return 'XML';
    if (/\.html?$/.test(f)) return 'HTML';
    if (/\.md$/.test(f)) return 'Markdown';
    return 'Text';
  }
  function fileKey(file) { return (file || '').split('/').pop(); }
  function hashOf(file) {
    var f = fileKey(file);
    if (f === 'pom.xml') return '9d65658c';
    if (f === 'application.yml') return 'a72e536';
    return 'a72e536';
  }

  function renderFileDiff(file, scope) {
    var g = OS.data.git;
    var sc = scope || commitScope();
    if (sc) {
      var cdiff = (g.commitDiffs && g.commitDiffs[sc.hash]) || {};
      if (cdiff[file]) return cdiff[file];
      // 回退：同名文件/当前演示差异
      var base = (file || '').split('/').pop();
      var hitKey = Object.keys(cdiff).filter(function (k) { return k.split('/').pop() === base; })[0];
      if (hitKey) return cdiff[hitKey];
      return [];
    }
    if (g.diffs && g.diffs[file]) return g.diffs[file];
    if (file === 'src/main/java/com/acme/order/OrderService.java') return g.diff;
    if (file === 'pom.xml') return g.diffs['pom.xml'] || [];
    return g.diffs && g.diffs['web/index.html'] || [];
  }

  // 词级内联差异：对 del/add 同行文本找公共前后缀并高亮中间差异；可选按字符片段做语法高亮
  function diffTokens(oldText, newText) {
    var pre = 0;
    while (pre < oldText.length && pre < newText.length && oldText[pre] === newText[pre]) pre++;
    var suf = 0;
    while (suf < oldText.length - pre && suf < newText.length - pre && oldText[oldText.length - 1 - suf] === newText[newText.length - 1 - suf]) suf++;
    return {
      pre: oldText.slice(0, pre),
      suf: oldText.slice(oldText.length - suf),
      oldMid: oldText.slice(pre, oldText.length - suf),
      newMid: newText.slice(pre, newText.length - suf)
    };
  }
  function wordDiff(oldText, newText) {
    var d = diffTokens(oldText, newText);
    return {
      old: esc(d.pre) + (d.oldMid ? '<span class="wd-chg wd-del">' + esc(d.oldMid) + '</span>' : '') + esc(d.suf),
      new: esc(d.pre) + (d.newMid ? '<span class="wd-chg wd-add">' + esc(d.newMid) + '</span>' : '') + esc(d.suf)
    };
  }
  // 带语法高亮的词级 diff：按公共前后缀切成 3 段分别 token 化
  function wordDiffRich(oldText, newText, lang) {
    var tk = OS.tokenize || esc;
    var d = diffTokens(oldText, newText);
    var hlOn = OS.gitView.wordHl !== false;
    return {
      old: tk(d.pre, lang) + (d.oldMid ? '<span class="wd-chg wd-del' + (hlOn ? '' : ' wd-off') + '">' + tk(d.oldMid, lang) + '</span>' : '') + tk(d.suf, lang),
      new: tk(d.pre, lang) + (d.newMid ? '<span class="wd-chg wd-add' + (hlOn ? '' : ' wd-off') + '">' + tk(d.newMid, lang) + '</span>' : '') + tk(d.suf, lang)
    };
  }

  function hunkInfo(rows) {
    var hunks = [];
    rows.forEach(function (r, i) { if (r.type === 'hunk') hunks.push(i); });
    return hunks;
  }
  // 每个 hunk 的变更行数（用于「N 行改动」统计）
  function hunkChanges(rows, start) {
    var n = 0;
    for (var i = start + 1; i < rows.length && rows[i].type !== 'hunk'; i++) {
      if (rows[i].type === 'add' || rows[i].type === 'del' || rows[i].type === 'mod') n++;
    }
    return n;
  }

  var readonlyDiffCtx = false;
  function diffWritable() { return isWorktreeScope() && !readonlyDiffCtx; }

  function diffChevronRow(hIdx, collapsed, changes, split) {
    var rb = diffWritable() ? '<button class="hunk-rb" data-rb-hunk="' + hIdx + '" title="回滚此差异块" aria-label="回滚此差异块">' + OS.icon('rotate-ccw', 'ico-sm') + '</button>' : '';
    if (split) {
      return '<div class="diff-line hunk hunk-toggle hunk-split" data-hunk="' + hIdx + '">' +
        '<div class="hunk-side"><span class="hunk-chev">' + (collapsed ? '▸' : '▾') + '</span><span class="hunk-row">' + changes + ' 行改动</span><span class="hunk-fill" aria-hidden="true"></span>' + rb + '</div>' +
        '<div class="hunk-side"><span class="hunk-chev">' + (collapsed ? '▸' : '▾') + '</span><span class="hunk-row">' + changes + ' 行改动</span><span class="hunk-fill" aria-hidden="true"></span></div>' +
        '</div>';
    }
    return '<div class="diff-line hunk hunk-toggle" data-hunk="' + hIdx + '">' +
      '<span class="hunk-chev">' + (collapsed ? '▸' : '▾') + '</span>' +
      '<span class="hunk-row">' + changes + ' 行改动</span>' +
      '<span class="hunk-fill" aria-hidden="true"></span>' + rb + '</div>';
  }

  function editableAttr(rLine) {
    if (!diffWritable()) return '';
    return rLine == null ? '' : ' contenteditable="true" spellcheck="false" data-edit-r="' + rLine + '"';
  }
  function rowRbBtn(rawIdx, lineNo, labelNo) {
    if (!diffWritable() || lineNo == null) return '';
    return '<button type="button" class="diff-rb" data-rb-row="' + rawIdx + '" data-rb-line="' + (labelNo == null ? lineNo : labelNo) + '" title="回滚此行更改" aria-label="回滚此行更改">' + OS.icon('rotate-ccw', 'ico-sm') + '</button>';
  }

  function renderSplit(rows, file, collapseStore) {
    var lang = langOfFile(file || OS.gitView.currentFile);
    var coll = collapseStore || OS.gitView.collapsedHunks;
    var out = '';
    var i = 0;
    var hunks = hunkInfo(rows);
    var hIdx = -1;
    while (i < rows.length) {
      var r = rows[i];
      if (r.type === 'hunk') {
        hIdx++;
        var collapsed = !!coll[hIdx];
        var ch = hunkChanges(rows, i);
        out += diffChevronRow(hIdx, collapsed, ch, true);
        i++;
        if (collapsed) { while (i < rows.length && rows[i].type !== 'hunk') i++; continue; }
        continue;
      }
      if (r.type === 'del' && rows[i + 1] && rows[i + 1].type === 'add') {
        var add = rows[i + 1];
        var d = wordDiffRich(r.text, add.text, lang);
        out += '<div class="diff-split-row">' +
          '<div class="diff-side del" data-drow="' + i + '"><span class="nl">' + (r.l || '') + '</span><span class="sign">−</span><span class="txt">' + d.old + '</span></div>' +
          '<div class="diff-side add" data-drow="' + (i + 1) + '">' + rowRbBtn(i + 1, add.r, add.r) + '<span class="nl">' + (add.r || '') + '</span><span class="sign">+</span><span class="txt"' + editableAttr(add.r) + '>' + d.new + '</span></div></div>';
        i += 2;
        continue;
      }
      if (r.type === 'add') {
        out += '<div class="diff-split-row"><div class="diff-side empty"></div>' +
          '<div class="diff-side add" data-drow="' + i + '">' + rowRbBtn(i, r.r, r.r) + '<span class="nl">' + (r.r || '') + '</span><span class="sign">+</span><span class="txt"' + editableAttr(r.r) + '>' + (OS.tokenize ? OS.tokenize(r.text, lang) : esc(r.text)) + '</span></div></div>';
        i++; continue;
      }
      if (r.type === 'del') {
        out += '<div class="diff-split-row">' +
          '<div class="diff-side del" data-drow="' + i + '">' + rowRbBtn(i, r.l, r.l) + '<span class="nl">' + (r.l || '') + '</span><span class="sign">−</span><span class="txt">' + (OS.tokenize ? OS.tokenize(r.text, lang) : esc(r.text)) + '</span></div><div class="diff-side empty"></div></div>';
        i++; continue;
      }
      if (r.type === 'mod') {
        var mt = OS.tokenize ? OS.tokenize(r.text, lang) : esc(r.text);
        out += '<div class="diff-split-row">' +
          '<div class="diff-side mod" data-drow="' + i + '"><span class="nl">' + (r.l || '') + ' »</span><span class="sign">±</span><span class="txt">' + mt + '</span></div>' +
          '<div class="diff-side mod" data-drow="' + i + '">' + rowRbBtn(i, r.r, r.r) + '<span class="nl">' + (r.r || '') + '</span><span class="sign">±</span><span class="txt"' + editableAttr(r.r) + '>' + mt + '</span></div></div>';
        i++; continue;
      }
      var ct = OS.tokenize ? OS.tokenize(r.text, lang) : esc(r.text);
      out += '<div class="diff-split-row">' +
        '<div class="diff-side ctx"><span class="nl">' + (r.l || '') + '</span><span class="sign"></span><span class="txt">' + ct + '</span></div>' +
        '<div class="diff-side ctx">' + '<span class="nl">' + (r.r || '') + '</span><span class="sign"></span><span class="txt"' + editableAttr(r.r) + '>' + ct + '</span></div></div>';
      i++;
    }
    return out;
  }

  function renderUnified(rows, file, collapseStore) {
    var lang = langOfFile(file || OS.gitView.currentFile);
    var coll = collapseStore || OS.gitView.collapsedHunks;
    var out = '';
    var hunks = hunkInfo(rows);
    var i = 0;
    var hIdx = -1;
    while (i < rows.length) {
      var r = rows[i];
      if (r.type === 'hunk') {
        hIdx++;
        var collapsed = !!coll[hIdx];
        var ch = hunkChanges(rows, i);
        out += diffChevronRow(hIdx, collapsed, ch, false);
        i++;
        if (collapsed) { while (i < rows.length && rows[i].type !== 'hunk') i++; continue; }
        continue;
      }
      if (r.type === 'conflict') {
        out += '<div class="conflict-box">' +
          '<div class="diff-line del conflict-orig"><span class="nol">' + r.l + '</span><span class="nol"></span><span class="sign">−</span><span class="txt"><span class="conflict-mark">当前 HEAD</span> ' + esc(r.ours) + '</span></div>' +
          '<div class="diff-line add conflict-mine"><span class="nol"></span><span class="nol">' + r.r + '</span><span class="sign">+</span><span class="txt"><span class="conflict-mark">传入</span> ' + esc(r.theirs) + '</span></div>' +
          '<div class="conflict-actions"><button class="btn btn-sm" data-resolve="ours">接受当前</button><button class="btn btn-sm" data-resolve="theirs">接受传入</button><button class="btn btn-sm" data-resolve="both">保留双方</button></div></div>';
        i++; continue;
      }
      var cls = r.type;
      var sign = cls === 'add' ? '+' : cls === 'del' ? '−' : cls === 'mod' ? '±' : '';
      var txt = OS.tokenize ? OS.tokenize(r.text, lang) : esc(r.text);
      var rb = cls === 'add' || cls === 'del' || cls === 'mod' ? rowRbBtn(i, r.r != null ? r.r : r.l, r.r != null ? r.r : r.l) : '';
      var editAttr = cls === 'del' ? '' : editableAttr(r.r);
      out += '<div class="diff-line ' + cls + '" data-drow="' + i + '"><span class="nol">' + (r.l == null ? '' : r.l) + '</span><span class="nol">' + (r.r == null ? '' : r.r) + '</span><span class="sign">' + sign + '</span><span class="txt"' + editAttr + '>' + txt + '</span>' + rb + '</div>';
      i++;
    }
    return out;
  }

  function diffStats(rows) {
    var changes = 0, moved = 0, hunks = 0;
    rows.forEach(function (r) {
      if (r.type === 'hunk') hunks++;
      else if (r.type === 'add' || r.type === 'del' || r.type === 'mod') changes++;
    });
    return { changes: changes, hunks: hunks, moved: 0 };
  }

  // 「忽略空白差异」与「高亮单词」开关的状态
  function diffPreprocess(rows) {
    var gv = OS.gitView;
    var out = [];
    rows.forEach(function (r) {
      if (gv.ignoreWhitespace && (r.type === 'del' || r.type === 'add') && r.text != null) {
        r = Object.assign({}, r, { text: r.text.replace(/\s+/g, ' ') });
      }
      if (gv.ignoreWhitespace && r.type === 'ctx' && r.text != null) r = Object.assign({}, r, { text: r.text.replace(/\s+/g, ' ') });
      out.push(r);
    });
    if (gv.ignoreWhitespace) {
      // 编辑后相邻相同的 del/add 折叠为 ctx
      for (var i = 0; i < out.length - 1; i++) {
        if (out[i].type === 'del' && out[i + 1].type === 'add' && out[i].text.trim() === out[i + 1].text.trim()) {
          out[i] = { type: 'ctx', l: out[i].l, r: out[i + 1].r, text: out[i].text };
          out.splice(i + 1, 1);
        }
      }
    }
    return out;
  }

  function changesPane(tab, sc, g) {
    readonlyDiffCtx = false;
    var cscope = commitScope();
    var ordered = cscope
      ? (cscope.files || []).map(function (f) { return { file: f, name: f.split('/').pop() }; })
      : (OS.gitOrderedChanges ? OS.gitOrderedChanges() : g.changes);
    var curFile = cscope ? (cscope.currentFile || ordered[0] && ordered[0].file) : (tab.payload.file || OS.gitView.currentFile || ordered[0] && ordered[0].file);
    if (!cscope) OS.gitView.currentFile = curFile;
    if (!cscope && sc === 'loading') return '<div class="empty-state" style="flex:1"><span class="spinner" style="display:inline-block;margin-bottom:10px"></span><strong>正在刷新…</strong><p>读取工作区状态与差异</p></div>';
    if (!cscope && sc === 'empty') return '<div class="empty-state" style="flex:1">' + OS.icon('circle-check', 'ico') + '<strong>工作区干净</strong><p>没有待提交的更改，切换分支或继续编辑文件。</p><button class="btn btn-sm" id="git-empty-log">查看日志</button></div>';
    if (!cscope && sc === 'conflict') {
      return '<div class="banner danger" style="margin:8px 10px 0;flex:none">' + OS.icon('triangle-alert', 'ico-sm') +
        '<span class="grow">合并冲突：OrderService.java · 冲突未解决</span>' +
        '<button class="btn btn-sm" id="git-abort">中止合并</button><button class="btn btn-sm btn-primary" id="git-continue" disabled>继续合并</button></div>' +
        '<div class="diff-wrap" id="diff-wrap"><div class="diff-rows">' + renderUnified(g.conflict) + '</div></div>';
    }
    if (!ordered.length) return '<div class="empty-state" style="flex:1">' + OS.icon('circle-check', 'ico') + '<strong>工作区干净</strong><p>没有待提交的更改。</p></div>';
    if (!curFile || !ordered.some(function (c) { return c.file === curFile; })) {
      curFile = ordered[0].file;
      if (cscope) cscope.currentFile = curFile; else OS.gitView.currentFile = curFile;
    }
    var scopeBar = cscope
      ? '<div class="diff-scope-bar" id="diff-scope-bar">' +
        '<span class="dsb-tag">' + OS.icon('list-tree', 'ico-sm') + '提交范围</span>' +
        '<span class="dsb-hash">' + esc(cscope.hash) + '</span>' +
        '<span class="dsb-subject" title="' + esc(cscope.subject) + '">' + esc(cscope.subject) + '</span>' +
        '<span class="dsb-compare">比较 ' + esc(cscope.parent || '空树') + ' → ' + esc(cscope.hash) + (cscope.merge ? '（第一父提交）' : '') + '</span>' +
        '<span class="grow"></span>' +
        '<button class="btn btn-sm" data-scope-back="worktree" title="返回当前分支的工作区变更">返回工作区变更</button>' +
        '<button class="btn btn-sm btn-ghost" data-scope-back="log" title="返回提交历史">返回日志</button>' +
        '</div>'
      : '';
    var rawRows = renderFileDiff(curFile, cscope);
    var rows = diffPreprocess(rawRows);
    var totalHunks = hunkInfo(rows).length;
    if ((OS.gitView.hunkIndex || 0) >= totalHunks) OS.gitView.hunkIndex = totalHunks ? totalHunks - 1 : -1;
    var stats = diffStats(rows);
    var idx = ordered.findIndex(function (c) { return c.file === curFile; });
    var findex = idx + 1;
    var split = OS.gitView.diffStyle === 'split';
    // IDEA 风格：顶部紧排一行工具栏（导航、忽略空白、高亮单词、并排/统一、设置），无单独文件头
    var toolbar2 = '<div class="git-diff-toolbar git-diff-idea">' +
      '<button class="icon-btn" title="上一个差异块" aria-label="上一个差异块" data-gact="prev-hunk">' + OS.icon('arrow-up', 'ico-sm') + '</button>' +
      '<button class="icon-btn" title="下一个差异块" aria-label="下一个差异块" data-gact="next-hunk">' + OS.icon('arrow-down', 'ico-sm') + '</button>' +
      '<button class="icon-btn" title="打开文件" aria-label="打开文件" data-gact="open-file">' + OS.icon('pencil', 'ico-sm') + '</button>' +
      '<span class="git-sep"></span>' +
      '<button class="icon-btn" title="上一个文件" aria-label="上一个文件" data-gact="prev-file">' + OS.icon('arrow-left', 'ico-sm') + '</button>' +
      '<button class="icon-btn" title="下一个文件" aria-label="下一个文件" data-gact="next-file">' + OS.icon('arrow-right', 'ico-sm') + '</button>' +
      '<span class="git-file-count">' + findex + '/' + ordered.length + ' 个文件</span>' +
      '<span class="git-sep"></span>' +
      '<button class="diff-opt" data-gact="toggle-ws" aria-pressed="' + !!OS.gitView.ignoreWhitespace + '" title="忽略空白差异">忽略空白</button>' +
      '<button class="diff-opt" data-gact="toggle-word-hl" aria-pressed="' + (OS.gitView.wordHl !== false) + '" title="高亮单词级差异">高亮单词</button>' +
      '<span class="git-sep"></span>' +
      '<button class="icon-btn" title="并排视图（左右分栏）" aria-label="并排视图" data-gstyle="split" aria-pressed="' + split + '">' + OS.icon('diff-split', 'ico-sm') + '</button>' +
      '<button class="icon-btn" title="统一视图（单栏）" aria-label="统一视图" data-gstyle="unified" aria-pressed="' + !split + '">' + OS.icon('diff-unified', 'ico-sm') + '</button>' +
      '<button class="icon-btn" title="展开全部差异块" aria-label="展开全部差异块" data-gact="expand-hunks">' + OS.icon('expand-all', 'ico-sm') + '</button>' +
      '<button class="icon-btn" title="折叠全部差异块" aria-label="折叠全部差异块" data-gact="collapse-hunks">' + OS.icon('collapse-all', 'ico-sm') + '</button>' +
      '<span class="grow"></span>' +
      '<span class="git-diff-stat">' + stats.changes + ' 处差异</span>' +
      (cscope ? '' : '<button class="icon-btn diff-rollback-btn" title="回滚此文件的更改" aria-label="回滚此文件的更改" data-gact="rollback-file">' + OS.icon('rotate-ccw', 'ico-sm') + '</button>') +
      '</div>';
    // IDEA 风格双栏头：左侧 hash + 路径，右侧 当前版本（带勾选框）
    var leftHash = cscope ? (cscope.parent || '∅') : hashOf(curFile);
    var rightIcon = cscope ? OS.icon('git-branch', 'ico-sm') : OS.icon('square-pen', 'ico-sm');
    var rightLabel = cscope ? cscope.hash : '当前版本';
    var head = split
      ? '<div class="diff-head diff-head-split diff-head-idea"><div class="side-l"><span class="dfh-hash">' + esc(leftHash) + '</span><span class="dfh-path" title="' + esc(curFile) + '">' + esc(curFile) + '</span></div><div class="side-r">' + rightIcon + '<span>' + esc(rightLabel) + '</span></div></div>'
      : '<div class="diff-head diff-head-idea"><div class="side-l"><span class="dfh-hash">' + esc(leftHash) + '</span><span class="dfh-path" title="' + esc(curFile) + '">' + esc(curFile) + '</span></div><div class="side-r">' + rightIcon + '<span>' + esc(rightLabel) + '</span></div></div>';
    var body = split ? renderSplit(rows) : renderUnified(rows);
    var wrapEl = '<div class="diff-wrap" id="diff-wrap"><div class="diff-rows' + (split ? ' diff-rows-split' : '') + '">' + body + '</div></div>';
    if (split) {
      var pct = Math.round((OS.gitView.splitRatio || 0.5) * 1000) / 10;
      return scopeBar + toolbar2 + '<div class="diff-split-stage" id="diff-split-stage" style="--split-left:' + pct + '%">' + head +
        '<div class="diff-split-resizer" id="diff-split-resizer" role="separator" aria-orientation="vertical" aria-label="拖动调整并排宽度" title="拖动调整左右宽度，双击恢复均匀"></div>' + wrapEl + '</div>';
    }
    return scopeBar + toolbar2 + head + wrapEl;
  }

  function stashDiffHead(s, file, split) {
    if (split) {
      return '<div class="diff-head diff-head-split diff-head-idea"><div class="side-l"><span class="dfh-hash">' + esc(s.base || '∅') + '</span><span class="dfh-path" title="' + esc(file) + '">' + esc(file) + '</span></div><div class="side-r">' + OS.icon('file-archive', 'ico-sm') + '<span>' + esc(s.id) + '</span></div></div>';
    }
    return '<div class="diff-head diff-head-idea"><div class="side-l"><span class="dfh-hash">' + esc(s.base || '∅') + '</span><span class="dfh-path" title="' + esc(file) + '">' + esc(file) + '</span></div><div class="side-r">' + OS.icon('file-archive', 'ico-sm') + '<span>' + esc(s.id) + '</span></div></div>';
  }

  function stashPane(g) {
    var stashes = g.stashes || [];
    var st = OS.gitView.stashState;
    st.sideW = st.sideW || 300;
    st.fileW = st.fileW || 240;
    if (!stashes.length) {
      return '<div class="stash-pane"><div class="empty-state" style="flex:1">' + OS.icon('file-archive', 'ico') + '<strong>没有 Stash</strong><p>使用「储藏更改」把当前工作区的修改临时收起来。</p></div></div>';
    }
    var idx = stashes.findIndex(function (x) { return x.id === st.selected; });
    if (idx < 0) { idx = 0; st.selected = stashes[0].id; st.currentFile = null; }
    var s = stashes[idx];
    var files = s.files || [];
    var cur = st.currentFile;
    if (!cur || !files.some(function (f) { return f.file === cur; })) {
      cur = files[0] ? files[0].file : null;
      st.currentFile = cur;
    }
    // 左侧：Stash 列表
    var rows = stashes.map(function (x, i) {
      var sel = i === idx;
      return '<div class="stash-row' + (sel ? ' is-selected' : '') + '" role="option" aria-selected="' + sel + '" data-stash-id="' + esc(x.id) + '">' +
        '<span class="stash-row-ico">' + OS.icon('file-archive', 'ico-sm') + '</span>' +
        '<div class="stash-row-main">' +
        '<div class="stash-row-title" title="' + esc(x.message || '') + '">' + esc(x.message || '') + '</div>' +
        '<div class="stash-row-meta"><span class="stash-id">' + esc(x.id) + '</span>' +
        '<span class="stash-branch">' + OS.icon('git-branch', 'ico-sm') + esc(x.branch || '') + '</span>' +
        '<span class="stash-when">' + esc(x.when || '') + '</span></div>' +
        '</div>' +
        '<div class="stash-row-acts">' +
        '<button class="icon-btn" data-stash-act="apply" title="应用此 Stash（保留记录）" aria-label="应用">' + OS.icon('download', 'ico-sm') + '</button>' +
        '<button class="icon-btn" data-stash-act="pop" title="弹出此 Stash（应用并删除记录）" aria-label="弹出">' + OS.icon('replace', 'ico-sm') + '</button>' +
        '<button class="icon-btn" data-stash-act="drop" title="删除此 Stash" aria-label="删除">' + OS.icon('trash', 'ico-sm') + '</button>' +
        '</div>' +
        '</div>';
    }).join('');
    var side = '<aside class="stash-side" aria-label="Stash 列表">' +
      '<div class="stash-side-head"><span class="stash-side-title">Stash 列表</span><span class="stash-count">' + stashes.length + '</span></div>' +
      '<div class="stash-list" id="stash-list" role="listbox" aria-label="Stash 列表">' + rows + '</div>' +
      '</aside>';
    // 右侧：Stash 信息 + 文件树 + 差异
    var split = OS.gitView.diffStyle === 'split';
    readonlyDiffCtx = true;
    var rawRows;
    if (cur) {
      var sdiff = s.diffs || {};
      if (sdiff[cur]) rawRows = sdiff[cur];
      else {
        rawRows = [];
        var bname = cur.split('/').pop();
        var hit = Object.keys(sdiff).filter(function (k) { return k.split('/').pop() === bname; })[0];
        if (hit) rawRows = sdiff[hit];
      }
    } else rawRows = [];
    var rows2 = diffPreprocess(rawRows);
    var stats = diffStats(rows2);
    var detailHead = '<div class="stash-detail-head">' +
      '<div class="stash-detail-main">' +
      '<div class="stash-detail-title">' + OS.icon('file-archive', 'ico-sm') + '<span>' + esc(s.message || '') + '</span></div>' +
      '<div class="stash-detail-meta"><span class="stash-id">' + esc(s.id) + '</span>' +
      '<span class="stash-branch">' + OS.icon('git-branch', 'ico-sm') + esc(s.branch || '') + '</span>' +
      '<span>基于 ' + esc(s.base || '未知') + '</span>' +
      '<span>' + esc(s.who || '') + '</span>' +
      '<span>' + esc(s.date || s.when || '') + '</span></div>' +
      '</div>' +
      '<div class="stash-detail-acts">' +
      '<button class="btn btn-sm" data-stash-act="copy">' + OS.icon('copy', 'ico-sm') + '复制信息</button>' +
      '<button class="btn btn-sm" data-stash-act="apply">' + OS.icon('download', 'ico-sm') + '应用</button>' +
      '<button class="btn btn-sm btn-primary" data-stash-act="pop">' + OS.icon('replace', 'ico-sm') + '弹出</button>' +
      '<button class="btn btn-sm btn-danger" data-stash-act="drop">' + OS.icon('trash', 'ico-sm') + '删除</button>' +
      '</div>' +
      '</div>';
    var fileTree = filesTreeHtml(files, st.fileTreeCollapsed, { selected: cur, titlePrefix: '点击查看差异：' });
    var filesPane = '<div class="stash-files"><div class="gl-files-head">' + files.length + ' 个文件</div>' + fileTree + '</div>';
    var toolbar = '<div class="git-diff-toolbar git-diff-idea">' +
      '<button class="icon-btn" title="并排视图（左右分栏）" aria-label="并排视图" data-gstyle="split" aria-pressed="' + split + '">' + OS.icon('diff-split', 'ico-sm') + '</button>' +
      '<button class="icon-btn" title="统一视图（单栏）" aria-label="统一视图" data-gstyle="unified" aria-pressed="' + !split + '">' + OS.icon('diff-unified', 'ico-sm') + '</button>' +
      '<button class="icon-btn" title="展开全部差异块" aria-label="展开全部差异块" data-stash-act="expand-all">' + OS.icon('expand-all', 'ico-sm') + '</button>' +
      '<button class="icon-btn" title="折叠全部差异块" aria-label="折叠全部差异块" data-stash-act="collapse-all">' + OS.icon('collapse-all', 'ico-sm') + '</button>' +
      '<span class="grow"></span>' +
      '<span class="git-diff-stat">' + stats.changes + ' 处差异</span>' +
      '</div>';
    var diffHead = cur ? stashDiffHead(s, cur, split) : '';
    var hunkStore = st.diffCollapsed || (st.diffCollapsed = {});
    var body = cur ? (split ? renderSplit(rows2, cur, hunkStore) : renderUnified(rows2, cur, hunkStore)) : '';
    readonlyDiffCtx = false;
    var wrapEl = '<div class="diff-wrap" id="stash-diff-wrap"><div class="diff-rows' + (split ? ' diff-rows-split' : '') + '">' + body + '</div></div>';
    var diffInner;
    if (split) {
      var pct = Math.round((OS.gitView.splitRatio || 0.5) * 1000) / 10;
      diffInner = '<div class="diff-split-stage" id="diff-split-stage" style="--split-left:' + pct + '%">' + diffHead +
        '<div class="diff-split-resizer" id="diff-split-resizer" role="separator" aria-orientation="vertical" aria-label="拖动调整并排宽度" title="拖动调整左右宽度，双击恢复均匀"></div>' + wrapEl + '</div>';
    } else {
      diffInner = diffHead + wrapEl;
    }
    var diffCol = '<div class="stash-diff-col" id="stash-hunks">' + toolbar + diffInner + '</div>';
    var detail = '<section class="stash-detail">' + detailHead +
      '<div class="stash-detail-body">' + filesPane +
      '<div class="stash-resizer" id="stash-resizer" role="separator" aria-orientation="vertical" title="拖动调整文件列表宽度，双击恢复默认"></div>' +
      '<div class="stash-diff">' + diffCol + '</div>' +
      '</div></section>';
    return '<div class="stash-pane"><div class="stash-layout" id="stash-layout" style="--stash-side-w:' + st.sideW + 'px;--stash-file-w:' + st.fileW + 'px">' + side + detail + '</div></div>';
  }

  // ===== Git 日志（IDEA 风格：左分支树 / 中提交图与列表 / 右文件树与详情） =====
  // 日志筛选状态：文本（提交信息/哈希/作者/路径）、分支、用户、日期、选中提交、右侧面板页（files/diff）
  OS.gitView.logState = OS.gitView.logState || {
    text: '', branch: 'all', user: 'all', date: 'all',
    selected: null, fileTreeCollapsed: {}, diffCommit: null,
    sideW: 220, detailW: 320, detailTopH: 0.45
  };
  OS.gitView.logPanel = OS.gitView.logPanel || { collapsed: {} };
  OS.gitView.scope = OS.gitView.scope || { type: 'worktree' };
  function isWorktreeScope() { return !OS.gitView.scope || OS.gitView.scope.type === 'worktree'; }
  function commitScope() { return OS.gitView.scope && OS.gitView.scope.type === 'commit' ? OS.gitView.scope : null; }
  OS.gitView.stashState = OS.gitView.stashState || { fileTreeCollapsed: {}, diffCollapsed: {} };

  function logCommitMatches(c, ls) {
    var rawQ = (ls.text || '').trim();
    if (rawQ) {
      var hay = c.subject + ' ' + c.hash + ' ' + c.who + ' ' + (c.files || []).join(' ');
      if (ls.caseSensitive) { if (hay.indexOf(rawQ) < 0) return false; }
      else if (hay.toLowerCase().indexOf(rawQ.toLowerCase()) < 0) return false;
    }
    if (ls.branch && ls.branch !== 'all') {
      var b = c.branch || '';
      if (b && b !== ls.branch && !(c.merge && ls.branch === 'main')) {
        if (!(c.tags && c.tags.indexOf(ls.branch) >= 0)) return false;
      }
    }
    if (ls.user && ls.user !== 'all' && c.who !== ls.user) return false;
    if (ls.date && ls.date !== 'all') {
      // 简化日期筛选：今天 / 最近一周 / 更早
      var d = c.date || '';
      var now = new Date();
      var y = now.getFullYear(), m = now.getMonth() + 1, day = now.getDate();
      var today = y + '/' + m + '/' + day;
      if (ls.date === 'today' && d.indexOf(y + '/') !== 0) return false;
      if (ls.date === 'week' && d.indexOf('2026/12/') !== 0) return false;
    }
    return true;
  }

  function logBranchTreeHtml(g, ls) {
    var locals = (g.logBranches || []).slice();
    var remotes = (g.logRemotes || []).slice();
    var out = '';
    // HEAD
    out += '<div class="lb-row lb-head" data-lb-branch="HEAD">' + OS.icon('git-branch', 'ico-sm') + '<span>HEAD（当前分支）</span></div>';
    // 本地
    out += '<div class="lb-group" data-lb-group="local"><span class="lb-chev">' + (OS.gitView.logPanel.collapsed.local ? '▸' : '▾') + '</span><span class="lb-group-name">本地</span></div>';
    if (!OS.gitView.logPanel.collapsed.local) {
      var folders = {};
      var localLeaves = locals.filter(function (b) { return b.type === 'local'; });
      localLeaves.forEach(function (b) {
        var fn = b.name.indexOf('/') > 0 ? b.name.split('/')[0] : '';
        if (fn) folders[fn] = folders[fn] || { open: true };
      });
      // 根级叶子（main）
      localLeaves.filter(function (b) { return b.name.indexOf('/') < 0; }).forEach(function (b) {
        out += '<div class="lb-row lb-leaf' + (b.current ? ' is-current' : '') + '" data-lb-branch="' + esc(b.name) + '">' +
          (b.pinned ? '<span class="lb-star">' + OS.icon('star-fill', 'ico-sm') + '</span>' : '<span class="lb-star-empty"></span>') +
          OS.icon('git-branch', 'ico-sm') + '<span class="lb-name">' + esc(b.name) + '</span>' +
          (b.current ? '<span class="lb-tag">当前</span>' : '') + '</div>';
      });
      Object.keys(folders).sort().forEach(function (fname) {
        var f = folders[fname];
        out += '<div class="lb-row lb-folder" data-lb-folder="' + esc(fname) + '"><span class="lb-chev">' + (f.open ? '▾' : '▸') + '</span>' +
          OS.folderIcon('normal') + '<span class="lb-name">' + esc(fname) + '</span></div>';
        if (f.open) {
          localLeaves.filter(function (b) { return b.name.indexOf(fname + '/') === 0; }).forEach(function (b) {
            out += '<div class="lb-row lb-leaf lb-sub' + (b.current ? ' is-current' : '') + '" data-lb-branch="' + esc(b.name) + '">' +
              (b.pinned ? '<span class="lb-star">' + OS.icon('star-fill', 'ico-sm') + '</span>' : '<span class="lb-star-empty"></span>') +
              OS.icon('git-branch', 'ico-sm') + '<span class="lb-name">' + esc(b.name.split('/').slice(1).join('/')) + '</span>' +
              (b.current ? '<span class="lb-tag">当前</span>' : '') +
              (b.tag ? '<span class="lb-tag lb-tag-green">' + esc(b.tag) + '</span>' : '') + '</div>';
          });
        }
      });
    }
    // 远程
    out += '<div class="lb-group" data-lb-group="remote"><span class="lb-chev">' + (OS.gitView.logPanel.collapsed.remote ? '▸' : '▾') + '</span><span class="lb-group-name">远程</span></div>';
    if (!OS.gitView.logPanel.collapsed.remote) {
      var remoteLeaves = remotes.filter(function (b) { return b.type === 'remote'; });
      var rfolders = {};
      remoteLeaves.forEach(function (b) {
        var fn = b.name.indexOf('/') > 0 ? b.name.split('/')[0] : '';
        if (fn) rfolders[fn] = rfolders[fn] || { open: true };
      });
      Object.keys(rfolders).sort().forEach(function (fname) {
        var f = rfolders[fname];
        out += '<div class="lb-row lb-folder" data-lb-folder="r:' + esc(fname) + '"><span class="lb-chev">' + (f.open ? '▾' : '▸') + '</span>' +
          OS.folderIcon('normal') + '<span class="lb-name">' + esc(fname) + '</span></div>';
        if (f.open) {
          remoteLeaves.filter(function (b) { return b.name.indexOf(fname + '/') === 0; }).forEach(function (b) {
            out += '<div class="lb-row lb-leaf lb-sub" data-lb-branch="' + esc(b.name) + '">' +
              (b.pinned ? '<span class="lb-star">' + OS.icon('star-fill', 'ico-sm') + '</span>' : '<span class="lb-star-empty"></span>') +
              OS.icon('git-branch', 'ico-sm') + '<span class="lb-name">' + esc(b.name.split('/').slice(1).join('/')) + '</span></div>';
          });
        }
      });
    }
    // 标签
    out += '<div class="lb-group" data-lb-group="tags"><span class="lb-chev">' + (OS.gitView.logPanel.collapsed.tags ? '▸' : '▾') + '</span><span class="lb-group-name">标签</span></div>';
    if (!OS.gitView.logPanel.collapsed.tags) {
      (g.logTags || []).forEach(function (t) {
        out += '<div class="lb-row lb-leaf lb-tag-row" data-lb-tag="' + esc(t) + '">' + OS.folderIcon('normal') + '<span class="lb-name">' + esc(t) + '</span></div>';
      });
    }
    return out;
  }

  function logGraphSvg(commits) {
    // 简化提交图：主 lane 0 竖线，有 lanePos 的提交画第二 lane 并在 merge 处合并
    var rowH = 26;
    var h = commits.length * rowH + 10;
    var w = 44;
    var out = '<svg class="log-graph2" width="' + w + '" height="' + h + '" viewBox="0 0 ' + w + ' ' + h + '">';
    var colors = ['var(--accent)', '#d4a72c', '#67ad79'];
    commits.forEach(function (c, i) {
      var y = i * rowH + 15;
      var lane = c.lanePos || 0;
      var cx = 10 + lane * 16;
      var col = c.merge ? '#d4a72c' : (lane ? '#8a94a6' : 'var(--accent)');
      // vertical lines
      if (lane === 0) out += '<path d="M10 ' + (y - rowH) + ' V' + y + '" stroke="' + colors[0] + '" stroke-width="1.6" fill="none"/>';
      else out += '<path d="M' + cx + ' ' + (y - rowH) + ' V' + y + '" stroke="' + colors[lane % 3] + '" stroke-width="1.6" fill="none"/>';
      if (c.merge && lane > 0) out += '<path d="M10 ' + (y - rowH / 2) + ' C10 ' + (y - 4) + ' ' + (cx - 4) + ' ' + y + ' ' + cx + ' ' + y + '" stroke="' + col + '" stroke-width="1.6" fill="none"/>';
      out += '<circle cx="' + cx + '" cy="' + y + '" r="4" fill="' + col + '"/>';
      if (c.head) out += '<circle cx="' + cx + '" cy="' + y + '" r="7" fill="none" stroke="' + col + '" stroke-width="1.2"/>';
    });
    out += '</svg>';
    return out;
  }

  function logCommitsHtml(commits, ls) {
    if (!commits.length) return '<div class="empty-state">' + OS.icon('list-tree', 'ico') + '<strong>没有匹配的提交</strong><p>调整筛选条件后重试。</p></div>';
    return commits.map(function (c) {
      var sel = ls.selected === c.hash;
      return '<div class="gl-commit' + (sel ? ' is-selected' : '') + '" data-log="' + esc(c.hash) + '">' +
        '<span class="gl-subject">' + esc(c.subject) + '</span>' +
        '<span class="gl-who">' + esc(c.who) + '</span>' +
        '<span class="gl-date">' + esc(c.date || c.when || '') + '</span>' +
        (c.tag ? '<span class="gl-tag-pill">' + esc(c.tag) + '</span>' : '') +
        '</div>';
    }).join('');
  }
  function bindLogCommitRows(wrap, g) {
    OS.$$('[data-log]', wrap).forEach(function (row) {
      row.addEventListener('click', function () {
        OS.gitView.logState.selected = row.dataset.log;
        OS.gitView.selectedLogCommit = row.dataset.log;
        OS.$$('.gl-commit', wrap).forEach(function (x) { x.classList.toggle('is-selected', x === row); });
        renderLogDetail(g.log.filter(function (c) { return c.hash === row.dataset.log; })[0]);
      });
      row.addEventListener('contextmenu', function (e) {
        e.preventDefault();
        OS.gitView.logState.selected = row.dataset.log;
        OS.gitView.selectedLogCommit = row.dataset.log;
        OS.$$('.gl-commit', wrap).forEach(function (x) { x.classList.toggle('is-selected', x === row); });
        renderLogDetail(g.log.filter(function (c) { return c.hash === row.dataset.log; })[0]);
        OS.showMenu(e.clientX, e.clientY, [
          { label: '创建分支…', icon: 'git-branch', run: function () { OS.toast('创建分支', '从 ' + row.dataset.log + ' 创建分支（演示）'); } },
          { label: '签出此提交（分离 HEAD）', icon: 'git-branch', run: function () { OS.confirm('签出提交', '将进入分离 HEAD 状态，签出到 <b>' + row.dataset.log + '</b>。', function () { OS.toast('已签出', row.dataset.log, 'success'); }, '签出'); } },
          { sep: true },
          { label: 'Cherry-Pick', icon: 'git-merge', run: function () { OS.toast('Cherry-Pick', '演示原型中略过'); } },
          { label: 'Revert 提交…', icon: 'rotate-ccw', run: function () { OS.confirm('Revert 提交', '将创建一个反向提交撤销 <b>' + row.dataset.log + '</b> 的改动。', function () { OS.toast('已 Revert', row.dataset.log, 'success'); }, 'Revert'); } },
          { sep: true },
          { label: 'Reset 到此次提交…', icon: 'trash', run: function () { OS.confirm('Reset', '将把当前分支重置到 <b>' + row.dataset.log + '</b>（保留工作区修改）。', function () { OS.toast('已 Reset', row.dataset.log, 'warn'); }, 'Reset', true); } },
          { label: '复制提交哈希', icon: 'copy', run: function () { OS.copyText(row.dataset.log); } },
          { label: '复制提交信息', icon: 'copy', run: function () { var c = g.log.filter(function (x) { return x.hash === row.dataset.log; })[0]; if (c) OS.copyText(c.subject); } }
        ]);
      });
    });
  }
  function refreshLogList(wrap, g) {
    var ls = OS.gitView.logState;
    var wrap2 = wrap || document.querySelector('.view[data-view="git"]');
    if (!wrap2) return;
    var commits = (g.log || []).filter(function (c) { return logCommitMatches(c, ls); });
    var commitsEl = wrap2.querySelector('#gl-commits');
    var graphEl = wrap2.querySelector('#gl-graph');
    var cnt = wrap2.querySelector('.gl-count');
    if (!commitsEl || !graphEl) return;
    if (!ls.selected || !commits.some(function (c) { return c.hash === ls.selected; })) {
      ls.selected = commits[0] ? commits[0].hash : null;
      OS.gitView.selectedLogCommit = ls.selected;
    }
    commitsEl.innerHTML = logCommitsHtml(commits, ls);
    graphEl.innerHTML = commits ? logGraphSvg(commits) : '';
    if (cnt) cnt.textContent = commits.length + ' 个提交';
    bindLogCommitRows(wrap2, g);
    renderLogDetail(commits.filter(function (c) { return c.hash === ls.selected; })[0] || null);
  }

  function logPane(g) {
    var ls = OS.gitView.logState;
    var commits = (g.log || []).filter(function (c) { return logCommitMatches(c, ls); });
    var sideW = Math.max(150, Math.min(420, ls.sideW || 220));
    var detailW = Math.max(220, Math.min(620, ls.detailW || 320));
    var html = '<div class="git-log-layout git-log-idea" id="gl-stage" style="--gl-side-w:' + sideW + 'px;--gl-detail-w:' + detailW + 'px">' +
      // 左侧：分支过滤树
      '<aside class="gl-side" aria-label="分支筛选">' +
      '<div class="gl-side-search">' + OS.icon('search', 'ico-sm') + '<input id="gl-branch-filter" placeholder="分支或标签" autocomplete="off"></div>' +
      '<div class="gl-branch-tree" id="gl-branch-tree">' + logBranchTreeHtml(g, ls) + '</div>' +
      '</aside>' +
      // 中间：工具栏 + 提交列表
      '<section class="gl-main">' +
      '<div class="gl-toolbar">' +
      '<div class="gl-search"><span class="gl-search-ico">' + OS.icon('search', 'ico-sm') + '</span>' +
      '<input id="git-log-filter" placeholder="文本或哈希" value="' + esc(ls.text || '') + '" autocomplete="off" spellcheck="false">' +
      '<button class="gl-flag" data-gl-flag="case" title="区分大小写" aria-label="区分大小写" aria-pressed="' + !!ls.caseSensitive + '">Cc</button></div>' +
      '<button class="gl-filter-btn" data-gl-filter="branch" aria-haspopup="menu" title="按分支筛选">分支：' + esc(ls.branch === 'all' ? '全部' : ls.branch) + '</button>' +
      '<button class="gl-filter-btn" data-gl-filter="user" aria-haspopup="menu" title="按用户筛选">用户：' + esc(ls.user === 'all' ? '全部' : ls.user) + '</button>' +
      '<button class="gl-filter-btn" data-gl-filter="date" aria-haspopup="menu" title="按日期筛选">日期：' + esc(ls.date === 'all' ? '全部' : ls.date === 'week' ? '本周' : ls.date === 'today' ? '今天' : '更早') + '</button>' +
      '<span class="grow"></span>' +
      '<span class="gl-count">' + commits.length + ' 个提交</span>' +
      '</div>' +
      '<div class="gl-split">' +
      '<div class="gl-graph" id="gl-graph">' + (commits.length ? logGraphSvg(commits) : '') + '</div>' +
      '<div class="gl-commits" id="gl-commits">' + logCommitsHtml(commits, ls) + '</div>' +
      '</div>' +
      '</section>' +
      // 右侧：文件树 + 提交详情
      '<aside class="gl-side-detail" id="git-log-detail"></aside>' +
      '<div class="gl-resizer gl-resizer-left" id="gl-resizer-left" role="separator" aria-orientation="vertical" aria-label="拖动调整左侧分支树宽度" title="拖动调整左侧宽度，双击恢复默认"></div>' +
      '<div class="gl-resizer gl-resizer-right" id="gl-resizer-right" role="separator" aria-orientation="vertical" aria-label="拖动调整右侧详情宽度" title="拖动调整右侧宽度，双击恢复默认"></div>' +
      '</div>';
    return html;
  }

  // 改动文件层级树（单子目录链合并为 com.acme.order 形式）：日志提交与 Stash 详情共用
  function filesTreeHtml(files, collapsedStore, opts) {
    opts = opts || {};
    if (!files.length) return '<div class="empty-state">无改动文件</div>';
    var root = { name: '', path: '', children: {}, files: [] };
    files.forEach(function (f, idx) {
      var path = typeof f === 'string' ? f : f.file;
      var parts = path.split('/');
      var filename = parts.pop();
      var cur = root, acc = '';
      parts.forEach(function (seg) {
        acc = acc ? acc + '/' + seg : seg;
        if (!cur.children[seg]) cur.children[seg] = { name: seg, path: acc, children: {}, files: [] };
        cur = cur.children[seg];
      });
      cur.files.push({ path: path, name: filename, idx: idx, status: typeof f === 'string' ? '' : (f.status || '') });
    });
    function chain(node) {
      var c = [node], n = node;
      while (!n.files.length && Object.keys(n.children).length === 1) { n = n.children[Object.keys(n.children)[0]]; c.push(n); }
      return { leaf: n, chain: c };
    }
    function total(node) { var n = node.files.length; Object.keys(node.children).forEach(function (k) { n += total(node.children[k]); }); return n; }
    function sortName(a, b) { return a.localeCompare(b, undefined, { numeric: true, sensitivity: 'base' }); }
    var out = '<div class="gl-ftree" role="tree">';
    function renderNode(node, depth) {
      var m = chain(node), leaf = m.leaf, ch = m.chain;
      var topPath = ch[0].path;
      var collapsed = !!collapsedStore[topPath];
      var indent = 6 + depth * 12;
      out += '<div class="gl-frow gl-folder' + (collapsed ? ' is-collapsed' : '') + '" role="treeitem" aria-expanded="' + (!collapsed) + '" data-ft-folder="' + esc(topPath) + '" style="padding-left:' + indent + 'px">' +
        '<span class="gl-fchev' + (collapsed ? '' : ' is-open') + '">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
        OS.folderIcon('normal') +
        '<span class="gl-fname">' + esc(ch.map(function (x) { return x.name; }).join('/')) + '</span>' +
        '<span class="gl-fcount">' + total(leaf) + '</span></div>';
      if (collapsed) return;
      Object.keys(leaf.children).sort(sortName).forEach(function (k) { renderNode(leaf.children[k], depth + 1); });
      leaf.files.slice().sort(function (a, b) { return sortName(a.name, b.name); }).forEach(function (f) {
        out += fileRowHtml(f, indent + 14, opts);
      });
    }
    function fileRowHtml(f, pad, o) {
      return '<div class="gl-frow gl-ffile' + (o.selected === f.path ? ' is-selected' : '') + '" role="treeitem" data-ft-file="' + f.idx + '" data-file="' + esc(f.path) + '" title="' + esc((o.titlePrefix || '') + f.path) + '" style="padding-left:' + pad + 'px">' +
        '<span class="gl-fchev is-leaf">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
        OS.fileIcon(f.name) +
        '<span class="gl-fname' + (f.status ? ' ' + OS.gitStatusCls(f.status) : '') + '">' + esc(f.name) + '</span>' +
        (o.showPath ? '<span class="gl-fpath">' + esc(f.path) + '</span>' : '') + '</div>';
    }
    Object.keys(root.children).sort(sortName).forEach(function (k) { renderNode(root.children[k], 0); });
    root.files.slice().sort(function (a, b) { return sortName(a.name, b.name); }).forEach(function (f) {
      out += fileRowHtml(f, 6, opts);
    });
    out += '</div>';
    return out;
  }
  function commitFileTree(commit) {
    return filesTreeHtml(commit.files || [], OS.gitView.logState.fileTreeCollapsed, { titlePrefix: '双击打开变更差异页：' });
  }

  function renderLogDetail(commit) {
    var host = OS.$('#git-log-detail');
    if (!host) return;
    var ls = OS.gitView.logState;
    if (!commit) {
      host.innerHTML = '<div class="empty-state">' + OS.icon('list-tree', 'ico') + '<strong>选择一个提交</strong><p>查看提交详情与改动文件。</p></div>';
      return;
    }
    var topPct = Math.round((ls.detailTopH || 0.45) * 1000) / 10;
    host.innerHTML =
      '<div class="gl-detail-split" style="--gl-top-h:' + topPct + '%">' +
      '<div class="gl-detail-files"><div class="gl-files-head">' + (commit.files || []).length + ' 个文件</div>' + commitFileTree(commit) + '</div>' +
      '<div class="gl-detail-resizer" id="gl-detail-resizer" role="separator" aria-orientation="horizontal" title="拖动调整文件与详情高度，双击恢复均分"></div>' +
      '<div class="gl-detail-meta">' +
      '<div class="gl-detail-subject">' + esc(commit.subject) + '</div>' +
      '<div class="gl-detail-line"><span class="gl-detail-hash">' + esc(commit.hash) + '</span> ' + esc(commit.who) + ' &lt;' + esc(commit.email || '') + '&gt; ' + esc(commit.date || commit.when || '') + '</div>' +
      '<div class="gl-detail-line">提交者 ' + esc(commit.who) + ' &lt;' + esc(commit.email || '') + '&gt; ' + esc(commit.date || '') + '</div>' +
      (commit.branch ? '<div class="gl-detail-line">分支：<span class="gl-tag-pill">' + esc(commit.branch) + '</span></div>' : '') +
      '<div class="gl-detail-actions">' +
      '<button class="btn btn-sm" data-logact="copy">复制哈希</button>' +
      (commit.files && commit.files[0] ? '<button class="btn btn-sm" data-logact="open">打开文件</button>' : '') +
      '</div>' +
      '</div>' +
      '</div>';
    host.querySelectorAll('[data-logact]').forEach(function (b) {
      b.addEventListener('click', function () {
        if (b.dataset.logact === 'copy') OS.copyText(commit.hash);
        else if (commit.files && commit.files[0]) OS.openFile((commit.files[0] || '').split('/').pop(), { pin: true });
      });
    });
    // 文件树：文件夹折叠 / 双击文件打开变更差异页
    host.querySelectorAll('[data-ft-folder]').forEach(function (row) {
      row.addEventListener('click', function (e) {
        e.stopPropagation();
        var key = row.dataset.ftFolder;
        ls.fileTreeCollapsed[key] = !ls.fileTreeCollapsed[key];
        renderLogDetail(commit);
      });
    });
    host.querySelectorAll('[data-ft-file]').forEach(function (row) {
      row.addEventListener('dblclick', function () {
        OS.openLogFileDiff(commit, row.dataset.file);
      });
    });
    // 上下拖动条
    var rz = host.querySelector('#gl-detail-resizer');
    var splitEl = host.querySelector('.gl-detail-split');
    if (rz && splitEl) {
      rz.addEventListener('mousedown', function (e) {
        e.preventDefault();
        var rect = splitEl.getBoundingClientRect();
        rz.classList.add('is-dragging');
        document.body.style.cursor = 'row-resize';
        document.body.style.userSelect = 'none';
        function onMove(ev) {
          var ratio = (ev.clientY - rect.top) / rect.height;
          ratio = Math.max(0.18, Math.min(0.82, ratio));
          ls.detailTopH = ratio;
          splitEl.style.setProperty('--gl-top-h', (ratio * 100) + '%');
        }
        function onUp() {
          rz.classList.remove('is-dragging');
          document.body.style.cursor = '';
          document.body.style.userSelect = '';
          document.removeEventListener('mousemove', onMove);
          document.removeEventListener('mouseup', onUp);
        }
        document.addEventListener('mousemove', onMove);
        document.addEventListener('mouseup', onUp);
      });
      rz.addEventListener('dblclick', function (e) {
        e.preventDefault();
        ls.detailTopH = 0.45;
        splitEl.style.setProperty('--gl-top-h', '45%');
      });
    }
  }

  // 双击提交文件：进入「提交范围」的变更差异页（commit^ ↔ commit），历史提交只读
  OS.openLogFileDiff = function (commit, file) {
    if (!commit) return;
    var g = OS.data.git;
    var cdiff = (g.commitDiffs && g.commitDiffs[commit.hash]) || {};
    var hasFile = (commit.files || []).some(function (f) { return f === file; });
    if (!hasFile) { OS.toast('打开差异', '该提交不包含此文件', 'info'); return; }
    // 记住工作区上下文，便于返回
    if (isWorktreeScope()) OS.gitView._worktreeFile = OS.gitView.currentFile || null;
    OS.gitView.scope = {
      type: 'commit', hash: commit.hash, subject: commit.subject,
      parent: commit.parent || '', merge: !!commit.merge,
      files: (commit.files || []).slice(), currentFile: file, diffs: cdiff
    };
    OS.gitView.mode = 'changes';
    OS.gitView.hunkIndex = -1;
    OS.gitView.hunkEdgeArmed = false;
    OS.gitView.collapsedHunks = {};
    var tab = OS.currentTab();
    if (tab && tab.kind === 'git') delete tab.payload.file;
    OS.render();
  };
  // 退出提交范围：回到工作区变更或返回日志页
  OS.exitCommitScope = function (target) {
    var prev = OS.gitView._worktreeFile;
    OS.gitView.scope = { type: 'worktree' };
    OS.gitView.hunkIndex = -1;
    OS.gitView.hunkEdgeArmed = false;
    OS.gitView.collapsedHunks = {};
    var g = OS.data.git;
    var ordered = OS.gitOrderedChanges ? OS.gitOrderedChanges() : g.changes;
    if (prev && ordered.some(function (c) { return c.file === prev; })) OS.gitView.currentFile = prev;
    else OS.gitView.currentFile = ordered[0] ? ordered[0].file : null;
    if (target === 'log') {
      OS.gitView.mode = 'log';
    } else {
      OS.gitView.mode = 'changes';
    }
    var tab = OS.currentTab();
    if (tab && tab.kind === 'git') {
      delete tab.payload.file;
      if (OS.gitView.currentFile) tab.payload.file = OS.gitView.currentFile;
    }
    OS.render();
  };

  // ===== 单行 / 单个差异块回滚与右侧可编辑 =====
  function currentRowsRef() { return renderFileDiff(OS.gitView.currentFile, commitScope()); }
  function syncAfterRollback(rows) {
    var gi = OS.data.git;
    var hasChange = rows.some(function (r) { return r.type === 'add' || r.type === 'del' || r.type === 'mod'; });
    if (hasChange) {
      if (OS.gitView.currentFile === 'src/main/java/com/acme/order/OrderService.java') gi.diff = rows;
      else { gi.diffs = gi.diffs || {}; gi.diffs[OS.gitView.currentFile] = rows; }
    } else {
      // 文件已无差异：从变更列表移除
      var cur = OS.gitView.currentFile;
      gi.changes = gi.changes.filter(function (c) { return c.file !== cur; });
      if (gi.diffs) delete gi.diffs[cur];
      delete OS.gitState.checked[cur];
      if (OS.syncGitStatuses) OS.syncGitStatuses();
      OS.toast('已回滚全部更改', cur, 'warn');
    }
  }
  // 回滚单个差异行（rows 数组下标 idx）：
  // add 行（成对 del+add 时恢复为 HEAD 文本为 ctx；独立 add 直接移除）
  // del 行（恢复删除行为 ctx）；mod 行（恢复为 ctx）
  function rollbackRowAt(rows, idx) {
    var r = rows[idx];
    if (!r) return rows;
    if (r.type === 'add') {
      if (idx > 0 && rows[idx - 1].type === 'del') {
        rows[idx - 1] = { type: 'ctx', l: rows[idx - 1].l, r: r.r, text: rows[idx - 1].text };
        rows.splice(idx, 1);
      } else {
        rows.splice(idx, 1);
      }
    } else if (r.type === 'del') {
      if (rows[idx + 1] && rows[idx + 1].type === 'add') {
        rows[idx] = { type: 'ctx', l: r.l, r: rows[idx + 1].r, text: r.text };
        rows.splice(idx + 1, 1);
      } else {
        rows[idx] = { type: 'ctx', l: r.l, r: r.l, text: r.text };
      }
    } else if (r.type === 'mod') {
      rows[idx] = { type: 'ctx', l: r.l, r: r.r, text: r.text };
    }
    return rows;
  }
  // 回滚单个差异块（hunk 序号）：整块内所有改动按行回滚（倒序处理保持下标稳定）
  function rollbackHunkAt(rows, hIdx) {
    var hunks = hunkInfo(rows);
    var start = hunks[hIdx];
    if (start == null) return rows;
    var end = hIdx + 1 < hunks.length ? hunks[hIdx + 1] : rows.length;
    var seg = rows.slice(start + 1, end);
    for (var i = seg.length - 1; i >= 0; i--) {
      if (seg[i].type === 'add' || seg[i].type === 'del' || seg[i].type === 'mod') rollbackRowAt(seg, i);
    }
    rows.splice(start + 1, end - start - 1);
    // 若该块已无改动，整块（含 hunk 头）移除
    var stillChange = seg.some(function (r) { return r.type === 'add' || r.type === 'del' || r.type === 'mod'; });
    if (!stillChange) rows.splice(start, end - start);
    return rows;
  }
  // 编辑右侧（工作区）行：写回代码缓冲与 diff 行文本，重新着色
  function applyEditLine(rLine, text) {
    if (!isWorktreeScope()) return;
    var name = fileKey(OS.gitView.currentFile);
    var code = OS.data.code && OS.data.code[name];
    // diff 行号（新侧）映射到代码缓冲行：用 diff 中最后一个 ctx/hunk 的 new 行号偏移校准，
    // 这里演示数据里 OrderService.java 的 diff 行号与真实缓冲存在固定偏移（HEAD 行号 12 → 缓冲第 13 行）
    var rows = currentRowsRef();
    var curRow = null;
    rows.forEach(function (r) { if (r.r === rLine && r.type !== 'del') curRow = r; });
    if (code && curRow) {
      var oldTrim = (curRow.text || '').trim();
      var mapped = name === 'OrderService.java' ? rLine + 1 : rLine;
      var hit = -1;
      if (mapped >= 1 && mapped <= code.lines.length && code.lines[mapped - 1].trim() === oldTrim) hit = mapped - 1;
      else {
        // 回退：在缓冲中寻找与编辑前文本一致的行
        for (var ci = 0; ci < code.lines.length; ci++) {
          if (code.lines[ci].trim() === oldTrim) { hit = ci; break; }
        }
      }
      if (hit >= 0) code.lines[hit] = text;
    }
    rows.forEach(function (r) {
      if (r.r === rLine && r.type !== 'del') r.text = text;
    });
    OS.gitState.checked[OS.gitView.currentFile] = true;
  }

  OS.views.git = {
    render: function (host, tab) {
      var st = OS.state;
      var sc = st.scenario.git;
      var g = OS.data.git;
      var wrap = document.createElement('div');
      wrap.className = 'view';
      wrap.dataset.view = 'git';
      wrap.setAttribute('data-active', '');
      wrap.style.cssText = 'display:flex;flex-direction:column;flex:1;min-height:0;min-width:0';
      // payload.view 只在打开/切换目标时生效一次；之后由副栏模式按钮控制，避免重绘把模式改回去
      if (tab.payload.view) {
        OS.gitView.mode = tab.payload.view;
        delete tab.payload.view;
      }
      var mode = OS.gitView.mode;
      var paneHtml = mode === 'log' ? logPane(g) : mode === 'stash' ? stashPane(g) : changesPane(tab, sc, g);
      var html = paneHtml;
      wrap.innerHTML = html;
      host.appendChild(wrap);


      // 差异工具栏
      wrap.querySelectorAll('[data-gstyle]').forEach(function (b) {
        b.addEventListener('click', function () { OS.gitView.diffStyle = b.dataset.gstyle; OS.render(); });
      });
      wrap.querySelectorAll('[data-gact]').forEach(function (b) {
        b.addEventListener('click', function () {
          var act = b.dataset.gact;
          var g2 = OS.data.git;
          var curScope = commitScope();
          if (act === 'prev-file' || act === 'next-file') {
            var ordered = curScope ? (curScope.files || []).map(function (f) { return { file: f }; }) : (OS.gitOrderedChanges ? OS.gitOrderedChanges() : g2.changes);
            var idx = ordered.findIndex(function (c) { return c.file === OS.gitView.currentFile; });
            if (idx < 0) idx = 0;
            var nidx = act === 'next-file' ? (idx + 1) % ordered.length : (idx - 1 + ordered.length) % ordered.length;
            if (curScope) curScope.currentFile = ordered[nidx].file;
            OS.gitView.currentFile = ordered[nidx].file;
            if (!curScope) tab.payload.file = OS.gitView.currentFile;
            OS.gitView.hunkIndex = -1;
            OS.gitView.hunkEdgeArmed = false;
            OS.gitView.collapsedHunks = {};
            OS.render();
          } else if (act === 'open-file') {
            var f = OS.gitView.currentFile;
            if (f) { OS.openFile(f.split('/').pop(), { pin: true }); }
          } else if (act === 'expand-hunks') {
            OS.gitView.collapsedHunks = {};
            OS.render();
          } else if (act === 'collapse-hunks') {
            var rowsC = renderFileDiff(OS.gitView.currentFile, curScope);
            hunkInfo(rowsC).forEach(function (_, hi) { OS.gitView.collapsedHunks[hi] = true; });
            OS.render();
          } else if (act === 'toggle-ws') {
            OS.gitView.ignoreWhitespace = !OS.gitView.ignoreWhitespace;
            OS.render();
          } else if (act === 'toggle-word-hl') {
            OS.gitView.wordHl = OS.gitView.wordHl === false ? true : false;
            OS.render();
          } else if (act === 'prev-hunk' || act === 'next-hunk') {
            // 上一个 / 下一个差异块：hunkIndex = -1 表示尚未定位；首次定位到首 / 末块。
            // 到首 / 尾后第一次点击只提示（多点击一次），再次点击才切换到相邻文件。
            var dir = act === 'next-hunk' ? 1 : -1;
            var rows = renderFileDiff(OS.gitView.currentFile, curScope);
            var hunks = hunkInfo(rows);
            var hIdx = (OS.gitView.hunkIndex === undefined || OS.gitView.hunkIndex === null) ? -1 : OS.gitView.hunkIndex;
            var nextIdx = dir > 0 ? hIdx + 1 : (hIdx < 0 ? hunks.length - 1 : hIdx - 1);
            if (nextIdx >= 0 && nextIdx < hunks.length) {
              OS.gitView.hunkIndex = nextIdx;
              OS.gitView.hunkEdgeArmed = false;
              var el = wrap.querySelectorAll('.hunk-toggle')[nextIdx];
              if (el) { el.scrollIntoView({ block: 'center' }); el.classList.add('hunk-focus'); setTimeout(function () { el.classList.remove('hunk-focus'); }, 900); }
            } else {
              if (!OS.gitView.hunkEdgeArmed) {
                OS.gitView.hunkEdgeArmed = true;
                OS.toast('差异块导航', dir > 0 ? '已到最后一个差异块，再次点击切换到下一个文件' : '已到第一个差异块，再次点击切换到上一个文件', 'info');
                return;
              }
              OS.gitView.hunkEdgeArmed = false;
              var ord2 = curScope ? (curScope.files || []).map(function (f) { return { file: f }; }) : (OS.gitOrderedChanges ? OS.gitOrderedChanges() : g2.changes);
              if (ord2.length <= 1) return;
              var idx2 = ord2.findIndex(function (c) { return c.file === OS.gitView.currentFile; });
              if (idx2 < 0) idx2 = 0;
              var nidx = (idx2 + dir + ord2.length) % ord2.length;
              OS.gitView.currentFile = ord2[nidx].file;
              if (curScope) curScope.currentFile = OS.gitView.currentFile; else tab.payload.file = OS.gitView.currentFile;
              var nextRows = renderFileDiff(OS.gitView.currentFile, curScope);
              var nextHunks = hunkInfo(nextRows);
              OS.gitView.hunkIndex = dir > 0 ? 0 : Math.max(0, nextHunks.length - 1);
              OS.gitView.collapsedHunks = {};
              OS.render();
              var el2 = document.querySelectorAll('.hunk-toggle')[OS.gitView.hunkIndex];
              if (el2) { el2.scrollIntoView({ block: 'center' }); el2.classList.add('hunk-focus'); setTimeout(function () { el2.classList.remove('hunk-focus'); }, 900); }
            }
          } else if (act === 'rollback-file') {
            if (!isWorktreeScope()) return;
            var cur = OS.data.git.changes.filter(function (c) { return c.file === OS.gitView.currentFile; })[0];
            if (!cur) return;
            OS.confirm('回滚更改', '确定回滚 <b>' + esc(cur.file) + '</b> 的更改吗？该文件的工作区修改将被丢弃，此操作不可恢复。', function () {
              OS.data.git.changes = OS.data.git.changes.filter(function (c) { return c.file !== cur.file; });
              if (OS.data.git.diffs) delete OS.data.git.diffs[cur.file];
              delete OS.gitState.checked[cur.file];
              if (OS.syncGitStatuses) OS.syncGitStatuses();
              OS.toast('已回滚更改', cur.file, 'warn');
              var remain = OS.gitOrderedChanges ? OS.gitOrderedChanges() : OS.data.git.changes;
              OS.gitView.currentFile = remain[0] ? remain[0].file : null;
              if (tab.payload) tab.payload.file = OS.gitView.currentFile;
              OS.gitView.collapsedHunks = {};
              OS.gitView.hunkIndex = -1;
              OS.gitView.hunkEdgeArmed = false;
              OS.render();
            }, '回滚', true);
          }
        });
      });
      // 并排视图：中间拖动条调整左右宽度（20%–80%，双击恢复 50/50）
      var splitResizer = wrap.querySelector('#diff-split-resizer');
      if (splitResizer) {
        var stage = wrap.querySelector('#diff-split-stage');
        splitResizer.addEventListener('mousedown', function (e) {
          e.preventDefault();
          var rect = stage.getBoundingClientRect();
          splitResizer.classList.add('is-dragging');
          document.body.style.cursor = 'col-resize';
          document.body.style.userSelect = 'none';
          function onMove(ev) {
            var ratio = (ev.clientX - rect.left) / rect.width;
            ratio = Math.max(0.2, Math.min(0.8, ratio));
            OS.gitView.splitRatio = ratio;
            stage.style.setProperty('--split-left', (ratio * 100) + '%');
          }
          function onUp() {
            splitResizer.classList.remove('is-dragging');
            document.body.style.cursor = '';
            document.body.style.userSelect = '';
            document.removeEventListener('mousemove', onMove);
            document.removeEventListener('mouseup', onUp);
          }
          document.addEventListener('mousemove', onMove);
          document.addEventListener('mouseup', onUp);
        });
        splitResizer.addEventListener('dblclick', function (e) {
          e.preventDefault();
          OS.gitView.splitRatio = 0.5;
          stage.style.setProperty('--split-left', '50%');
        });
      }
      // 提交范围条：返回工作区变更 / 返回日志
      wrap.querySelectorAll('[data-scope-back]').forEach(function (b) {
        b.addEventListener('click', function () { OS.exitCommitScope(b.dataset.scopeBack === 'log' ? 'log' : 'worktree'); });
      });
      // 差异块折叠
      wrap.querySelectorAll('.hunk-toggle').forEach(function (h) {
        h.addEventListener('click', function (e) {
          if (e.target.closest('.hunk-rb')) return;
          var idx = h.dataset.hunk;
          OS.gitView.collapsedHunks[idx] = !OS.gitView.collapsedHunks[idx];
          OS.render();
        });
      });
      // 单个差异块回滚
      wrap.querySelectorAll('[data-rb-hunk]').forEach(function (b) {
        b.addEventListener('click', function (e) {
          e.stopPropagation();
          var hIdx = +b.dataset.rbHunk;
          OS.confirm('回滚差异块', '将回滚此差异块内的全部更改，恢复为 HEAD 内容。', function () {
            var rows = currentRowsRef();
            rollbackHunkAt(rows, hIdx);
            OS.gitView.collapsedHunks = {};
            OS.gitView.hunkIndex = -1;
            OS.gitView.hunkEdgeArmed = false;
            syncAfterRollback(rows);
            OS.toast('已回滚差异块', '', 'warn');
            OS.render();
          }, '回滚', true);
        });
      });
      // 单行回滚
      wrap.querySelectorAll('[data-rb-row]').forEach(function (b) {
        b.addEventListener('click', function (e) {
          e.stopPropagation();
          var idx = +b.dataset.rbRow;
          var lineLabel = b.dataset.rbLine || '';
          OS.confirm('回滚此行', '将回滚第 ' + lineLabel + ' 行的更改，恢复为 HEAD 内容。', function () {
            var rows = currentRowsRef();
            if (idx >= 0) rollbackRowAt(rows, idx);
            OS.gitView.collapsedHunks = {};
            OS.gitView.hunkIndex = -1;
            OS.gitView.hunkEdgeArmed = false;
            syncAfterRollback(rows);
            OS.toast('已回滚此行', '第 ' + lineLabel + ' 行', 'warn');
            OS.render();
          }, '回滚', true);
        });
      });
      // 右侧（当前版本）行内编辑：输入时即时写回，避免失焦重绘前丢失；Enter 提交，Esc 还原
      wrap.querySelectorAll('[data-edit-r]').forEach(function (el) {
        el.addEventListener('focus', function () { el.dataset.orig = el.textContent; });
        el.addEventListener('input', function () {
          applyEditLine(+el.dataset.editR, el.textContent);
        });
        el.addEventListener('keydown', function (e) {
          if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); applyEditLine(+el.dataset.editR, el.textContent); el.blur(); }
          if (e.key === 'Escape') {
            e.preventDefault();
            var orig = el.dataset.orig;
            if (orig != null) { el.textContent = orig; applyEditLine(+el.dataset.editR, orig); }
            el.blur();
          }
        });
        el.addEventListener('blur', function () {
          applyEditLine(+el.dataset.editR, el.textContent);
          // 失焦后只刷新该行的着色，不整页重绘以免覆盖其它输入
        });
      });
      // 冲突解决
      var resolved = 0;
      wrap.querySelectorAll('[data-resolve]').forEach(function (b) {
        b.addEventListener('click', function () {
          var box = b.closest('.conflict-box');
          if (box) box.style.display = 'none';
          resolved++;
          OS.toast('已解决冲突', '选择：' + b.textContent.trim(), 'success');
          var cont = wrap.querySelector('#git-continue');
          if (cont) cont.disabled = false;
        });
      });
      var cont = wrap.querySelector('#git-continue');
      if (cont) cont.addEventListener('click', function () {
        st.scenario.git = 'normal';
        OS.toast('合并完成', '冲突已解决，已创建合并提交（演示）', 'success');
        OS.render();
      });
      var abort = wrap.querySelector('#git-abort');
      if (abort) abort.addEventListener('click', function () {
        OS.confirm('中止合并', '将中止合并并恢复到合并前状态，冲突修改会丢失。', function () {
          st.scenario.git = 'normal';
          OS.toast('已中止合并', '', 'warn');
          OS.render();
        }, '中止合并', true);
      });
      var emptyLog = wrap.querySelector('#git-empty-log');
      if (emptyLog) emptyLog.addEventListener('click', function () { OS.gitView.mode = 'log'; OS.render(); });
      // Stash 页面交互：列表选中、文件树、差异工具栏、应用/弹出/删除
      var ss0 = OS.gitView.stashState;
      function stashById(id) {
        var g2 = OS.data.git;
        var i = (g2.stashes || []).findIndex(function (x) { return x.id === id; });
        return { g: g2, idx: i, item: i >= 0 ? g2.stashes[i] : null };
      }
      function renumberStashes(list) {
        list.forEach(function (x, i) { x.id = 'stash@{' + i + '}'; });
        if (ss0.selected && !list.some(function (x) { return x.id === ss0.selected; })) {
          ss0.selected = list[0] ? list[0].id : null;
          ss0.currentFile = null;
        }
      }
      function stashRestore(stash) {
        var g2 = OS.data.git;
        g2.changes = g2.changes || [];
        (stash.files || []).forEach(function (f) {
          if (g2.changes.some(function (c) { return c.file === f.file; })) return;
          g2.changes.push({ file: f.file, name: f.name, status: f.status || 'M', dir: f.file.split('/').slice(0, -1).join('/') });
        });
        if (stash.diffs) {
          g2.diffs = g2.diffs || {};
          Object.keys(stash.diffs).forEach(function (k) {
            if (!g2.diffs[k]) g2.diffs[k] = JSON.parse(JSON.stringify(stash.diffs[k]));
          });
        }
        if (OS.syncGitStatuses) OS.syncGitStatuses();
        // 恢复到工作区后，若工作区变更尚未包含这些文件，Diff 仍可正常读取
        (stash.files || []).forEach(function (f) { OS.gitState.checked[f.file] = true; });
      }
      wrap.querySelectorAll('[data-stash-id]').forEach(function (row) {
        row.addEventListener('click', function (e) {
          if (e.target.closest('[data-stash-act]')) return;
          ss0.selected = row.dataset.stashId;
          ss0.currentFile = null;
          OS.render();
        });
      });
      wrap.querySelectorAll('[data-ft-folder]').forEach(function (row) {
        row.addEventListener('click', function (e) {
          e.stopPropagation();
          var k = row.dataset.ftFolder;
          ss0.fileTreeCollapsed[k] = !ss0.fileTreeCollapsed[k];
          OS.render();
        });
      });
      wrap.querySelectorAll('[data-ft-file]').forEach(function (row) {
        row.addEventListener('click', function (e) {
          e.stopPropagation();
          ss0.currentFile = row.dataset.file;
          OS.render();
        });
      });
      wrap.querySelectorAll('[data-stash-act]').forEach(function (b) {
        b.addEventListener('click', function (e) {
          e.stopPropagation();
          var act = b.dataset.stashAct;
          var row = b.closest('[data-stash-id]');
          var id = row ? row.dataset.stashId : ss0.selected;
          var hit = stashById(id);
          if (!hit.item) return;
          var g2 = hit.g, idx = hit.idx, stash = hit.item;
          if (act === 'apply') {
            stashRestore(stash);
            OS.toast('已应用 Stash', (stash.message || stash.id) + ' · 保留记录', 'success');
            OS.render();
          } else if (act === 'pop') {
            OS.confirm('弹出 Stash', '将应用 <b>' + esc(stash.id + ' · ' + (stash.message || '')) + '</b> 的更改并删除这条记录。', function () {
              stashRestore(stash);
              g2.stashes.splice(idx, 1);
              renumberStashes(g2.stashes);
              OS.toast('已弹出 Stash', '更改已恢复到工作区', 'success');
              OS.render();
            }, '弹出');
          } else if (act === 'drop') {
            OS.confirm('删除 Stash', '确定删除 <b>' + esc(stash.id + ' · ' + (stash.message || '')) + '</b> 吗？此操作不可恢复。', function () {
              g2.stashes.splice(idx, 1);
              renumberStashes(g2.stashes);
              OS.toast('已删除 Stash', '', 'warn');
              OS.render();
            }, '删除', true);
          } else if (act === 'copy') {
            OS.copyText(stash.id + ' ' + (stash.message || ''));
          } else if (act === 'expand-all' || act === 'collapse-all') {
            var rowsNow = stash.files || [];
            OS.gitView.stashState.diffCollapsed = OS.gitView.stashState.diffCollapsed || {};
            var on = act === 'collapse-all';
            var diffRows = null;
            var sdiff = stash.diffs || {};
            var cf = ss0.currentFile;
            if (cf && sdiff[cf]) diffRows = sdiff[cf];
            if (diffRows) hunkInfo(diffRows).forEach(function (_, hi) { OS.gitView.stashState.diffCollapsed[hi] = on; });
            OS.render();
          }
        });
      });
      var hlCap = wrap.querySelector('#stash-hunks');
      if (hlCap) hlCap.addEventListener('click', function (e) {
        var h = e.target.closest('.hunk-toggle');
        if (!h || e.target.closest('.hunk-rb')) return;
        OS.gitView.stashState.diffCollapsed = OS.gitView.stashState.diffCollapsed || {};
        var idx = h.dataset.hunk;
        OS.gitView.stashState.diffCollapsed[idx] = !OS.gitView.stashState.diffCollapsed[idx];
        OS.render();
      });
      // Stash 页面：文件列表与差异之间拖动条（双击恢复默认）
      var stashRz = wrap.querySelector('#stash-resizer');
      var stashLayout = wrap.querySelector('#stash-layout');
      if (stashRz && stashLayout) {
        stashRz.addEventListener('mousedown', function (e) {
          e.preventDefault();
          var rect = stashLayout.getBoundingClientRect();
          var sideW = ss0.sideW || 300;
          stashRz.classList.add('is-dragging');
          document.body.style.cursor = 'col-resize';
          document.body.style.userSelect = 'none';
          function onMove(ev) {
            var w = ev.clientX - rect.left - sideW - 1;
            w = Math.max(150, Math.min(480, w));
            ss0.fileW = w;
            stashLayout.style.setProperty('--stash-file-w', w + 'px');
          }
          function onUp() {
            stashRz.classList.remove('is-dragging');
            document.body.style.cursor = '';
            document.body.style.userSelect = '';
            document.removeEventListener('mousemove', onMove);
            document.removeEventListener('mouseup', onUp);
          }
          document.addEventListener('mousemove', onMove);
          document.addEventListener('mouseup', onUp);
        });
        stashRz.addEventListener('dblclick', function (e) {
          e.preventDefault();
          ss0.fileW = 240;
          stashLayout.style.setProperty('--stash-file-w', '240px');
        });
      }
      // 日志交互（IDEA 风格）
      var ls = OS.gitView.logState;
      var logInput = wrap.querySelector('#git-log-filter');
      if (logInput) {
        logInput.addEventListener('input', function () {
          ls.text = logInput.value;
          OS.gitView.logFilter = ls.text;
          refreshLogList(wrap, g);
        });
      }
      var glFlag = wrap.querySelector('[data-gl-flag="case"]');
      if (glFlag) glFlag.addEventListener('click', function () { ls.caseSensitive = !ls.caseSensitive; glFlag.setAttribute('aria-pressed', !!ls.caseSensitive); refreshLogList(wrap, g); });
      // 分支 / 用户 / 日期筛选菜单
      wrap.querySelectorAll('[data-gl-filter]').forEach(function (b) {
        b.addEventListener('click', function (e) {
          e.stopPropagation();
          var kind = b.dataset.glFilter;
          var items = [];
          if (kind === 'branch') {
            items = [{ label: '全部', run: function () { ls.branch = 'all'; OS.render(); } }];
            (g.logBranches || []).filter(function (x) { return !x.folder; }).forEach(function (br) {
              items.push({ label: br.name, icon: 'git-branch', run: function () { ls.branch = br.name; OS.render(); } });
            });
          } else if (kind === 'user') {
            items = [{ label: '全部', run: function () { ls.user = 'all'; OS.render(); } }];
            (g.logUsers || []).forEach(function (u) { items.push({ label: u, icon: 'user', run: function () { ls.user = u; OS.render(); } }); });
          } else {
            items = [
              { label: '全部', run: function () { ls.date = 'all'; OS.render(); } },
              { label: '今天', run: function () { ls.date = 'today'; OS.render(); } },
              { label: '本周', run: function () { ls.date = 'week'; OS.render(); } }
            ];
          }
          var r = b.getBoundingClientRect();
          OS.showMenu(r.left, r.bottom + 2, items);
        });
      });
      // 左侧分支树筛选
      wrap.querySelectorAll('[data-lb-branch]').forEach(function (row) {
        row.addEventListener('click', function () {
          var name = row.dataset.lbBranch;
          ls.branch = name === 'HEAD' ? 'HEAD' : name;
          OS.render();
        });
      });
      wrap.querySelectorAll('[data-lb-folder]').forEach(function (row) {
        row.addEventListener('click', function (e) {
          e.stopPropagation();
          var key = row.dataset.lbFolder;
          if (key.indexOf('r:') === 0) {
            var rn = key.slice(2);
            (g.logRemotes || []).forEach(function (x) { if (x.folder === rn && x.type === 'folder') x.expanded = x.expanded === false; });
          } else {
            (g.logBranches || []).forEach(function (x) { if (x.folder === key && x.type === 'folder') x.expanded = x.expanded === false; });
          }
          OS.render();
        });
      });
      wrap.querySelectorAll('[data-lb-group]').forEach(function (row) {
        row.addEventListener('click', function (e) {
          e.stopPropagation();
          var k = row.dataset.lbGroup;
          OS.gitView.logPanel.collapsed[k] = !OS.gitView.logPanel.collapsed[k];
          OS.render();
        });
      });
      var glBranchFilter = wrap.querySelector('#gl-branch-filter');
      if (glBranchFilter) {
        glBranchFilter.addEventListener('input', function () {
          var q = glBranchFilter.value.trim().toLowerCase();
          OS.$$('.lb-row', wrap).forEach(function (r) {
            if (r.classList.contains('lb-head')) return;
            var nm = r.dataset.lbBranch || r.dataset.lbFolder || r.dataset.lbTag || r.textContent;
            r.style.display = (!q || String(nm).toLowerCase().indexOf(q) >= 0) ? '' : 'none';
          });
        });
      }
      // 提交行：单击选中并加载右侧；右键菜单
      bindLogCommitRows(wrap, g);
      // 三栏宽度：左右拖动条（左分支树 / 中提交列表 / 右文件详情）
      var glStage = wrap.querySelector('#gl-stage');
      function bindColResizer(el, side) {
        if (!el || !glStage) return;
        el.addEventListener('mousedown', function (e) {
          e.preventDefault();
          el.classList.add('is-dragging');
          document.body.style.cursor = 'col-resize';
          document.body.style.userSelect = 'none';
          var stageRect = glStage.getBoundingClientRect();
          function onMove(ev) {
            if (side === 'left') {
              var w = Math.max(150, Math.min(420, ev.clientX - stageRect.left));
              ls.sideW = w;
              glStage.style.setProperty('--gl-side-w', w + 'px');
            } else {
              var w2 = Math.max(220, Math.min(620, stageRect.right - ev.clientX));
              ls.detailW = w2;
              glStage.style.setProperty('--gl-detail-w', w2 + 'px');
            }
          }
          function onUp() {
            el.classList.remove('is-dragging');
            document.body.style.cursor = '';
            document.body.style.userSelect = '';
            document.removeEventListener('mousemove', onMove);
            document.removeEventListener('mouseup', onUp);
          }
          document.addEventListener('mousemove', onMove);
          document.addEventListener('mouseup', onUp);
        });
        el.addEventListener('dblclick', function (e) {
          e.preventDefault();
          if (side === 'left') { ls.sideW = 220; glStage.style.setProperty('--gl-side-w', '220px'); }
          else { ls.detailW = 320; glStage.style.setProperty('--gl-detail-w', '320px'); }
        });
      }
      bindColResizer(wrap.querySelector('#gl-resizer-left'), 'left');
      bindColResizer(wrap.querySelector('#gl-resizer-right'), 'right');
      // 初始化：默认选中首条提交
      if (!ls.selected || !g.log.some(function (c) { return c.hash === ls.selected; })) {
        var first = (g.log || []).filter(function (c) { return logCommitMatches(c, ls); })[0];
        ls.selected = first ? first.hash : null;
        OS.gitView.selectedLogCommit = ls.selected;
        if (first) OS.$$('.gl-commit', wrap).forEach(function (x) { x.classList.toggle('is-selected', x.dataset.log === first.hash); });
      }
      var selectedCommit = g.log.filter(function (c) { return c.hash === ls.selected; })[0];
      renderLogDetail(selectedCommit || null);
    }
  };

  // 副栏中的 Git 视图切换与更多操作（副栏由 core.js 统一渲染）
  OS.bindSubbarActions = (function (orig) {
    return function () {
      orig();
      var sub = OS.$('#subbar');
      if (!sub) return;
      var ct = OS.currentTab();
      if (!ct || ct.kind !== 'git') return;
      sub.querySelectorAll('[data-gseg]').forEach(function (b) {
        if (b.dataset.bound) return;
        b.dataset.bound = '1';
        b.addEventListener('click', function () {
          if (b.dataset.gseg === 'changes' && commitScope()) {
            OS.exitCommitScope('worktree');
            return;
          }
          OS.gitView.mode = b.dataset.gseg;
          OS.render();
        });
      });
      var more = sub.querySelector('#git-more');
      if (more && !more.dataset.bound) {
        more.dataset.bound = '1';
        more.addEventListener('click', function (e) {
          e.stopPropagation();
          OS.showMenu(e.clientX, e.clientY, [
            { label: '日志', icon: 'list-tree', run: function () { OS.gitView.mode = 'log'; OS.render(); } },
            { label: '撤销上次提交…', icon: 'rotate-ccw', run: function () { OS.confirm('撤销提交', '将撤销最近一次提交并保留更改在工作区。', function () { OS.toast('已撤销', 'last commit (演示)', 'warn'); }); } },
            { label: '分支与标签…', icon: 'git-branch', run: function () { if (OS.openBranchPop) OS.openBranchPop(more); } }
          ]);
        });
      }
    };
  })(OS.bindSubbarActions);
})();
