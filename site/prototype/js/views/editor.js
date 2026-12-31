// 编辑器视图：语法高亮、行号、诊断、查找条、外部修改 / LSP 缺失 / 加载中状态
(function () {
  var OS = window.OS;

  // 按行轻量 token 化：Java / XML / Markdown
  function escapeHtml(s) {
    return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
  }
  function tokenizeJava(line) {
    if (/^\s*\/\//.test(line)) return '<span class="tok-c">' + escapeHtml(line) + '</span>';
    var out = '';
    var re = /(\/\/.*$)|("(?:[^"\\]|\\.)*")|(@[A-Za-z]\w*)|(\b(?:package|import|public|class|private|final|void|return|throw|new|if|for|this|static|extends|implements)\b)|(\b[A-Z][A-Za-z0-9_]*\b)|(\b[a-z]\w*(?=\())|(\b\d+\b)|([{}()\[\];,.])/g;
    var last = 0, m;
    while ((m = re.exec(line))) {
      out += escapeHtml(line.slice(last, m.index));
      var t = m[0], cls = 'tok-u';
      if (m[1]) cls = 'tok-c';
      else if (m[2]) cls = 'tok-s';
      else if (m[3]) cls = 'tok-a';
      else if (m[4]) cls = 'tok-k';
      else if (m[5]) cls = 'tok-t';
      else if (m[6]) cls = 'tok-f';
      else if (m[7]) cls = 'tok-n';
      out += '<span class="' + cls + '">' + escapeHtml(t) + '</span>';
      last = m.index + t.length;
    }
    return out + escapeHtml(line.slice(last));
  }
  function tokenizeXml(line) {
    var out = '', last = 0;
    var re = /(<\/?[\w:.-]+)|(>|\/>)|("[^"]*")|(\b[\w:.-]+(?==))/g, m;
    while ((m = re.exec(line))) {
      out += escapeHtml(line.slice(last, m.index));
      var cls = m[1] || m[2] ? 'tok-g' : m[3] ? 'tok-s' : 'tok-p';
      out += '<span class="' + cls + '">' + escapeHtml(m[0]) + '</span>';
      last = m.index + m[0].length;
    }
    return out + escapeHtml(line.slice(last));
  }
  function tokenizeMd(line) {
    if (/^#{1,6}\s/.test(line)) return '<span class="tok-k">' + escapeHtml(line) + '</span>';
    if (/^```/.test(line)) return '<span class="tok-s">' + escapeHtml(line) + '</span>';
    if (/^\s*>/.test(line)) return '<span class="tok-c">' + escapeHtml(line) + '</span>';
    return escapeHtml(line).replace(/`([^`]+)`/g, '<span class="tok-s">`$1`</span>');
  }
  function tokenizeHtml(line) {
    var out = '', last = 0;
    var re = /(<\/?[\w-]+)|(\/?>)|("[^"]*")|(\b[\w-]+(?==))/g, m;
    while ((m = re.exec(line))) {
      out += escapeHtml(line.slice(last, m.index));
      var cls = m[1] || m[2] ? 'tok-g' : m[3] ? 'tok-s' : 'tok-p';
      out += '<span class="' + cls + '">' + escapeHtml(m[0]) + '</span>';
      last = m.index + m[0].length;
    }
    return out + escapeHtml(line.slice(last));
  }
  function tokenize(text, lang) {
    if (lang === 'Java') return tokenizeJava(text);
    if (lang === 'XML') return tokenizeXml(text);
    if (lang === 'HTML') return tokenizeHtml(text);
    if (lang === 'Markdown') return tokenizeMd(text);
    return escapeHtml(text);
  }
  OS.tokenize = tokenize;

  // 符号大纲：从源码解析（轻量、无 LSP 依赖）
  // 结构：{ kind, name, line, level, detail?, parent?, range? }
  OS.outlineFor = function (name) {
    var data = OS.data.code[name];
    if (!data) return [];
    var lines = data.lines, lang = data.lang, out = [];
    if (lang === 'Java') {
      var curClass = null;
      var classDepth = 0;
      var braceDepth = 0;
      lines.forEach(function (ln, i) {
        var code = ln.replace(/\/\/.*$/, '').replace(/"(?:[^"\\]|\\.)*"/g, '""');
        var cls = code.match(/^\s*(public|private|protected)?\s*(abstract\s+|final\s+|static\s+)*(class|interface|enum|record|@interface)\s+(\w+)/);
        if (cls) {
          var kind = cls[3];
          var kindMap = { class: 'class', interface: 'interface', enum: 'enum', record: 'record', '@interface': 'annotation' };
          // 类声明行可能带 `{`，先统计花括号，使后续成员深度计算正确
          var beforeBrace = braceDepth;
          for (var ci = 0; ci < code.length; ci++) { if (code[ci] === '{') braceDepth++; else if (code[ci] === '}') braceDepth = Math.max(0, braceDepth - 1); }
          curClass = { name: cls[4], kind: kindMap[kind] || 'class', startBrace: beforeBrace, bodyStart: i + 1 };
          out.push({ kind: curClass.kind, name: cls[4], line: i + 1, level: 0, detail: cls[3], parent: null, classStart: i + 1 });
          return;
        }
        // 构造方法：返回类型不匹配、方法名与当前类同名
        var ctor = code.match(/^\s*(public|private|protected)\s+(\w+)\s*\(([^)]*)\)/);
        if (ctor && curClass && ctor[2] === curClass.name) {
          var cparams = ctor[3].trim();
          out.push({ kind: 'constructor', name: ctor[2], line: i + 1, level: 1, detail: (cparams ? '(' + cparams + ')' : '()'), params: cparams, parent: curClass.name });
          return;
        }
        // 方法：修饰符 + 返回类型 + 方法名 + 参数
        var mm = code.match(/^\s*(public|private|protected)?\s*(static\s+)?(abstract\s+)?([\w<>\[\], ?]+?)\s+(\w+)\s*\(([^)]*)\)/);
        if (mm && !/^\s*(if|for|while|switch|return|throw|new|else|try|catch)\b/.test(code) && !/\bnew\b/.test(code) && !/^\s*\w+\s*=/.test(code)) {
          var params = mm[6].trim();
          var detail = (mm[2] ? 'static ' : '') + mm[4].trim() + (params ? ' (' + params + ')' : '()');
          out.push({ kind: 'method', name: mm[5], line: i + 1, level: 1, detail: detail, returnType: mm[4].trim(), params: params, parent: curClass ? curClass.name : null });
          return;
        }
        // 字段：私有/公开 字段声明（类级别）
        var ff = code.match(/^\s*(public|private|protected)\s*(static\s+)?(final\s+)?([\w<>\[\], ?]+?)\s+(\w+)\s*(?:=.+)?;\s*$/);
        if (ff && curClass && braceDepth === curClass.startBrace + 1) {
          out.push({ kind: 'field', name: ff[5], line: i + 1, level: 1, detail: (ff[1] ? ff[1] + ' ' : '') + (ff[2] ? 'static ' : '') + (ff[3] ? 'final ' : '') + ff[4].trim(), parent: curClass.name });
          return;
        }
        // 枚举常量（类为 enum 且当前在枚举体内，形如 CREATED, 或 CREATED(...)）
        if (curClass && curClass.kind === 'enum' && braceDepth === curClass.startBrace + 1) {
          var em = code.match(/^\s*([A-Z][A-Z0-9_]*)\s*(?:\(([^)]*)\))?\s*(?:,|;)?/);
          if (em) { out.push({ kind: 'constant', name: em[1], line: i + 1, level: 1, detail: em[2] ? '(' + em[2].trim() + ')' : '', parent: curClass.name }); return; }
        }
        // 跟踪花括号深度（粗略）
        for (var k = 0; k < code.length; k++) {
          if (code[k] === '{') braceDepth++;
          else if (code[k] === '}') braceDepth = Math.max(0, braceDepth - 1);
        }
      });
    } else if (lang === 'XML') {
      lines.forEach(function (ln, i) {
        var m = ln.match(/^\s*<(\w+)[^>]*>/);
        if (m && m[1] !== 'dependency' && m[1] !== 'groupId' && m[1] !== 'artifactId' && m[1] !== 'version') out.push({ kind: 'tag', name: m[1], line: i + 1, level: 0 });
      });
    } else if (lang === 'HTML') {
      lines.forEach(function (ln, i) {
        var h = ln.match(/^\s*<(h[1-6])[^>]*>(.*)/);
        if (h) { out.push({ kind: 'heading', name: h[2].replace(/<[^>]*>.*/, '').trim() || h[1], line: i + 1, level: +(h[1][1]) - 1 }); return; }
        var t = ln.match(/^\s*<(title|table|header|nav|main|section|form|footer)[^>]*>(.*)/);
        if (t) out.push({ kind: 'tag', name: t[1] + (t[2] ? ' · ' + t[2].replace(/<[^>]*>.*/, '').trim() : ''), line: i + 1, level: 1 });
      });
    } else if (lang === 'Markdown') {
      var inCode = false;
      lines.forEach(function (ln, i) {
        if (/^\s*```/.test(ln)) { inCode = !inCode; return; }
        if (inCode) return;
        var m = ln.match(/^(#{1,6})\s+(.*)/);
        if (m) out.push({ kind: 'heading', name: m[2].replace(/`/g, '').trim(), line: i + 1, level: m[1].length - 1 });
      });
    } else if (lang === 'YAML') {
      lines.forEach(function (ln, i) {
        var m = ln.match(/^(\s*)([\w.-]+):\s*(.*)$/);
        if (m) out.push({ kind: 'key', name: m[2], line: i + 1, level: Math.floor(m[1].length / 2), detail: m[3].trim() });
      });
    } else if (lang === 'TypeScript' || lang === 'JavaScript') {
      lines.forEach(function (ln, i) {
        var code = ln.replace(/\/\/.*$/, '');
        var c = code.match(/^\s*(export\s+)?(default\s+)?(abstract\s+)?(class|interface|enum|type)\s+(\w+)/);
        if (c) { out.push({ kind: c[4] === 'type' ? 'record' : c[4], name: c[5], line: i + 1, level: 0, detail: c[4] }); return; }
        var f = code.match(/^\s*(export\s+)?(async\s+)?function\s+(\w+)\s*\(([^)]*)\)/);
        if (f) { out.push({ kind: 'method', name: f[3], line: i + 1, level: 1, detail: '(' + f[4].trim() + ')', params: f[4].trim(), parent: null }); return; }
        var m = code.match(/^\s*(public|private|protected)?\s*(static\s+)?(readonly\s+)?(async\s+)?(get\s+|set\s+)?(\w+)\s*\(([^)]*)\)\s*(?::\s*[\w<>\[\]| ]+)?\s*\{/);
        if (m && !/^\s*(if|for|while|switch|return|catch)\b/.test(code)) { out.push({ kind: 'method', name: m[6], line: i + 1, level: 1, detail: '(' + m[7].trim() + ')', params: m[7].trim(), parent: null }); return; }
        var fld = code.match(/^\s*(public|private|protected)?\s*(static\s+)?(readonly\s+)?(const|let|var)\s+(\w+)/);
        if (fld) out.push({ kind: 'field', name: fld[5], line: i + 1, level: 1, detail: fld[4], parent: null });
      });
    } else if (lang === 'CSS') {
      lines.forEach(function (ln, i) {
        var m = ln.match(/^\s*([.#]?[\w-]+(?:[\s,]+[.#]?[\w-]+)*)\s*\{/);
        if (m) out.push({ kind: 'tag', name: m[1].trim(), line: i + 1, level: 0 });
      });
    } else if (lang === 'JSON') {
      lines.forEach(function (ln, i) {
        var m = ln.match(/^(\s*)"([^"]+)"\s*:/);
        if (m) out.push({ kind: 'key', name: m[2], line: i + 1, level: Math.floor(m[1].length / 2) });
      });
    } else if (lang === 'TOML') {
      lines.forEach(function (ln, i) {
        var m = ln.match(/^\s*\[([^\]]+)\]/);
        if (m) out.push({ kind: 'key', name: m[1], line: i + 1, level: 0 });
        else { var kv = ln.match(/^\s*([\w.-]+)\s*=/); if (kv) out.push({ kind: 'key', name: kv[1], line: i + 1, level: 1 }); }
      });
    }
    return out;
  };
  OS.outlineFilter = '';

  OS.views.editor = {
    render: function (host, tab, ctx) {
      var st = OS.state;
      ctx = ctx || {};
      var pane = ctx.pane || 'primary';
      var name = tab.payload.name;
      var data = OS.data.code[name];
      var sc = st.scenario.editor;
      var lines = data ? data.lines.slice() : ['// 空文件'];
      var problems = data ? (data.problems || []) : [];
      var lang = data ? data.lang : 'Text';
      var findOpen = OS.findOpen && OS.currentTabId() === tab.id;
      var q = OS.findQuery || '';
      var wrapClass = ctx.pane ? 'view pane-view' : 'view';
      var wrapOn = !!(OS.wrapFiles && OS.wrapFiles[name]);
      var previewOn = !!(tab.payload && tab.payload.previewOn) && (lang === 'Markdown' || lang === 'HTML');
      var mdMode = (tab.payload && tab.payload.mdMode) || 'source';

      // 切换文件时重置当前行跟踪（行号属于上一个文件，不能沿用）
      if (OS.filemapLineFile !== name) { OS.filemapLineFile = name; OS.outlineCurrentLine = 1; }
      var wrap = document.createElement('div');
      wrap.className = wrapClass;
      wrap.dataset.view = name;
      wrap.dataset.pane = pane;
      wrap.setAttribute('data-active', '');
      wrap.style.cssText = 'display:flex;flex-direction:column;flex:1;min-height:0;min-width:0';

      var html = '';
      if (previewOn) {
        if (lang === 'HTML') {
          wrap.innerHTML = '<div class="browser-page" style="display:block;padding:0"><div style="padding:16px"><iframe title="HTML 预览" style="width:100%;height:calc(100vh - 220px);border:1px solid var(--border);border-radius:8px;background:#fff" sandbox srcdoc="' + OS.esc(OS.data.htmlPreview) + '"></iframe></div></div>';
        } else {
          var note = OS.kbNoteById('order-timeout');
          var noteSrc = (OS.data.noteBody['order-timeout'] || {}).source || '';
          wrap.innerHTML = '<div class="preview-wrap"><div class="preview-paper">' + (OS.kbMarkdownToHtml ? OS.kbMarkdownToHtml(noteSrc, note) : '<p>预览</p>') + '</div></div>';
        }
        host.appendChild(wrap);
        if (OS.kbBindRendered) OS.kbBindRendered(wrap, 'order-timeout');
        return;
      }
      if (lang === 'Markdown' && mdMode === 'preview') {
        var noteP = OS.kbNoteById('order-timeout');
        var noteSrcP = (OS.data.noteBody['order-timeout'] || {}).source || '';
        wrap.innerHTML = '<div class="preview-wrap"><div class="preview-paper">' + (OS.kbMarkdownToHtml ? OS.kbMarkdownToHtml(noteSrcP, noteP) : '<p>预览</p>') + '</div></div>';
        host.appendChild(wrap);
        if (OS.kbBindRendered) OS.kbBindRendered(wrap, 'order-timeout');
        return;
      }
      if (lang === 'Markdown' && mdMode === 'edit') {
        // 所见即所得编辑：富文本区域 + 简易工具栏（演示）
        wrap.innerHTML = '<div class="md-wysiwyg" contenteditable="true" spellcheck="false"><h1>订单超时关闭方案</h1><p>未支付订单在 30 分钟后应自动关闭，关闭前调用 [[Spring 事务传播行为]] 中的补偿逻辑。</p><h2>方案</h2><ol><li>创建订单时写入 <code>expire_at</code> 字段</li><li>定时任务每 5 分钟扫描一次，分批关闭</li><li>关单失败记录告警指标</li></ol><p>超时阈值 <span class="katex">T = 30 × 60</span> 秒。</p></div>';
        host.appendChild(wrap);
        wrap.querySelectorAll('[data-md-tool]').forEach(function () {});
        return;
      }
      // 状态横幅
      if (sc === 'external') {
        html += '<div class="banner warn" style="margin:8px 10px 0;flex:none">' + OS.icon('triangle-alert', 'ico-sm') +
          '<span class="grow">该文件已被外部程序修改，磁盘内容与编辑器不一致。</span>' +
          '<button class="btn btn-sm" data-ed="reload">重新加载</button>' +
          '<button class="btn btn-sm" data-ed="diff">比较</button>' +
          '<button class="btn btn-ghost btn-sm" data-ed="ignore">忽略</button></div>';
      }
      if (sc === 'lsp-missing') {
        html += '<div class="banner warn" style="margin:8px 10px 0;flex:none">' + OS.icon('triangle-alert', 'ico-sm') +
          '<span class="grow">未在本机环境找到 Java 语言服务器（jdtls）。请安装 JDK 17+ 并配置语言服务器路径。</span><button class="btn btn-sm" data-ed="lsp-settings">打开设置</button></div>';
      }
      if (sc === 'loading') {
        wrap.innerHTML = '<div class="empty-state" style="flex:1"><span class="spinner" style="display:inline-block;margin-bottom:10px"></span><strong>正在打开 ' + OS.esc(name) + '…</strong><p>读取文件并初始化语法高亮</p></div>';
        host.appendChild(wrap);
        return;
      }
      if (findOpen) {
        html += '<div class="find-bar" id="find-bar"><div class="find-row">' +
          '<input class="find-input" id="find-q" placeholder="查找" value="' + OS.esc(q) + '" autocomplete="off">' +
          '<button class="find-toggle" title="区分大小写" aria-label="区分大小写" aria-pressed="' + (OS.findCase ? 'true' : 'false') + '" data-ff="case">Aa</button>' +
          '<button class="find-toggle" title="全词匹配" aria-label="全词匹配" aria-pressed="false" data-ff="word">ab</button>' +
          '<span class="find-count" id="find-count"></span>' +
          '<button class="icon-btn" title="上一个匹配项" aria-label="上一个匹配项" data-fn="prev">' + OS.icon('arrow-up', 'ico-sm') + '</button>' +
          '<button class="icon-btn" title="下一个匹配项" aria-label="下一个匹配项" data-fn="next">' + OS.icon('arrow-down', 'ico-sm') + '</button>' +
          '<button class="icon-btn" title="关闭查找" aria-label="关闭查找" data-fn="close">' + OS.icon('close', 'ico-sm') + '</button>' +
          '</div><div class="find-row"><button class="find-toggle" title="切换替换" aria-label="切换替换" data-fn="toggle-replace">' + OS.icon('replace', 'ico-sm') + '</button>' +
          '<input class="find-input" id="find-replace" placeholder="替换为"></div></div>';
      }
      // 代码区
      var matchCount = 0;
      function lineSev(ln) {
        var ps = problems.filter(function (p) { return p.line === ln; });
        if (!ps.length) return '';
        if (ps.some(function (p) { return p.sev === 'err'; })) return 'err';
        if (ps.some(function (p) { return p.sev === 'warn'; })) return 'warn';
        return 'info';
      }
      var codeHtml = lines.map(function (line, i) {
        var ln = i + 1;
        var lsev = lineSev(ln);
        var cls = 'line' + (ln === 1 ? ' cur' : '') + (lsev ? ' ' + lsev : '');
        var inner = tokenize(line, lang);
        if (findOpen && q) {
          var re = new RegExp(q.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), OS.findCase ? 'g' : 'gi');
          inner = inner.replace(re, function (m) { matchCount++; return '<span class="hit">' + m + '</span>'; });
        }
        return '<span class="' + cls + '">' + (inner || ' ') + '</span>';
      }).join('');
      var gutterHtml = lines.map(function (_, i) {
        var ln = i + 1;
        var lsev = lineSev(ln);
        return '<span class="ln' + (ln === 1 ? ' cur' : '') + (lsev ? ' ' + lsev : '') + '">' + ln + '</span>';
      }).join('');
      html += '<div class="editor-scroll" id="editor-scroll"><div class="editor-body' + (wrapOn ? ' wrap-on' : '') + '"><div class="gutter">' + gutterHtml + '</div><div class="code" contenteditable="true" spellcheck="false" id="editor-code">' + codeHtml + '</div></div></div>';
      wrap.innerHTML = html;
      host.appendChild(wrap);

      // 事件绑定
      var code = wrap.querySelector('#editor-code');
      if (code) {
        code.addEventListener('click', function () { updateCursorLine(); });
        code.addEventListener('keyup', function () { updateCursorLine(); });
        function updateCursorLine() {
          var sel = window.getSelection();
          if (!sel || !sel.rangeCount) return;
          var range = sel.getRangeAt(0);
          var node = range.startContainer;
          var lineEl = node.nodeType === 1 ? node.closest('.line') : node.parentElement && node.parentElement.closest('.line');
          if (!lineEl) return;
          var allLines = Array.prototype.slice.call(code.querySelectorAll('.line'));
          var idx = allLines.indexOf(lineEl);
          if (idx < 0) return;
          var ln = idx + 1;
          if (OS.outlineCurrentLine !== ln) {
            OS.outlineCurrentLine = ln;
            OS.$$('.gutter .ln, .code .line', wrap).forEach(function (x) { x.classList.remove('cur'); });
            var g = wrap.querySelectorAll('.gutter .ln')[idx]; var c = allLines[idx];
            if (g) g.classList.add('cur'); if (c) c.classList.add('cur');
            if (OS.state.side === 'outline' && !OS.state.sideCollapsed) {
              OS.$$('#side-body .outline-item').forEach(function (b) { b.classList.toggle('is-current', +b.dataset.outlineLine === ln); });
            }
            if (OS.filemapSyncView) OS.filemapSyncView();
          }
        }
        code.addEventListener('input', function () {
          var t = tab;
          if (t) { t.dirty = true; }
          var tabEl = document.querySelector('.tab[data-tab="' + CSS.escape(tab.id) + '"]');
          if (tabEl && !tabEl.querySelector('.dirty-dot')) {
            var lbl = tabEl.querySelector('.tab-label');
            if (lbl) lbl.insertAdjacentHTML('afterend', '<span class="dirty-dot"></span>');
          }
        });
      }
      wrap.querySelectorAll('[data-ed]').forEach(function (b) {
        b.addEventListener('click', function () {
          var k = b.dataset.ed;
          if (k === 'reload') { st.scenario.editor = 'normal'; OS.toast('已重新加载', name, 'success'); OS.render(); }
          else if (k === 'diff') { st.scenario.editor = 'normal'; OS.openTab({ id: 'view:git', label: 'Git 变更', kind: 'git', payload: { file: data ? data.path : name } }, { preview: false }); }
          else if (k === 'ignore') { st.scenario.editor = 'normal'; OS.render(); }
          else if (k === 'lsp-settings') { OS.setStateScreen('settings'); setTimeout(function () { OS.showSettingsCat && OS.showSettingsCat('lsp'); }, 0); }
        });
      });
      if (findOpen) {
        var input = wrap.querySelector('#find-q');
        var countEl = wrap.querySelector('#find-count');
        if (countEl) { countEl.textContent = matchCount ? '1 / ' + matchCount : '无结果'; countEl.dataset.empty = matchCount ? 'false' : 'true'; }
        input.addEventListener('input', function () { OS.findQuery = input.value; OS.render(); setTimeout(function () { var el = OS.$('#find-q'); if (el) { el.focus(); el.setSelectionRange(el.value.length, el.value.length); } }, 0); });
        input.addEventListener('keydown', function (e) {
          if (e.key === 'Enter') { e.preventDefault(); OS.toast('下一个匹配项', '查找演示：共 ' + matchCount + ' 处', 'info'); }
          if (e.key === 'Escape') { OS.findOpen = false; OS.render(); }
        });
        wrap.querySelectorAll('[data-fn]').forEach(function (b) {
          b.addEventListener('click', function () {
            var k = b.dataset.fn;
            if (k === 'close') { OS.findOpen = false; OS.render(); }
            else if (k === 'prev' || k === 'next') { OS.toast(k === 'next' ? '下一个匹配项' : '上一个匹配项', matchCount ? '查找演示：共 ' + matchCount + ' 处' : '无结果', 'info'); }
            else if (k === 'toggle-replace') { OS.toast('替换', '演示原型中略过替换执行', 'info'); }
          });
        });
        wrap.querySelectorAll('[data-ff]').forEach(function (b) {
          b.addEventListener('click', function () {
            if (b.dataset.ff === 'case') { OS.findCase = !OS.findCase; OS.render(); }
            else { OS.toast('全词匹配', '演示原型中未实现过滤', 'info'); }
          });
        });
        setTimeout(function () { input.focus(); }, 0);
      }
      // 点击行号定位光标行
      wrap.querySelectorAll('.gutter .ln').forEach(function (lnEl, i) {
        lnEl.addEventListener('click', function () {
          wrap.querySelectorAll('.gutter .ln.cur, .code .line.cur').forEach(function (x) { x.classList.remove('cur'); });
          lnEl.classList.add('cur');
          var cl = wrap.querySelectorAll('.code .line')[i];
          if (cl) cl.classList.add('cur');
          OS.outlineCurrentLine = i + 1;
          if (OS.state.side === 'outline' && !OS.state.sideCollapsed) OS.render();
          if (OS.filemapSyncView) OS.filemapSyncView();
        });
      });
    }
  };

  // 从大纲跳转到指定行：在当前活动窗格定位并高亮该行
  OS.gotoLine = function (name, line) {
    var st = OS.state;
    var tab = OS.currentTab();
    if (!tab || tab.kind !== 'editor' || tab.payload.name !== name) {
      var inTabs = st.tabs.filter(function (t) { return t.id === 'file:' + name; })[0];
      if (inTabs) { OS.selectTab(inTabs.id); tab = OS.currentTab(); }
      else if (st.splitTab === name) { st.activePane = 'secondary'; OS.render(); tab = OS.currentTab(); }
      if (!tab || tab.payload.name !== name) return;
    }
    var selector = st.splitTab ? '.editor-pane[data-pane="' + (st.activePane === 'secondary' ? 'secondary' : 'primary') + '"]' : '#main-view';
    var host = document.querySelector(selector) || document.querySelector('#main-view');
    var wrap = host.querySelector('.view[data-view="' + CSS.escape(name) + '"]') || document.querySelector('.view[data-view="' + CSS.escape(name) + '"]');
    if (!wrap) return;
    wrap.querySelectorAll('.gutter .ln.cur, .code .line.cur').forEach(function (x) { x.classList.remove('cur'); });
    var gutterLines = wrap.querySelectorAll('.gutter .ln');
    var codeLines = wrap.querySelectorAll('.code .line');
    var gl = gutterLines[line - 1] || gutterLines[0];
    var cl = codeLines[line - 1] || codeLines[0];
    if (gl) gl.classList.add('cur');
    if (cl) { cl.classList.add('cur'); cl.scrollIntoView({ block: 'center' }); }
    OS.outlineCurrentLine = line;
    if (OS.state.side === 'outline' && !OS.state.sideCollapsed) {
      OS.$$('#side-body .outline-item').forEach(function (b) { b.classList.toggle('is-current', +b.dataset.outlineLine === line); });
    }
    if (OS.filemapSyncView) OS.filemapSyncView();
  };

  OS.toggleFindBar = function () {
    if (OS.findOpen) { OS.findOpen = false; OS.render(); return; }
    var tab = OS.currentTab();
    if (!tab || tab.kind !== 'editor') return;
    OS.findOpen = true;
    OS.findQuery = '';
    OS.render();
  };
})();
