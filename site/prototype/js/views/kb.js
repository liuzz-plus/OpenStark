// 知识库视图：笔记（.md / .txt / .html 可编辑 + 可渲染）、附件（任意文件，仅渲染）、Markdown 渲染与 ![[ ]] 内嵌
(function () {
  var OS = window.OS;

  var IMG_EXT = ['png', 'jpg', 'jpeg', 'gif', 'webp', 'svg', 'bmp', 'ico'];
  var AUD_EXT = ['mp3', 'wav', 'ogg', 'm4a', 'flac', 'aac'];
  var VID_EXT = ['mp4', 'webm', 'mov', 'mkv', 'avi'];
  var WORD_EXT = ['doc', 'docx', 'rtf', 'odt'];
  var EXCEL_EXT = ['xls', 'xlsx', 'csv', 'ods'];
  var PPT_EXT = ['ppt', 'pptx', 'odp'];
  var ARCHIVE_EXT = ['zip', 'rar', '7z', 'tar', 'gz'];
  var TEXT_EXT = ['txt', 'md', 'html', 'htm', 'java', 'xml', 'yml', 'yaml', 'json', 'css', 'js', 'ts', 'py', 'rs', 'go', 'log', 'properties', 'sql', 'sh', 'bat', 'toml', 'ini'];

  function extOf(name) { return (String(name || '').split('.').pop() || '').toLowerCase(); }

  OS.kbKindOf = function (name) {
    var ext = extOf(name);
    if (IMG_EXT.indexOf(ext) >= 0) return 'image';
    if (ext === 'pdf') return 'pdf';
    if (AUD_EXT.indexOf(ext) >= 0) return 'audio';
    if (VID_EXT.indexOf(ext) >= 0) return 'video';
    if (WORD_EXT.indexOf(ext) >= 0) return 'word';
    if (EXCEL_EXT.indexOf(ext) >= 0) return 'excel';
    if (PPT_EXT.indexOf(ext) >= 0) return 'ppt';
    if (ARCHIVE_EXT.indexOf(ext) >= 0) return 'archive';
    if (TEXT_EXT.indexOf(ext) >= 0) return 'text';
    return 'file';
  };
  OS.kbKindLabel = {
    image: '图片', pdf: 'PDF 文档', audio: '音频', video: '视频',
    word: 'Word 文档', excel: '表格', ppt: '演示文稿', archive: '压缩包', text: '文本', file: '文件'
  };

  // 笔记支持类型：可编辑且可渲染
  OS.kbNoteType = function (ext) {
    if (ext === 'txt') return { edit: true, render: true, label: '纯文本' };
    if (ext === 'html' || ext === 'htm') return { edit: true, render: true, label: 'HTML' };
    return { edit: true, render: true, label: 'Markdown' };
  };
  OS.kbNoteExt = function (n) { return (n && n.ext) || 'md'; };
  OS.kbNoteById = function (id) {
    return (OS.data.notes || []).filter(function (n) { return n.id === id; })[0] || null;
  };
  OS.kbAttachmentsOf = function (noteId) {
    return (OS.data.attachments || []).filter(function (a) { return a.noteId === noteId; });
  };
  OS.kbFindAttachment = function (noteId, name) {
    var list = OS.kbAttachmentsOf(noteId).filter(function (a) { return a.name === name; })[0];
    if (list) return list;
    return (OS.data.attachments || []).filter(function (a) { return a.name === name; })[0] || null;
  };
  OS.kbAttachmentById = function (id) {
    return (OS.data.attachments || []).filter(function (a) { return a.id === id; })[0] || null;
  };
  // 附件目录：与笔记同名，位于笔记同级目录，目录不显示在知识库树中
  OS.kbAttachDir = function (note) {
    return note ? (note.path || note.title) : '';
  };

  function findNoteByTitle(title) {
    var list = OS.data.notes || [];
    return list.filter(function (n) { return n.title === title; })[0]
      || list.filter(function (n) { return (n.path || '').split('/').pop() === title; })[0]
      || null;
  }

  function attMeta(att) {
    var parts = [OS.kbKindLabel[att.kind] || '文件'];
    if (att.size) parts.push(att.size);
    if (att.kind === 'pdf' && att.pages) parts.push(att.pages + ' 页');
    if ((att.kind === 'audio' || att.kind === 'video') && att.duration) parts.push(att.duration);
    return parts.join(' · ');
  }
  OS.kbAttMeta = attMeta;

  function placeholderSvg(name) {
    return '<svg viewBox="0 0 520 260" xmlns="http://www.w3.org/2000/svg"><rect width="520" height="260" rx="12" fill="#eef1f6"/>' +
      '<g transform="translate(260 118)" fill="none" stroke="#b8bfca" stroke-width="3"><rect x="-36" y="-26" width="72" height="52" rx="6"/><circle cx="-12" cy="-6" r="6"/><path d="M-24 20 L-4 2 L12 16 L24 6 L34 16"/></g>' +
      '<text x="260" y="176" text-anchor="middle" font-family="system-ui,sans-serif" font-size="13" fill="#7a879c">' + OS.esc(name || '图片') + '</text></svg>';
  }

  // ===== Markdown 渲染（含双链 [[]]、内嵌 ![[]]、标签、公式、Mermaid、表格） =====
  function inlineMd(text, note) {
    var tokens = [];
    function hold(html) { tokens.push(html); return '\u0000' + (tokens.length - 1) + '\u0000'; }
    var s = OS.esc(text);
    // 内嵌附件 ![[name]]
    s = s.replace(/!\[\[([^\]]+)\]\]/g, function (_, name) {
      name = name.trim();
      var att = OS.kbFindAttachment(note && note.id, name) || (OS.data.attachments || []).filter(function (a) { return a.name === name; })[0];
      if (!att) return hold('<span class="kb-embed-missing" data-embed-add="' + OS.esc(name) + '" title="未找到附件，点击添加到当前笔记">![[ ' + OS.esc(name) + ' ]] 未找到附件</span>');
      return hold(embedByAtt(att));
    });
    // 双链 [[title]]
    s = s.replace(/\[\[([^\]]+)\]\]/g, function (_, title) {
      title = title.trim();
      var target = findNoteByTitle(title);
      if (target) return hold('<span class="wikilink" data-note="' + OS.esc(target.id) + '">' + OS.esc(title) + '</span>');
      return hold('<span class="wikilink is-missing" data-wikilink="' + OS.esc(title) + '" title="未找到笔记，点击创建">' + OS.esc(title) + '</span>');
    });
    // 行内代码
    s = s.replace(/`([^`]+)`/g, function (_, code) { return hold('<code>' + code + '</code>'); });
    // 外部链接 [text](url)
    s = s.replace(/\[([^\]]+)\]\(([^)\s]+)\)/g, function (_, txt, url) {
      return hold('<a class="md-link" data-href="' + url + '">' + txt + '</a>');
    });
    // 粗体 / 斜体 / 行内公式
    s = s.replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>');
    s = s.replace(/(^|[^*])\*([^*\n]+)\*/g, '$1<em>$2</em>');
    s = s.replace(/\$([^$\n]+)\$/g, '<span class="katex">$1</span>');
    return s.replace(/\u0000(\d+)\u0000/g, function (_, n) { return tokens[+n]; });
  }

  function embedByAtt(att) {
    var esc = OS.esc;
    var openAttr = ' data-att-open="' + esc(att.id) + '" title="点击打开附件预览"';
    if (att.kind === 'image') {
      return '<div class="kb-embed kb-embed-img"' + openAttr + '>' + (att.svg || placeholderSvg(att.name)) +
        '<div class="kb-embed-cap">' + esc(att.name) + ' · ' + esc(att.size || '') + '</div></div>';
    }
    if (att.kind === 'audio' || att.kind === 'video') {
      var playIcon = att.kind === 'video' ? 'play' : 'play';
      return '<div class="kb-embed kb-embed-media kb-media-card"' + openAttr + '>' +
        '<button class="kb-media-play" data-att-play="1" aria-label="播放">' + OS.icon(playIcon, 'ico-sm') + '</button>' +
        '<div class="kb-media-main"><div class="kb-media-name">' + esc(att.name) + '</div>' +
        '<div class="kb-media-bar"><span></span></div></div>' +
        '<span class="kb-media-meta">' + esc(OS.kbKindLabel[att.kind] || '') + ' · ' + esc(att.duration || '') + '</span></div>';
    }
    return '<div class="kb-embed kb-embed-file"' + openAttr + '>' +
      '<span class="kb-embed-ico">' + OS.fileIcon(att.name) + '</span>' +
      '<div class="kb-embed-main"><div class="kb-embed-name">' + esc(att.name) + '</div>' +
      '<div class="kb-embed-meta">' + esc(attMeta(att)) + '</div></div>' +
      '<span class="kb-embed-open">预览</span></div>';
  }

  function mdToHtml(src, note) {
    var lines = String(src || '').split(/\r?\n/);
    var out = [];
    var i = 0;
    while (i < lines.length) {
      var line = lines[i];
      if (/^\s*```/.test(line)) {
        var lang = line.replace(/^\s*```/, '').trim().toLowerCase();
        var buf = [];
        i++;
        while (i < lines.length && !/^\s*```/.test(lines[i])) { buf.push(lines[i]); i++; }
        i++;
        if (lang === 'mermaid') out.push('<div class="mermaid-box">' + OS.esc(buf.join('\n')) + '</div>');
        else out.push('<pre><code>' + OS.esc(buf.join('\n')) + '</code></pre>');
        continue;
      }
      if (/^\s*$/.test(line)) { i++; continue; }
      var hm = line.match(/^(#{1,6})\s+(.*)$/);
      if (hm) {
        var lv = hm[1].length;
        out.push('<h' + lv + '>' + inlineMd(hm[2], note) + '</h' + lv + '>');
        i++; continue;
      }
      if (/^\s*(---+|\*\*\*+)\s*$/.test(line)) { out.push('<hr class="kb-hr">'); i++; continue; }
      if (/^\s*>\s?/.test(line)) {
        var q = [];
        while (i < lines.length && /^\s*>\s?/.test(lines[i])) { q.push(lines[i].replace(/^\s*>\s?/, '')); i++; }
        out.push('<blockquote>' + inlineMd(q.join(' '), note) + '</blockquote>');
        continue;
      }
      if (/^\s*\|/.test(line) && i + 1 < lines.length && /^\s*\|?\s*:?-{3,}/.test(lines[i + 1])) {
        function cells(l) {
          return l.trim().replace(/^\|/, '').replace(/\|$/, '').split('|').map(function (c) { return c.trim(); });
        }
        var head = cells(line);
        i += 2;
        var rows = [];
        while (i < lines.length && /^\s*\|/.test(lines[i])) { rows.push(cells(lines[i])); i++; }
        out.push('<table><thead><tr>' + head.map(function (c) { return '<th>' + inlineMd(c, note) + '</th>'; }).join('') + '</tr></thead><tbody>' +
          rows.map(function (r) { return '<tr>' + r.map(function (c) { return '<td>' + inlineMd(c, note) + '</td>'; }).join('') + '</tr>'; }).join('') +
          '</tbody></table>');
        continue;
      }
      if (/^\s*[-*]\s+/.test(line)) {
        var items = [];
        while (i < lines.length && /^\s*[-*]\s+/.test(lines[i])) { items.push(lines[i].replace(/^\s*[-*]\s+/, '')); i++; }
        out.push('<ul>' + items.map(function (it) { return '<li>' + inlineMd(it, note) + '</li>'; }).join('') + '</ul>');
        continue;
      }
      if (/^\s*\d+\.\s+/.test(line)) {
        var oitems = [];
        while (i < lines.length && /^\s*\d+\.\s+/.test(lines[i])) { oitems.push(lines[i].replace(/^\s*\d+\.\s+/, '')); i++; }
        out.push('<ol>' + oitems.map(function (it) { return '<li>' + inlineMd(it, note) + '</li>'; }).join('') + '</ol>');
        continue;
      }
      var para = [];
      while (i < lines.length && !/^\s*$/.test(lines[i]) && !/^(#{1,6})\s+/.test(lines[i]) && !/^\s*```/.test(lines[i]) &&
        !/^\s*>\s?/.test(lines[i]) && !/^\s*[-*]\s+/.test(lines[i]) && !/^\s*\d+\.\s+/.test(lines[i]) && !/^\s*\|/.test(lines[i])) {
        para.push(lines[i]); i++;
      }
      if (para.length) out.push('<p>' + inlineMd(para.join('\n'), note) + '</p>');
    }
    return out.join('\n');
  }

  // 按笔记类型返回可渲染 HTML（md 走 Markdown 渲染，txt 纯文本，html 由视图层用 iframe）
  OS.kbNoteHtml = function (noteId) {
    var n = OS.kbNoteById(noteId);
    var nb = OS.data.noteBody[noteId] || {};
    var ext = OS.kbNoteExt(n);
    var src = nb.source || '';
    if (ext === 'txt') return '<pre class="kb-txt-view">' + OS.esc(src) + '</pre>';
    return mdToHtml(src, n);
  };
  OS.kbMarkdownToHtml = mdToHtml;

  // 渲染结果事件绑定：双链跳转/新建、外部链接、内嵌附件、缺失附件创建、媒体播放
  OS.kbBindRendered = function (root, noteId) {
    var note = OS.kbNoteById(noteId);
    root.querySelectorAll('.wikilink').forEach(function (el) {
      el.addEventListener('click', function () {
        if (el.dataset.note) { OS.openKbNote(el.dataset.note); return; }
        var title = el.dataset.wikilink;
        if (!title) return;
        var id = 'note-' + Date.now();
        var dir = note && note.path.indexOf('/') >= 0 ? note.path.slice(0, note.path.lastIndexOf('/')) : '';
        var path = dir ? dir + '/' + title : title;
        OS.data.notes.push({ id: id, title: title, ext: 'md', path: path, tags: [], excerpt: '', updated: '刚刚', kb: note && note.kb ? note.kb : '' });
        OS.data.noteBody[id] = { title: title, tags: [], source: '# ' + title + '\n\n', backlinks: [] };
        OS.toast('已创建笔记', title + '.md', 'success');
        OS.openKbNote(id, { pin: true });
      });
    });
    root.querySelectorAll('.md-link').forEach(function (a) {
      a.addEventListener('click', function (e) { e.preventDefault(); OS.openBrowserTab(a.dataset.href); });
    });
    root.querySelectorAll('[data-att-open]').forEach(function (el) {
      el.addEventListener('click', function (e) {
        if (e.target.closest('[data-att-play]')) return;
        var att = OS.kbAttachmentById(el.dataset.attOpen);
        if (att) OS.openKbAttachment(att);
      });
    });
    root.querySelectorAll('[data-att-play]').forEach(function (btn) {
      btn.addEventListener('click', function (e) {
        e.stopPropagation();
        var card = btn.closest('.kb-media-card, .kb-embed-media');
        if (!card) return;
        card.classList.toggle('is-playing');
        btn.setAttribute('aria-label', card.classList.contains('is-playing') ? '暂停' : '播放');
      });
    });
    root.querySelectorAll('[data-embed-add]').forEach(function (el) {
      el.addEventListener('click', function () {
        if (!note) return;
        var name = el.dataset.embedAdd;
        var att = addAttachmentForNote(note.id, name);
        OS.toast('已添加附件', name + ' · 存放于 ' + OS.kbAttachDir(note) + '/', 'success');
        OS.render();
      });
    });
  };

  function addAttachmentForNote(noteId, name) {
    OS.data.attachments = OS.data.attachments || [];
    var att = {
      id: 'att-' + Date.now() + '-' + Math.floor(Math.random() * 900 + 100),
      noteId: noteId, name: name, ext: extOf(name), size: '—', kind: OS.kbKindOf(name)
    };
    OS.data.attachments.push(att);
    return att;
  }
  OS.kbAddAttachment = addAttachmentForNote;

  // 卡片式打开标签：单击临时 / 双击固定（与资源管理器文件打开机制一致）
  function openTempTab(tab, opts) {
    opts = opts || {};
    var st = OS.state;
    if (opts.pin) { OS.openTab(tab, { preview: false }); return; }
    var existing = st.tabs.filter(function (t) { return t.id === tab.id; })[0];
    if (existing) {
      existing.preview = false;
      st.activeTab = existing.id;
      st.activePane = 'primary';
      OS.render();
      return;
    }
    var tempIdx = st.tabs.findIndex(function (t) { return t.preview; });
    if (tempIdx >= 0) st.tabs.splice(tempIdx, 1, tab);
    else st.tabs.push(tab);
    st.activeTab = tab.id;
    st.activePane = 'primary';
    OS.render();
  }

  OS.openKbNote = function (id, opts) {
    var n = OS.kbNoteById(id);
    if (!n) return;
    OS.kbCurrent = id;
    var ext = OS.kbNoteExt(n);
    var tab = { id: 'note:' + id, label: n.title + '.' + ext, kind: 'note', payload: { noteId: id }, preview: true };
    openTempTab(tab, opts);
  };
  OS.openKbAttachment = function (att, opts) {
    if (!att) return;
    var tab = { id: 'att:' + att.id, label: att.name, kind: 'attachment', payload: { attId: att.id }, preview: true };
    openTempTab(tab, opts);
  };

  OS.kbDefaultMode = { md: 'preview', html: 'preview', txt: 'edit' };

  function notePreviewHtml(note, source) {
    var ext = OS.kbNoteExt(note);
    if (ext === 'html' || ext === 'htm') {
      return '<div class="kb-html-preview"><iframe title="HTML 预览" sandbox srcdoc="' + OS.esc(source) + '"></iframe></div>';
    }
    if (ext === 'txt') {
      return '<div class="preview-wrap kb-txt-wrap"><pre class="kb-txt-view">' + OS.esc(source) + '</pre></div>';
    }
    return '<div class="preview-wrap kb-note-preview"><div class="preview-paper kb-paper">' + mdToHtml(source, note) + '</div></div>';
  }

  // ===== 笔记标签视图：可编辑（源码/编辑）与可渲染（预览/分屏） =====
  OS.views.note = {
    render: function (host, tab) {
      var note = OS.kbNoteById(tab.payload.noteId);
      var wrap = document.createElement('div');
      wrap.className = 'view';
      wrap.dataset.view = 'note-' + (note ? note.id : 'missing');
      wrap.setAttribute('data-active', '');
      wrap.style.cssText = 'display:flex;flex-direction:column;flex:1;min-height:0;min-width:0';
      if (!note) {
        wrap.innerHTML = '<div class="empty-state" style="flex:1"><strong>笔记不存在</strong><p>该笔记可能已被删除。</p></div>';
        host.appendChild(wrap);
        return;
      }
      var ext = OS.kbNoteExt(note);
      var mode = tab.payload.mode || OS.kbDefaultMode[ext] || 'preview';
      var nb = OS.data.noteBody[note.id] || (OS.data.noteBody[note.id] = { title: note.title, tags: [], source: '', backlinks: [] });
      var source = nb.source || '';
      function editorPane(id) {
        return '<div class="kb-edit-pane" id="' + id + '"><textarea class="kb-src-editor" id="kb-src-editor" spellcheck="false" aria-label="编辑源文件">' + OS.esc(source) + '</textarea></div>';
      }
      function previewPane(id) {
        return '<div class="kb-preview-pane" id="' + id + '">' + notePreviewHtml(note, source) + '</div>';
      }
      if (mode === 'split' && (ext === 'md' || ext === 'txt')) {
        wrap.innerHTML = '<div class="kb-split"><div class="kb-split-l">' + editorPane('kb-edit-pane') + '</div><div class="kb-split-r">' + previewPane('kb-preview-pane') + '</div></div>';
      } else if (mode === 'edit') {
        wrap.innerHTML = editorPane('kb-edit-pane');
      } else {
        wrap.innerHTML = previewPane('kb-preview-pane');
      }
      host.appendChild(wrap);
      var ta = wrap.querySelector('#kb-src-editor');
      if (ta) {
        ta.addEventListener('input', function () {
          nb.source = ta.value;
          source = ta.value;
          tab.dirty = true;
          var tabEl = document.querySelector('.tab[data-tab="' + CSS.escape(tab.id) + '"]');
          if (tabEl && !tabEl.querySelector('.dirty-dot')) {
            var lbl = tabEl.querySelector('.tab-label');
            if (lbl) lbl.insertAdjacentHTML('afterend', '<span class="dirty-dot"></span>');
          }
          var pv = wrap.querySelector('#kb-preview-pane');
          if (pv) {
            pv.innerHTML = notePreviewHtml(note, source);
            OS.kbBindRendered(pv, note.id);
          }
        });
      }
      var pvRoot = wrap.querySelector('#kb-preview-pane');
      if (pvRoot) OS.kbBindRendered(pvRoot, note.id);
    }
  };

  // ===== 附件标签视图（PDF / Word / 表格 / 演示 / 图片 / 音视频 / 文本 / 其它：只读渲染） =====
  function attViewHtml(att) {
    var name = att.name;
    if (att.kind === 'image') {
      return '<div class="img-wrap"><div class="img-box"><div class="kb-viewer-img">' + (att.svg || placeholderSvg(name)) + '</div></div></div>';
    }
    if (att.kind === 'pdf') {
      return '<div class="img-wrap kb-doc-wrap"><div class="kb-pdf-pages">' +
        '<div class="kb-pdf-page"><div class="kb-pdf-title">订单服务 API 规范</div><div class="kb-pdf-sub">order-service · v1.4.0</div>' +
        '<div class="kb-doc-h">1. 接口列表</div>' +
        '<div class="kb-pdf-row"><code>POST</code> /api/orders — 创建订单</div>' +
        '<div class="kb-pdf-row"><code>GET</code> /api/orders/{no} — 查询订单</div>' +
        '<div class="kb-pdf-row"><code>POST</code> /api/payments/prepare — 支付准备</div>' +
        '<div class="kb-doc-h">2. 超时关闭</div>' +
        '<div class="kb-pdf-line w90"></div><div class="kb-pdf-line w70"></div><div class="kb-pdf-line w80"></div>' +
        '<div class="kb-pdf-foot">1 / 2</div></div>' +
        '<div class="kb-pdf-page"><div class="kb-pdf-title">参数说明</div><div class="kb-pdf-sub">超时关闭与补偿</div>' +
        '<div class="kb-pdf-row"><code>expire.minutes</code> 超时时长，默认 30</div>' +
        '<div class="kb-pdf-row"><code>scan.cron</code> 扫描周期，默认 */5 * * * *</div>' +
        '<div class="kb-pdf-line w85"></div><div class="kb-pdf-line w60"></div><div class="kb-pdf-line w75"></div>' +
        '<div class="kb-pdf-line w50"></div>' +
        '<div class="kb-pdf-foot">2 / 2</div></div>' +
        '</div></div>';
    }
    if (att.kind === 'word') {
      return '<div class="img-wrap kb-doc-wrap"><div class="kb-doc-page"><div class="kb-doc-title">Spring 事务传播行为</div>' +
        '<p>默认传播行为 <code>REQUIRED</code>：存在事务则加入，不存在则新建。</p>' +
        '<p>关单补偿使用 <code>REQUIRES_NEW</code>，避免外层回滚导致补偿丢失。</p>' +
        '<table><thead><tr><th>传播行为</th><th>说明</th></tr></thead><tbody>' +
        '<tr><td>REQUIRED</td><td>加入当前事务，不存在则新建</td></tr>' +
        '<tr><td>REQUIRES_NEW</td><td>挂起当前事务，新建独立事务</td></tr>' +
        '<tr><td>NESTED</td><td>嵌套事务，回滚到保存点</td></tr>' +
        '</tbody></table></div></div>';
    }
    if (att.kind === 'excel') {
      return '<div class="img-wrap kb-doc-wrap"><div class="kb-xls"><div class="kb-xls-title">' + OS.esc(name) + '</div>' +
        '<table><thead><tr><th></th><th>A</th><th>B</th><th>C</th><th>D</th></tr></thead><tbody>' +
        '<tr><td class="rn">1</td><td>隔离级别</td><td>脏读</td><td>不可重复读</td><td>幻读</td></tr>' +
        '<tr><td class="rn">2</td><td>READ UNCOMMITTED</td><td>可能</td><td>可能</td><td>可能</td></tr>' +
        '<tr><td class="rn">3</td><td>READ COMMITTED</td><td>否</td><td>可能</td><td>可能</td></tr>' +
        '<tr><td class="rn">4</td><td>REPEATABLE READ</td><td>否</td><td>否</td><td>可能</td></tr>' +
        '<tr><td class="rn">5</td><td>SERIALIZABLE</td><td>否</td><td>否</td><td>否</td></tr>' +
        '</tbody></table></div></div>';
    }
    if (att.kind === 'ppt') {
      return '<div class="img-wrap kb-doc-wrap"><div class="kb-ppt-stage"><div class="kb-ppt-slide">' +
        '<div class="kb-ppt-title">知识库介绍</div>' +
        '<ul><li>本地 Markdown 笔记目录</li><li>双链与 ![[附件]] 内嵌</li><li>附件随笔记同名隐藏目录存放</li><li>多知识库管理</li></ul>' +
        '<div class="kb-ppt-foot">1 / 3</div></div></div></div>';
    }
    if (att.kind === 'audio' || att.kind === 'video') {
      var bars = '';
      for (var i = 0; i < 42; i++) bars += '<span style="height:' + (8 + ((i * 37) % 28)) + 'px"></span>';
      if (att.kind === 'video') {
        return '<div class="img-wrap kb-doc-wrap"><div class="kb-video-view"><div class="kb-video-stage">' +
          '<button class="kb-video-play" aria-label="播放">' + OS.icon('play', 'ico-lg') + '</button>' +
          '<span class="kb-video-dur">' + OS.esc(att.duration || '00:00') + '</span></div>' +
          '<div class="kb-media-view-bar"><span>' + OS.esc(name) + '</span><span>' + OS.esc(att.duration || '') + '</span></div></div></div>';
      }
      return '<div class="img-wrap kb-doc-wrap"><div class="kb-audio-view">' +
        '<div class="kb-audio-cover">' + OS.icon('file-headphone', 'ico') + '</div>' +
        '<div class="kb-audio-name">' + OS.esc(name) + '</div>' +
        '<div class="kb-audio-wave">' + bars + '</div>' +
        '<div class="kb-audio-ctrl"><button class="btn btn-sm btn-primary kb-audio-play">' + OS.icon('play', 'ico-sm') + '播放</button>' +
        '<span>00:00 / ' + OS.esc(att.duration || '00:00') + '</span></div></div></div>';
    }
    if (att.kind === 'text') {
      var code = null;
      if (extOf(name) === 'java' && OS.data.code && OS.data.code[name]) {
        code = OS.data.code[name].lines.map(function (l) { return OS.tokenize ? OS.tokenize(l, 'Java') : OS.esc(l); }).join('\n');
      }
      var body = code != null ? code : OS.esc(att.text || '（演示：' + name + ' 的文本内容）');
      return '<div class="preview-wrap"><div class="preview-paper kb-paper"><pre class="kb-code-view"><code>' + body + '</code></pre></div></div>';
    }
    if (att.kind === 'archive') {
      return '<div class="img-wrap kb-doc-wrap"><div class="kb-file-card"><span class="kb-file-ico">' + OS.fileIcon(name) + '</span>' +
        '<div class="kb-file-name">' + OS.esc(name) + '</div><div class="kb-file-meta">' + OS.esc(attMeta(att)) + '</div>' +
        '<div class="kb-file-note">压缩包作为附件保存在隐藏目录中，可完整下载或随笔记迁移。</div></div></div>';
    }
    return '<div class="img-wrap kb-doc-wrap"><div class="kb-file-card"><span class="kb-file-ico">' + OS.fileIcon(name) + '</span>' +
      '<div class="kb-file-name">' + OS.esc(name) + '</div><div class="kb-file-meta">' + OS.esc(attMeta(att)) + '</div>' +
      '<div class="kb-file-note">该文件类型不支持在线预览，已作为附件随笔记保存。</div></div></div>';
  }

  OS.views.attachment = {
    render: function (host, tab) {
      var att = OS.kbAttachmentById(tab.payload.attId);
      var wrap = document.createElement('div');
      wrap.className = 'view';
      wrap.dataset.view = 'attachment';
      wrap.setAttribute('data-active', '');
      wrap.style.cssText = 'display:flex;flex-direction:column;flex:1;min-height:0;min-width:0';
      if (!att) {
        wrap.innerHTML = '<div class="empty-state" style="flex:1"><strong>附件不存在</strong><p>该附件可能已被删除。</p></div>';
      } else {
        wrap.innerHTML = attViewHtml(att);
      }
      host.appendChild(wrap);
    }
  };

  // 附件管理弹层：列出当前笔记的附件（存放在与笔记同名的隐藏目录中），支持添加/打开/移除
  OS.openKbAttachments = function (noteId) {
    var note = OS.kbNoteById(noteId);
    if (!note) return;
    function renderList() {
      var list = OS.kbAttachmentsOf(noteId);
      var rows = list.length ? list.map(function (a) {
        return '<div class="kb-att-row" data-att-row="' + OS.esc(a.id) + '">' +
          '<span class="kb-att-ico">' + OS.fileIcon(a.name) + '</span>' +
          '<div class="kb-att-main"><div class="kb-att-name">' + OS.esc(a.name) + '</div>' +
          '<div class="kb-att-meta">' + OS.esc(attMeta(a)) + '</div></div>' +
          '<button class="btn btn-sm" data-att-open-dlg="' + OS.esc(a.id) + '">打开</button>' +
          '<button class="btn btn-sm btn-ghost" data-att-remove="' + OS.esc(a.id) + '">移除</button>' +
          '</div>';
      }).join('') : '<div class="empty-state" style="padding:18px 8px">还没有附件，在下方输入文件名添加，或在笔记中用 <code>![[文件名]]</code> 内嵌引用。</div>';
      var html = '<div class="dialog" role="dialog" aria-modal="true">' +
        '<div class="dialog-head"><h2>附件 · ' + OS.esc(note.title) + '</h2><button class="icon-btn" data-close="1" aria-label="关闭对话框">' + OS.icon('close', 'ico-sm') + '</button></div>' +
        '<div class="dialog-body">' +
        '<div class="kb-att-folder">附件目录：<code>' + OS.esc(OS.kbAttachDir(note)) + '/</code>（与笔记同名，随笔记重命名/删除，不显示在知识库目录）</div>' +
        '<div class="kb-att-list">' + rows + '</div>' +
        '<div class="kb-att-add"><input class="input" id="kb-att-name" placeholder="附件文件名，如 report.pdf" autocomplete="off" spellcheck="false">' +
        '<button class="btn btn-sm btn-primary" id="kb-att-add-btn">添加</button></div>' +
        '</div></div>';
      var ov = OS.openOverlay('kb-att', html);
      function doAdd() {
        var input = ov.querySelector('#kb-att-name');
        var val = (input.value || '').trim();
        if (!val) { input.focus(); return; }
        addAttachmentForNote(noteId, val);
        OS.toast('已添加附件', val + ' · 存放于 ' + OS.kbAttachDir(note) + '/', 'success');
        renderList();
        OS.renderSidebarOnly();
      }
      ov.querySelector('#kb-att-add-btn').addEventListener('click', doAdd);
      ov.querySelector('#kb-att-name').addEventListener('keydown', function (e) { if (e.key === 'Enter') { e.preventDefault(); doAdd(); } });
      ov.querySelectorAll('[data-att-open-dlg]').forEach(function (b) {
        b.addEventListener('click', function () {
          var att = OS.kbAttachmentById(b.dataset.attOpenDlg);
          OS.closeOverlays();
          if (att) OS.openKbAttachment(att, { pin: true });
        });
      });
      ov.querySelectorAll('[data-att-remove]').forEach(function (b) {
        b.addEventListener('click', function () {
          var id = b.dataset.attRemove;
          var att = OS.kbAttachmentById(id);
          OS.data.attachments = OS.data.attachments.filter(function (x) { return x.id !== id; });
          OS.state.tabs = OS.state.tabs.filter(function (t) { return t.id !== 'att:' + id; });
          if (att) OS.toast('已移除附件', att.name, 'warn');
          renderList();
          OS.renderSidebarOnly();
        });
      });
    }
    renderList();
  };

  // 副栏模式切换与附件入口（知识库笔记标签）
  OS.bindSubbarActions = (function (orig) {
    return function () {
      orig();
      var sub = OS.$('#subbar');
      if (!sub) return;
      var ct = OS.currentTab();
      if (!ct || ct.kind !== 'note') return;
      sub.querySelectorAll('[data-note-mode]').forEach(function (b) {
        if (b.dataset.nbound) return;
        b.dataset.nbound = '1';
        b.addEventListener('click', function () {
          ct.payload.mode = b.dataset.noteMode;
          OS.render();
        });
      });
      sub.querySelectorAll('[data-note-act="attach"]').forEach(function (b) {
        if (b.dataset.nbound) return;
        b.dataset.nbound = '1';
        b.addEventListener('click', function () { OS.openKbAttachments(ct.payload.noteId); });
      });
    };
  })(OS.bindSubbarActions);
})();
