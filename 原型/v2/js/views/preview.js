// 预览视图：Markdown（渲染/源码/分屏）、HTML、图片、浏览器标签
(function () {
  var OS = window.OS;

  OS.mdMode = 'preview'; // preview | source | split

  OS.views.preview = {
    render: function (host, tab) {
      var noteId = tab.payload.noteId || 'order-timeout';
      var note = OS.data.noteBody[noteId] || OS.data.noteBody['order-timeout'];
      var noteRec = OS.kbNoteById ? OS.kbNoteById(noteId) : null;
      var mode = OS.mdMode;
      var wrap = document.createElement('div');
      wrap.className = 'view';
      wrap.dataset.view = 'preview-' + noteId;
      wrap.setAttribute('data-active', '');
      wrap.style.cssText = 'display:flex;flex:1;min-height:0;min-width:0';

      function mdHtml() { return '<div class="preview-wrap"><div class="preview-paper">' + (OS.kbMarkdownToHtml ? OS.kbMarkdownToHtml(note.source || '', noteRec) : '') + '</div></div>'; }
      function srcHtml() {
        return '<div class="preview-wrap"><div class="preview-paper"><pre><code>' + OS.esc(note.source || '') + '</code></pre></div></div>';
      }
      if (mode === 'source') wrap.innerHTML = srcHtml();
      else if (mode === 'split') wrap.innerHTML = '<div style="flex:1;min-width:0;display:flex;border-right:1px solid var(--border)">' + srcHtml() + '</div><div style="flex:1;min-width:0;display:flex">' + mdHtml() + '</div>';
      else wrap.innerHTML = mdHtml();
      host.appendChild(wrap);

      // 链接点击
      wrap.querySelectorAll('.wikilink').forEach(function (w) {
        w.addEventListener('click', function () {
          var id = w.dataset.note;
          var n = OS.data.noteBody[id];
          if (n) OS.openTab({ id: 'preview:' + id, label: n.title + '.md', kind: 'preview', payload: { noteId: id } }, { preview: false });
        });
      });
      wrap.querySelectorAll('.md-link').forEach(function (a) {
        a.addEventListener('click', function (e) { e.preventDefault(); OS.openBrowserTab(a.dataset.href); });
      });
      // 外部链接：改为新标签页浏览器打开（地址栏 + 开发人员工具）
      setTimeout(function () { OS.bindSubbarActions(); }, 0);
    }
  };

  // 绑定副栏按钮（每次 render 后调用）
  OS.bindSubbarActions = function () {
    var sub = OS.$('#subbar');
    if (!sub) return;
    var setMode = function (m) {
      OS.mdMode = m;
      OS.toast('Markdown 模式', m === 'source' ? '源码' : m === 'preview' ? '预览' : '分屏', 'info');
      OS.render();
    };
    sub.querySelectorAll('[data-action]').forEach(function (b) {
      if (b.dataset.bound) return;
      b.dataset.bound = '1';
      b.addEventListener('click', function () {
        var a = b.dataset.action;
        if (a === 'md-mode-set') {
          var ctM = OS.currentTab();
          if (ctM && ctM.kind === 'editor') {
            ctM.payload.mdMode = b.dataset.mode;
            OS.mdMode = b.dataset.mode === 'preview' ? 'preview' : b.dataset.mode === 'edit' ? 'preview' : 'source';
            OS.render();
          }
        }
        else if (a === 'html-refresh') {
          OS.toast('刷新预览', '已重新加载页面（演示）', 'info');
        }
        else if (a === 'html-devtools') {
          var on = b.getAttribute('aria-pressed') !== 'true';
          b.setAttribute('aria-pressed', on);
          OS.toast('开发人员工具', on ? '已打开 WebView2 DevTools（演示）' : '已关闭 DevTools（演示）', 'info');
        }
        else if (a === 'toggle-doc-preview') {
          var ct = OS.currentTab();
          if (ct && ct.kind === 'editor') {
            ct.payload.previewOn = !ct.payload.previewOn;
            OS.render();
          } else setMode(OS.mdMode === 'preview' ? 'source' : 'preview');
        }
        else if (a === 'md-mode') {
          var curTab = OS.currentTab();
          if (curTab && curTab.kind === 'editor') { OS.toast('源码模式', '当前已在源码视图', 'info'); }
          else setMode('source');
        }
        else if (a === 'md-preview') {
          var curTab2 = OS.currentTab();
          if (curTab2 && curTab2.kind === 'editor') {
            var nm = curTab2.payload.name;
            if (nm.toLowerCase().endsWith('.html')) OS.openTab({ id: 'htmlpreview:' + nm, label: nm + ' ⤢', kind: 'htmlpreview', payload: { path: curTab2.payload.path } }, { preview: false });
            else if (nm.toLowerCase().endsWith('.md')) OS.openPreview(nm);
            else OS.toast('预览', '仅 Markdown / HTML 文件支持预览', 'info');
          } else setMode('preview');
        }
        else if (a === 'md-split') {
          var curTab3 = OS.currentTab();
          if (curTab3 && curTab3.kind === 'editor') setMode('preview');
          else setMode('split');
        }
        else if (a === 'sync-scroll' || a === 'lock-preview') { b.setAttribute('aria-pressed', b.getAttribute('aria-pressed') !== 'true'); }
        else if (a === 'find') { if (OS.toggleFindBar) OS.toggleFindBar(); }
        else if (a === 'outline') {
          var cur = OS.currentTab();
          if (OS.state.side === 'outline' && !OS.state.sideCollapsed) { OS.state.sideCollapsed = true; OS.render(); }
          else { OS.setSide('outline'); }
        }
        else if (a === 'split') { var t = OS.currentTab(); if (t && t.kind === 'editor') OS.toggleSplit(t.id); }
        else if (a === 'wrap') { OS.toast('自动换行', '已切换当前文件（演示）', 'info'); }
      });
    });
  };

  OS.bindSubbarActions = (function (orig) {
    return function () {
      orig();
      var sub = OS.$('#subbar');
      if (!sub) return;
      var urlInput = sub.querySelector('#subbar-url');
      if (urlInput && !urlInput.dataset.bound) {
        urlInput.dataset.bound = '1';
        urlInput.addEventListener('input', function () {
          var ct = OS.currentTab();
          if (ct && ct.kind === 'editor') ct.payload.previewUrl = urlInput.value;
        });
        urlInput.addEventListener('keydown', function (e) {
          if (e.key === 'Enter') { e.preventDefault(); OS.toast('导航', '已加载 ' + urlInput.value + '（演示）', 'info'); }
        });
      }
      sub.querySelectorAll('[data-md-tool]').forEach(function (b) {
        if (b.dataset.bound) return;
        b.dataset.bound = '1';
        b.addEventListener('click', function () {
          var ed = document.querySelector('.md-wysiwyg');
          if (!ed) return;
          ed.focus();
          var cmd = b.dataset.mdTool;
          try {
            if (cmd === 'bold') document.execCommand('bold');
            else if (cmd === 'italic') document.execCommand('italic');
            else if (cmd === 'heading') document.execCommand('formatBlock', false, 'h2');
            else if (cmd === 'list') document.execCommand('insertUnorderedList');
            else if (cmd === 'link') { var u = prompt('链接地址'); if (u) document.execCommand('createLink', false, u); }
            else if (cmd === 'code') document.execCommand('formatBlock', false, 'pre');
          } catch (e) {}
        });
      });
    };
  })(OS.bindSubbarActions);

  // 打开浏览器标签
  OS.openBrowserTab = function (url) {
    OS.openTab({ id: 'browser:' + url, label: url.replace(/^https?:\/\//, '').split('/')[0], kind: 'browser', payload: { url: url } }, { preview: false });
  };

  OS.views.browser = {
    render: function (host, tab) {
      var url = tab.payload.url || 'http://localhost:8080/api/orders';
      var wrap = document.createElement('div');
      wrap.className = 'view';
      wrap.dataset.view = 'browser';
      wrap.setAttribute('data-active', '');
      wrap.style.cssText = 'display:flex;flex-direction:column;flex:1;min-height:0;min-width:0';
      wrap.innerHTML = '<div class="browser-bar">' +
        '<button class="icon-btn" title="后退" aria-label="后退" id="br-back">' + OS.icon('arrow-left', 'ico-sm') + '</button>' +
        '<button class="icon-btn" title="前进" aria-label="前进" id="br-fwd">' + OS.icon('arrow-right', 'ico-sm') + '</button>' +
        '<button class="icon-btn" title="刷新" aria-label="刷新" id="br-refresh">' + OS.icon('refresh-cw', 'ico-sm') + '</button>' +
        '<input class="browser-url" id="br-url" value="' + OS.esc(url) + '" spellcheck="false">' +
        '<button class="icon-btn" title="开发人员工具" aria-label="开发人员工具" id="br-devtools">' + OS.icon('bug', 'ico-sm') + '</button>' +
        '</div>' +
        '<div class="browser-page"><div class="browser-card">' +
        '<div style="font-size:11px;font-weight:700;letter-spacing:0.06em;text-transform:uppercase;color:#8a8f99;margin-bottom:8px">Python · order-service</div>' +
        '<h1 style="margin:0 0 12px;font-size:20px">订单列表</h1>' +
        '<table class="grid-table"><thead><tr><th style="background:#f5f6f8;color:#555">订单号</th><th style="background:#f5f6f8;color:#555">状态</th></tr></thead><tbody>' +
        '<tr><td style="color:#1f2127">NO20250101001</td><td><span style="color:#1a7f37">PAID</span></td></tr>' +
        '<tr><td style="color:#1f2127">NO20250101002</td><td><span style="color:#555">CREATED</span></td></tr></tbody></table>' +
        '<p style="margin:14px 0 0;font-size:12px;color:#777">WebView2 渲染演示页 · 地址栏回车可导航</p>' +
        '</div></div>';
      host.appendChild(wrap);
      var urlInput = wrap.querySelector('#br-url');
      urlInput.addEventListener('keydown', function (e) {
        if (e.key === 'Enter') {
          e.preventDefault();
          OS.toast('导航', '已加载 ' + urlInput.value + '（演示）', 'info');
        }
      });
      wrap.querySelector('#br-devtools').addEventListener('click', function () {
        OS.toast('开发人员工具', '已打开 WebView2 DevTools（演示）', 'info');
      });
      wrap.querySelector('#br-refresh').addEventListener('click', function () { OS.toast('刷新', urlInput.value, 'info'); });
      wrap.querySelector('#br-back').addEventListener('click', function () { OS.toast('后退', '没有上一个页面', 'info'); });
      wrap.querySelector('#br-fwd').addEventListener('click', function () { OS.toast('前进', '没有下一个页面', 'info'); });
    }
  };

  OS.views.image = {
    render: function (host, tab) {
      var wrap = document.createElement('div');
      wrap.className = 'view';
      wrap.dataset.view = 'image';
      wrap.setAttribute('data-active', '');
      wrap.style.cssText = 'display:flex;flex-direction:column;flex:1;min-height:0;min-width:0';
      wrap.innerHTML = '<div class="subbar">' + OS.icon('file-image', 'ico-sm') + '<span class="title">arch.png</span><span>800 × 480 · PNG</span><span class="grow"></span>' +
        '<button class="btn btn-ghost btn-sm" data-zout>−</button><button class="btn btn-ghost btn-sm">100%</button><button class="btn btn-ghost btn-sm" data-zin>＋</button></div>' +
        '<div class="img-wrap"><div class="img-box"><svg width="400" height="240" viewBox="0 0 400 240" xmlns="http://www.w3.org/2000/svg">' +
        '<rect width="400" height="240" fill="#f5f6f8"/><rect x="30" y="30" width="120" height="60" rx="8" fill="#2563eb" fill-opacity="0.12" stroke="#2563eb"/>' +
        '<text x="90" y="66" text-anchor="middle" font-size="13" fill="#1d4ed8" font-family="sans-serif">Controller</text>' +
        '<rect x="200" y="30" width="120" height="60" rx="8" fill="#1a7f37" fill-opacity="0.12" stroke="#1a7f37"/>' +
        '<text x="260" y="66" text-anchor="middle" font-size="13" fill="#1a7f37" font-family="sans-serif">Service</text>' +
        '<rect x="110" y="150" width="120" height="60" rx="8" fill="#9a5b00" fill-opacity="0.12" stroke="#9a5b00"/>' +
        '<text x="170" y="186" text-anchor="middle" font-size="13" fill="#9a5b00" font-family="sans-serif">Repository</text>' +
        '<path d="M150 60 H200" stroke="#7a818c" stroke-width="1.5" marker-end="url(#a)"/><path d="M230 90 L170 150" stroke="#7a818c" stroke-width="1.5"/>' +
        '<defs><marker id="a" markerWidth="6" markerHeight="6" refX="5" refY="3" orient="auto"><path d="M0 0 L6 3 L0 6z" fill="#7a818c"/></marker></defs></svg></div></div>';
      host.appendChild(wrap);
    }
  };

  // HTML 预览：借 editor 视图打开 index.html 时用于“查看源码”切换
  OS.views.htmlpreview = {
    render: function (host, tab) {
      var wrap = document.createElement('div');
      wrap.className = 'view';
      wrap.dataset.view = 'htmlpreview';
      wrap.setAttribute('data-active', '');
      wrap.style.cssText = 'display:flex;flex-direction:column;flex:1;min-height:0;min-width:0';
      wrap.innerHTML = '<div class="browser-bar"><span style="font-size:12px;color:var(--fg-2);flex:1">HTML 预览 · index.html</span>' +
        '<button class="btn btn-ghost btn-sm" id="html-src">' + OS.icon('code', 'ico-sm') + '查看源码</button></div>' +
        '<div class="browser-page" style="display:block"><div style="transform:scale(0.9);transform-origin:top left;width:110%;height:190%"><iframe title="HTML 预览" style="width:640px;height:420px;border:1px solid #dedbd2;border-radius:8px;background:#fff"I sandbox srcdoc="' + OS.esc(OS.data.htmlPreview) + '"></iframe></div></div>';
      host.appendChild(wrap);
      wrap.querySelector('#html-src').addEventListener('click', function () {
        host.innerHTML = '';
        OS.views.editor.render(host, { id: tab.id, kind: 'editor', payload: { name: 'index.html', path: tab.payload.path || 'web/index.html' } });
      });
    }
  };
})();
