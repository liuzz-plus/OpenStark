// 终端视图：参考 VS Code / IDEA 的终端形态
// - 顶部终端标签栏（会话标签、运行状态、关闭、新建、下拉选择 Shell、分屏、更多操作）
// - 支持左右分屏（拖动中间分隔条调整比例，双击恢复均分）
// - 终端内容以命令块（block）呈现：提示符 + 命令 + 输出 + 退出状态条
// - 命令输入行支持历史记录（↑ / ↓）、Ctrl+C 中断、clear、exit；命令输出带链接可打开浏览器标签
// - SSH 会话（连接功能打开）有连接中 / 已连接 / 已断开 / 连接失败状态，断开后可重新连接；阻塞任务关闭保护同样生效
(function () {
  var OS = window.OS;

  OS.term = OS.term || {
    sessions: null, active: 's1', split: false, splitSession: null, splitRatio: 0.5,
    paneActive: 'left', searchOpen: false, searchQ: '', searchCase: false, focusSearch: false,
    collapsedBlocks: {}, speakOnEvent: false, confirmKill: false, scrollback: 5000, autoReveal: true
  };
  function ts() { return OS.term; }
  function safeRender() {
    var active = document.activeElement;
    var sel = null;
    if (active && (active.dataset && active.dataset.termInput || active.id === 'term-find-input')) {
      var key = active.id === 'term-find-input' ? 'find' : 'input:' + active.dataset.termInput;
      sel = { key: key, val: active.value, s: active.selectionStart, e: active.selectionEnd };
    }
    OS.render();
    if (sel) {
      var el = sel.key === 'find' ? document.querySelector('#term-find-input')
        : document.querySelector('[data-term-input="' + sel.key.slice(6) + '"]');
      if (el) {
        if (el.value !== sel.val) el.value = sel.val;
        el.focus();
        try { el.setSelectionRange(sel.s, sel.e); } catch (err) {}
      }
    }
  }

  function data() { return OS.data.terminal || (OS.data.terminal = { shells: [], sessions: [] }); }
  function isSsh(s) { return !!(s && s.protocol === 'ssh'); }
  function isConnected(s) { return isSsh(s) ? (s.connectState === 'connected' && s.alive !== false) : (s.alive !== false); }
  function homeOf(s) { return isSsh(s) ? (s.home || (s.user === 'root' ? '/root' : '/home/' + (s.user || 'user'))) : ''; }
  function shellOf(s) {
    if (isSsh(s)) return { id: 'ssh', name: 'SSH', cmd: 'ssh' };
    var shells = data().shells || [];
    return shells.filter(function (x) { return x.id === s.shellId; })[0] || shells[0] || { id: 'powershell', name: 'PowerShell', cmd: 'powershell.exe' };
  }
  function sessionById(id) { return (data().sessions || []).filter(function (s) { return s.id === id; })[0] || null; }
  function activeSession() {
    var t = ts();
    return sessionById(t.active) || (data().sessions || [])[0] || null;
  }
  function nextSessionId() {
    var list = data().sessions || [];
    var n = list.length + 1;
    list.forEach(function (s) { var m = /^s(\d+)$/.exec(s.id); if (m && +m[1] >= n) n = +m[1] + 1; });
    return 's' + n;
  }
  function shortCwd(cwd) {
    var s = String(cwd || '');
    if (!s) return '';
    var parts = s.split(/[\\/]/).filter(Boolean);
    if (parts.length <= 2) return s;
    return (s.indexOf('\\') >= 0 ? '\\' : '/') + '…' + (s.indexOf('\\') >= 0 ? '\\' : '/') + parts.slice(-1)[0];
  }
  function promptHtml(s, cwd, shell) {
    if (isSsh(s)) return '<span class="tp">' + escHtml(s.user) + '@' + escHtml(s.host) + '</span>:<span class="tpath">' + shortCwd(cwd) + '</span><span class="tsep"> $</span>';
    var sep = shell && shell.id === 'powershell' ? '>' : '$';
    var ps = shell && shell.id === 'powershell' ? '<span class="tp">PS</span> ' : '';
    var host = shell && shell.id !== 'powershell' ? '<span class="tp">dev@build</span>:' : '';
    return ps + host + '<span class="tpath">' + shortCwd(cwd) + '</span><span class="tsep"> ' + sep + '</span>';
  }
  function escHtml(s) { return OS.esc(s); }
  function linkify(text) {
    return escHtml(text).replace(/(https?:\/\/[^\s<]+)/g, function (u) {
      return '<a class="term-link" data-href="' + u + '">' + u + '</a>';
    });
  }
  function lineClass(line) {
    if (/^\[INFO\]/.test(line) || /^\s*\.\s|^\s*\/|^\s*\(\s*\(|^\s*\\\\|^\s*'|^\s*=====/.test(line)) return 'tinfo';
    if (/^\[ERROR\]|error|Exception|FAIL|错误|^ssh: |timed out|refused|Permission denied/i.test(line)) return 'terr';
    if (/^\[WARNING\]|warn/i.test(line)) return 'twarn';
    return '';
  }
  function renderBlock(block, idx, session, searchState) {
    var t = ts();
    var shell = shellOf(session);
    var key = session.id + ':' + idx;
    var collapsed = !!t.collapsedBlocks[key];
    var running = !!block.running;
    var lines = block.lines || [];
    var hl = searchState && searchState.q ? searchState : null;
    function hitify(text) {
      if (!hl || !text) return null;
      var re = new RegExp(hl.q.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), hl.caseSensitive ? 'g' : 'gi');
      var c = 0;
      var out = escHtml(text).replace(re, function (m) { c++; return '<span class="term-hit">' + m + '</span>'; });
      hl.matches += c;
      return out;
    }
    function lineHtml(l) {
      var lc = lineClass(l);
      if (hl) {
        return '<div class="term-line' + (lc ? ' ' + lc : '') + '">' + hitify(l) + '</div>';
      }
      return '<div class="term-line' + (lc ? ' ' + lc : '') + '">' + linkify(l) + '</div>';
    }
    if (block.sys) {
      var sysLines = block.lines || [];
      return '<div class="term-sys-block" data-block="' + idx + '">' + sysLines.map(function (l) {
        var lc = lineClass(l);
        return '<div class="term-line' + (lc ? ' ' + lc : '') + '">' + linkify(l) + '</div>';
      }).join('') + '</div>';
    }
    var out = '<div class="term-block' + (running ? ' is-running' : '') + (collapsed ? ' is-collapsed' : '') + '" data-block="' + idx + '">' +
      '<div class="term-cmd-row">' +
      '<button class="term-block-toggle" data-term-block-toggle="' + idx + '" title="' + (collapsed ? '展开输出' : '折叠输出') + '" aria-label="折叠输出">' + OS.icon('chevron-right', 'ico-sm') + '</button>' +
      '<span class="term-prompt">' + promptHtml(session, block.cwd || session.cwd, shell) + '</span>' +
      '<span class="term-cmd-text">' + (hl ? hitify(block.cmd) : escHtml(block.cmd)) + '</span>' +
      '<span class="grow"></span>' +
      (running ? '<span class="term-run-badge"><span class="spinner"></span>运行中</span><button class="term-cmd-stop" data-term-stop="' + idx + '" title="停止命令（Ctrl+C）" aria-label="停止命令">' + OS.icon('square', 'ico-sm') + '</button>' : '') +
      '<button class="term-cmd-act" data-term-copy-block="' + idx + '" title="复制输出" aria-label="复制输出">' + OS.icon('copy', 'ico-sm') + '</button>' +
      '<button class="term-cmd-act" data-term-rerun="' + idx + '" title="重新运行" aria-label="重新运行">' + OS.icon('rotate-ccw', 'ico-sm') + '</button>' +
      '</div>' +
      (collapsed ? '' : '<div class="term-output">' + lines.map(lineHtml).join('') + '</div>') +
      (!running && !block.init && block.exitCode != null ? '<div class="term-exit' + (block.exitCode ? ' is-err' : '') + '">' +
        '<span>进程已退出，退出代码 ' + block.exitCode + '</span>' +
        (block.exitCode ? '<span class="term-exit-hint">按任意键重新打开终端</span>' : '') + '</div>' : '') +
      '</div>';
    return out;
  }

  function renderPane(session, paneName, searchState) {
    var shell = shellOf(session);
    var blocks = session.blocks || [];
    var ssh = isSsh(session);
    var state = ssh ? (session.connectState || 'connected') : 'connected';
    var body = blocks.length
      ? blocks.map(function (b, i) { return renderBlock(b, i, session, searchState); }).join('')
      : '<div class="term-empty-hint"><span class="tmut">' + (ssh ? '已连接，输入命令开始使用' : '输入命令开始使用，点击终端区域输入；↑ / ↓ 历史记录') + '</span></div>';
    var alive = session.alive !== false;
    var lastRunning = blocks.some(function (b) { return b.running; });
    var statusHtml = '';
    var inputLine = '';
    if (ssh && state === 'connecting') {
      statusHtml = '<div class="term-exited"><span class="spinner"></span><span>正在连接 ' + escHtml(session.user + '@' + session.host + ':' + (session.port || 22)) + '…</span></div>';
    } else if (ssh && state === 'failed') {
      statusHtml = '<div class="term-exited is-err"><span class="dot"></span><span>连接失败：' + escHtml(session.connectError || '无法连接到主机') + '</span><button class="btn btn-sm" data-term-reconnect="' + escHtml(session.id) + '">重新连接</button></div>';
    } else if (ssh && (state === 'disconnected' || !alive)) {
      statusHtml = '<div class="term-exited"><span class="dot"></span><span>连接已断开</span><button class="btn btn-sm" data-term-reconnect="' + escHtml(session.id) + '">重新连接</button><button class="btn btn-sm btn-ghost" data-term-restart="' + paneName + '">重新启动</button></div>';
    } else if (!alive) {
      statusHtml = '<div class="term-exited"><span class="dot"></span><span>终端已退出</span><button class="btn btn-sm" data-term-restart="' + paneName + '">重新启动</button></div>';
    } else {
      inputLine = '<div class="term-inline-line"><span class="term-prompt">' + promptHtml(session, session.cwd, shell) + '</span>' +
        '<input class="term-input term-inline-input" data-term-input="' + paneName + '" autocomplete="off" spellcheck="false" placeholder="' + (ssh ? '输入命令，Enter 执行；↑ / ↓ 历史记录；输入 exit 断开连接' : '输入命令，Enter 执行；↑ / ↓ 历史记录') + '">' +
        (lastRunning ? '<button class="term-input-stop" data-term-stop-all="' + paneName + '" title="停止运行中的命令（Ctrl+C）" aria-label="停止">' + OS.icon('square', 'ico-sm') + '</button>' : '') +
        '</div>';
    }
    return '<div class="term-pane" data-term-pane="' + paneName + '" data-session="' + escHtml(session.id) + '">' +
      '<div class="term-body" data-term-body="' + paneName + '">' + body + inputLine + '</div>' + statusHtml +
      '</div>';
  }

  // 命令模拟：按命令前缀给出输出；未识别命令返回演示输出
  function simulateCommand(cmd, session) {
    var c = cmd.trim();
    if (!c) return { kind: 'noop' };
    var lower = c.toLowerCase();
    if (lower === 'clear' || lower === 'cls') return { kind: 'clear' };
    if (lower === 'exit') return { kind: 'exit' };
    if (lower === 'help') {
      return { lines: ['演示终端支持：', '  help            显示本帮助', '  clear / cls     清空当前会话输出', '  exit            退出当前终端' + (isSsh(session) ? '并断开连接' : ''), '  pwd / cd        查看或切换目录（演示）', '  其它命令        显示模拟输出'] };
    }
    if (lower === 'pwd') return { lines: [session.cwd] };
    if (lower === 'ls' || lower === 'dir') {
      if (isSsh(session)) return { lines: ['app  logs  scripts  systemd  README.md'] };
      if (session.shellId === 'powershell' || session.shellId === 'cmd') {
        return { lines: ['    目录: ' + session.cwd, '', 'Mode                 LastWriteTime         Length Name', '----                 -------------         ------ ----', 'd-----        2026/12/28     16:04                src', 'd-----        2026/12/28     16:04                web', 'd-----        2026/12/28     16:04                docs', '-a----        2026/12/28     16:04           1423 pom.xml', '-a----        2026/12/28     16:04            512 README.md'] };
      }
      return { lines: ['docs  pom.xml  README.md  src  web'] };
    }
    if (/(^|\s)(mvn|gradle|npm|yarn|pnpm|git|java|javac|docker|dotnet|cargo|python|pip|node|npx|gradlew)(\s|$)/.test(lower) || lower.indexOf('./') === 0) {
      return { lines: ['（演示）正在执行：' + c, '[INFO] 命令已提交到演示终端，实际实现通过 ConPTY 运行本机 Shell 进程', '[INFO] 完成'] };
    }
    if (lower.indexOf('echo ') === 0) return { lines: [c.slice(5)] };
    if (lower.indexOf('cat ') === 0) return { lines: ['（演示）文件内容：' + c.slice(4)] };
    if (isSsh(session) && lower.indexOf('cd ') === 0) {
      var arg = c.slice(3).trim().replace(/^~$/, homeOf(session)).replace(/^~\//, homeOf(session) + '/').replace(/^\/home\/[^/]+(?=\/|$)/, homeOf(session));
      var next = arg.charAt(0) === '/' ? arg : (session.cwd === '/' ? '' : session.cwd) + '/' + arg;
      return { kind: 'cd', cwd: next, lines: [] };
    }
    if (isSsh(session) && /^(uptime|uname|df|free|top|ps|tail|head|systemctl|journalctl|docker|kubectl)(\s|$)/.test(lower)) {
      return { lines: ['（演示）远端主机 ' + session.host + ' 执行：' + c, '[INFO] 已通过 SSH 通道返回输出'] };
    }
    return { lines: ['（演示输出）命令已接收：' + c, '提示：输入 help 查看演示终端支持的指令'] };
  }

  function runCommand(session, cmd, paneName, opts) {
    opts = opts || {};
    var t = ts();
    var sim = simulateCommand(cmd, session);
    if (sim.kind === 'noop') return;
    var blocks = session.blocks || (session.blocks = []);
    // 如果当前在运行中命令，先停止它（保持 VS Code 行为：新命令会先终止上一个运行命令）
    blocks.forEach(function (b) { if (b.running) { b.running = false; b.exitCode = null; b.lines.push('^C'); } });
    if (sim.kind === 'clear') { session.blocks = []; session.history = session.history || []; session.history.push(cmd); session.histIdx = session.history.length; return; }
    if (sim.kind === 'exit') {
      if (opts.init) return;
      session.alive = false; session.exitCode = 0;
      if (isSsh(session)) session.connectState = 'disconnected';
      session.history = session.history || []; session.history.push(cmd); session.histIdx = session.history.length;
      return;
    }
    if (sim.kind === 'cd') {
      session.cwd = sim.cwd;
      if (!opts.init) {
        session.history = session.history || [];
        if (session.history[session.history.length - 1] !== cmd) session.history.push(cmd);
        session.histIdx = session.history.length;
      }
      return;
    }
    if (!opts.init) {
      session.history = session.history || [];
      if (session.history[session.history.length - 1] !== cmd) session.history.push(cmd);
      session.histIdx = session.history.length;
    }
    var lowerCmd = cmd.toLowerCase();
    var isRun = /spring-boot:run|npm run dev|npm start|gradlew?\s+.*run\b|java -jar/.test(lowerCmd);
    var block = { cmd: cmd, cwd: session.cwd, running: isRun, exitCode: null, lines: sim.lines.slice(), init: !!opts.init };
    if (isRun && /spring-boot:run/.test(lowerCmd)) {
      block.lines = [
        '  .   ____          _            __ _ _',
        " /\\\\ / ___'_ __ _ _(_)_ __  __ _ \\ \\ \\ \\",
        "( ( )\\___ | '_ | '_| | '_ \\/ _` | \\ \\ \\ \\",
        ' \\\\/  ___)| |_)| | | | | || (_| |  ) ) ) )',
        "  '  |____| .__|_| |_|_| |_\\__, | / / / /",
        ' =========|_|==============|___/=/_/_/_/',
        '[INFO] Started OrderApplication in 1.284 seconds (process running for 2.105)',
        "[INFO] Tomcat started on port 8080 (http) with context path ''",
        '[INFO] 订单接口: http://localhost:8080/api/orders'
      ];
    }
    if (!block.running) {
      block.exitCode = 0;
      if (/mvn test/i.test(cmd)) {
        block.lines = ['[INFO] Scanning for projects...', '[INFO] Building order-service 1.4.0', '[INFO] Running com.acme.order.OrderServiceTest', '[INFO] Tests run: 6, Failures: 0, Errors: 0, Skipped: 0', '[INFO] BUILD SUCCESS', '[INFO] Total time:  1.842 s'];
      } else if (/npm run build/i.test(cmd)) {
        block.lines = ['> order-web@1.0.0 build', '> vite build', 'vite v5.4.0 building for production...', '✓ 42 modules transformed.', '✓ built in 1.42s'];
      }
    }
    blocks.push(block);
    if (sim.kind !== 'clear') delete t.collapsedBlocks[session.id + ':' + (blocks.length - 1)];
    // 运行中命令：1.2s 后保持运行（模拟长驻进程）
  }

  OS.openTerminal = function (opts) {
    opts = opts || {};
    var t = ts();
    if (opts.session) t.active = opts.session;
    if (opts.split != null) t.split = !!opts.split;
    if (opts.cwd) {
      var s = activeSession();
      if (s && !opts.session) s.cwd = opts.cwd;
    }
    OS.openTab({ id: 'view:terminal', label: '终端', kind: 'terminal', payload: {} }, { preview: false });
  };

  OS.termNewSession = function (shellId, cwd) {
    var t = ts();
    var list = data().sessions || (data().sessions = []);
    var shell = (data().shells || []).filter(function (x) { return x.id === (shellId || data().defaultShell); })[0] || (data().shells || [])[0] || { id: 'powershell', name: 'PowerShell' };
    var id = nextSessionId();
    var n = list.filter(function (s) { return s.shellId === shell.id; }).length + 1;
    var session = {
      id: id, name: shell.name + (n > 1 ? ' (' + n + ')' : ''), shellId: shell.id, protocol: 'local',
      cwd: cwd || (shell.id === 'wsl' ? '/mnt/c/work/order-service' : shell.id === 'gitbash' ? '~/order-service' : 'C:\\work\\order-service'),
      alive: true, pane: 0, history: [], histIdx: 0, blocks: []
    };
    list.push(session);
    if (t.split && t.splitSession && t.active) t.splitSession = t.active;
    t.active = id;
    OS.render();
    var el = document.querySelector('[data-term-input="left"]');
    if (el) el.focus();
    return session;
  };

  OS.termNewSessionQuick = function (shellId, silent) {
    var t = ts();
    var list = data().sessions || (data().sessions = []);
    var shell = (data().shells || []).filter(function (x) { return x.id === (shellId || data().defaultShell); })[0] || (data().shells || [])[0] || { id: 'powershell', name: 'PowerShell' };
    var id = nextSessionId();
    var n = list.filter(function (s) { return s.shellId === shell.id; }).length + 1;
    var session = { id: id, name: shell.name + (n > 1 ? ' (' + n + ')' : ''), shellId: shell.id, cwd: shell.id === 'wsl' ? '/mnt/c/work/order-service' : shell.id === 'gitbash' ? '~/order-service' : 'C:\\work\\order-service', alive: true, history: [], histIdx: 0, blocks: [] };
    list.push(session);
    if (!silent) { t.active = id; OS.render(); }
    return session;
  };

  function sessionBlocking(session) {
    var blocks = (session && session.blocks) || [];
    return blocks.filter(function (b) { return b.running; });
  }
  function terminateSession(session) {
    var pending = sessionBlocking(session);
    pending.forEach(function (b) { b.running = false; b.exitCode = null; b.lines.push('^C'); });
    session.alive = false;
    if (isSsh(session) && session.connectState === 'connected') session.connectState = 'disconnected';
    return pending.length;
  }
  function forcesCloseTab() {
    var st = OS.state;
    st.tabs = st.tabs.filter(function (x) { return x.id !== 'view:terminal'; });
    if (st.activeTab === 'view:terminal') st.activeTab = st.tabs[0] ? st.tabs[0].id : null;
    ts().split = false;
    ts().splitSession = null;
  }
  // 关闭会话：若存在阻塞任务（运行中的命令/进程），先二次确认发送终止信号（Ctrl+C / SIGINT）再关闭
  OS.termCloseSession = function (id, opts) {
    opts = opts || {};
    var t = ts();
    var list = data().sessions || [];
    var idx = list.findIndex(function (s) { return s.id === id; });
    if (idx < 0) return;
    var session = list[idx];
    var pending = sessionBlocking(session);
    function doClose() {
      list.splice(idx, 1);
      if (t.splitSession === id) { t.splitSession = null; t.split = false; }
      if (t.active === id) {
        t.active = list[idx] ? list[idx].id : (list[idx - 1] ? list[idx - 1].id : null);
        if (t.split && t.splitSession === t.active) t.splitSession = list.filter(function (x) { return x.id !== t.active; })[0] ? list.filter(function (x) { return x.id !== t.active; })[0].id : null;
      }
      if (!list.length) forcesCloseTab();
      OS.render();
    }
    if (pending.length) {
      var cmdText = pending.length === 1 ? '<code>' + OS.esc(pending[0].cmd) + '</code>' : ' <b>' + pending.length + ' 个任务</b>';
      OS.confirm('关闭终端', '终端 <b>' + OS.esc(session.name) + '</b> 中有任务正在运行：' + cmdText + '。<br>关闭将先向进程发送终止信号（Ctrl+C），确认关闭吗？', function () {
        terminateSession(session);
        doClose();
        OS.toast('已关闭终端', session.name + ' · 已发送终止信号', 'warn');
      }, '发送信号并关闭', true);
    } else doClose();
  };

  // 关闭终端标签页（窗口标签栏 X / 右键关闭）：存在阻塞任务时二次确认发送信号后再关闭
  OS.termRequestCloseTab = function (tabId, onDone) {
    var list = data().sessions || [];
    var pendingSessions = list.filter(function (s) { return sessionBlocking(s).length > 0; });
    function dropTab() {
      list.forEach(function (s) { if (sessionBlocking(s).length) terminateSession(s); });
      OS.term.split = false; OS.term.splitSession = null;
      var st = OS.state;
      var idx = st.tabs.findIndex(function (t) { return t.id === tabId; });
      if (idx >= 0) {
        st.tabs.splice(idx, 1);
        if (st.activeTab === tabId) st.activeTab = st.tabs[Math.min(idx, st.tabs.length - 1)] ? st.tabs[Math.min(idx, st.tabs.length - 1)].id : null;
      }
      if (onDone) onDone(); else OS.render();
    }
    if (pendingSessions.length) {
      var names = pendingSessions.map(function (s) { return OS.esc(s.name) + '（' + OS.esc(sessionBlocking(s).map(function (b) { return b.cmd; }).join('、')) + '）'; }).join('、');
      OS.confirm('关闭终端', '终端标签页 <b>终端</b> 中还有任务正在阻塞运行（' + names + '）。<br>关闭将先向进程发送终止信号（Ctrl+C），确认关闭吗？', function () {
        dropTab();
        OS.toast('已关闭终端', '已发送终止信号', 'warn');
      }, '发送信号并关闭', true);
    } else dropTab();
  };

  // 关闭其他终端 / 关闭全部终端：涉及阻塞任务时统一确认
  OS.termCloseMany = function (ids, title, okLabel) {
    var list = data().sessions || [];
    var keep = list.filter(function (s) { return ids.indexOf(s.id) >= 0; });
    var remove = list.filter(function (s) { return ids.indexOf(s.id) < 0; });
    var pending = remove.filter(function (s) { return sessionBlocking(s).length > 0; });
    function doClose() {
      remove.forEach(function (s) { if (sessionBlocking(s).length) terminateSession(s); });
      var t = ts();
      if (!keep.length) {
        data().sessions = [];
        t.active = null; t.split = false; t.splitSession = null;
        forcesCloseTab();
      } else {
        data().sessions = keep;
        if (!keep.some(function (s) { return s.id === t.active; })) t.active = keep[0].id;
        if (t.split && !keep.some(function (s) { return s.id === t.splitSession; })) { t.split = false; t.splitSession = null; }
      }
      OS.render();
    }
    if (pending.length) {
      var names = pending.map(function (s) { return OS.esc(s.name); }).join('、');
      OS.confirm(title || '关闭终端', '以下终端中有任务正在阻塞运行：' + names + '。<br>关闭将先向进程发送终止信号（Ctrl+C），确认关闭吗？', function () {
        doClose();
        OS.toast('已关闭终端', '已发送终止信号', 'warn');
      }, okLabel || '发送信号并关闭', true);
    } else doClose();
  };

  OS.termRestartSession = function (id) {
    var s = sessionById(id);
    if (!s) return;
    if (isSsh(s)) {
      if (OS.connReconnectSession) OS.connReconnectSession(id, { restart: true });
      return;
    }
    if (sessionBlocking(s).length) {
      OS.confirm('重新启动终端', '终端 <b>' + OS.esc(s.name) + '</b> 中有任务正在运行，重新启动将先向进程发送终止信号（Ctrl+C）。', function () {
        terminateSession(s);
        s.alive = true; s.exitCode = null;
        OS.toast('已重新启动', s.name, 'success');
        OS.render();
      }, '发送信号并重启', true);
      return;
    }
    s.alive = true; s.exitCode = null;
    OS.toast('已重新启动', s.name, 'success');
    OS.render();
  };

  OS.termStopSession = function (id) {
    var s = sessionById(id);
    if (!s) return;
    var stopped = false;
    (s.blocks || []).forEach(function (b) { if (b.running) { b.running = false; b.exitCode = null; stopped = true; b.lines.push('^C'); } });
    if (stopped) { OS.toast('已停止命令', 'Ctrl+C', 'info'); OS.render(); }
  };

  OS.termRunCommand = function (paneName, cmd, sess) {
    var t = ts();
    var session = sess || activeSession();
    if (!session) return;
    if (session.alive === false) return;
    runCommand(session, cmd, paneName);
    t.paneActive = paneName;
    OS.render();
    var el = document.querySelector('[data-term-input="' + paneName + '"]');
    if (el) el.focus();
    var body = document.querySelector('[data-term-body="' + paneName + '"]');
    if (body) body.scrollTop = body.scrollHeight;
  };

  function renderTermTabs() {
    var t = ts();
    var list = data().sessions || [];
    var tabs = list.map(function (s) {
      var running = s.alive !== false && s.blocks && s.blocks.some(function (b) { return b.running; });
      var alive = s.alive !== false;
      var ssh = isSsh(s);
      var connecting = ssh && s.connectState === 'connecting';
      var active = s.id === t.active;
      return '<div class="term-tab' + (active ? ' is-active' : '') + (ssh ? ' is-ssh' : '') + '" role="tab" aria-selected="' + active + '" data-term-tab="' + escHtml(s.id) + '" title="' + escHtml(ssh ? OS.connAddr(s) + (active ? '' : '') : s.name) + '">' +
        '<span class="term-tab-ico">' + OS.icon(ssh ? 'server' : 'square-terminal', 'ico-sm') + '</span>' +
        '<span class="term-tab-name">' + escHtml(s.name) + '</span>' +
        (connecting ? '<span class="term-tab-run is-connecting" title="正在连接"></span>' : running ? '<span class="term-tab-run" title="正在运行"></span>' : '') +
        (!alive ? '<span class="term-tab-dead" title="' + (ssh ? '已断开' : '已退出') + '"></span>' : '') +
        '<button class="term-tab-close" data-term-close="' + escHtml(s.id) + '" title="关闭终端" aria-label="关闭终端">' + OS.icon('close', 'ico-sm') + '</button>' +
        '</div>';
    }).join('');
    var sep = '<span class="term-tab-sep"></span>';
    return '<div class="term-tabs-title" title="终端">' + OS.icon('square-terminal', 'ico-sm') + '<span>终端</span></div>' +
      '<div class="term-tabs-row" role="tablist" aria-label="终端会话">' + tabs + '</div>' + sep +
      '<div class="term-tabs-actions">' +
      '<button class="icon-btn" data-term-act="new" title="新建终端" aria-label="新建终端">' + OS.icon('plus', 'ico-sm') + '</button>' +
      '<button class="icon-btn" data-term-act="new-drop" title="新建终端（选择 Shell）" aria-label="选择 Shell 新建终端">' + OS.icon('chevron-down', 'ico-sm') + '</button>' +
      '<span class="term-act-sep"></span>' +
      '<button class="icon-btn" data-term-act="split" title="拆分终端（左右并排）" aria-label="拆分终端" aria-pressed="' + t.split + '">' + OS.icon('panel-right', 'ico-sm') + '</button>' +
      '<button class="icon-btn" data-term-act="panel" title="切换终端面板位置" aria-label="切换终端面板位置">' + OS.icon('panel-bottom', 'ico-sm') + '</button>' +
      '<span class="term-act-sep"></span>' +
      '<button class="icon-btn" data-term-act="search" title="在终端中查找" aria-label="在终端中查找" aria-pressed="' + t.searchOpen + '">' + OS.icon('search', 'ico-sm') + '</button>' +
      '<button class="icon-btn" data-term-act="clear" title="清空终端" aria-label="清空终端">' + OS.icon('trash', 'ico-sm') + '</button>' +
      '<button class="icon-btn" data-term-act="restart" title="重新启动终端" aria-label="重新启动终端">' + OS.icon('refresh-cw', 'ico-sm') + '</button>' +
      '<button class="icon-btn" data-term-act="kill" title="终止终端" aria-label="终止终端">' + OS.icon('ban', 'ico-sm') + '</button>' +
      '<button class="icon-btn" data-term-act="more" title="更多操作" aria-label="更多操作">' + OS.icon('ellipsis', 'ico-sm') + '</button>' +
      '</div>';
  }

  function renderSearchBar() {
    var t = ts();
    if (!t.searchOpen) return '';
    return '<div class="term-find-bar" id="term-find-bar">' +
      '<div class="term-find-input-wrap">' + OS.icon('search', 'ico-sm') + '<input id="term-find-input" placeholder="在终端中查找" value="' + escHtml(t.searchQ || '') + '" autocomplete="off">' +
      '<button class="find-toggle" id="term-find-case" title="区分大小写" aria-label="区分大小写" aria-pressed="' + !!t.searchCase + '">Aa</button></div>' +
      '<span class="find-count" id="term-find-count"></span>' +
      '<button class="icon-btn" title="关闭查找" aria-label="关闭查找" data-term-act="search-close">' + OS.icon('close', 'ico-sm') + '</button>' +
      '</div>';
  }

  OS.views.terminal = {
    render: function (host, tab) {
      var t = ts();
      var list = data().sessions || [];
      if (!list.length) {
        t.split = false;
        list.push({ id: 's1', name: 'PowerShell', shellId: 'powershell', protocol: 'local', cwd: 'C:\\work\\order-service', alive: true, history: [], histIdx: 0, blocks: [] });
        t.active = 's1';
      }
      if (!t.active || !sessionById(t.active)) t.active = list[0].id;
      var session = sessionById(t.active);
      if (t.split) {
        if (!t.splitSession || !sessionById(t.splitSession) || t.splitSession === t.active) {
          var other = list.filter(function (s) { return s.id !== t.active; })[0];
          if (!other) { var ns = OS.termNewSessionQuick(data().defaultShell, true); other = ns; list = data().sessions; }
          t.splitSession = other ? other.id : null;
        }
      }
      var splitSession = t.split && t.splitSession ? sessionById(t.splitSession) : null;
      if (t.split && !splitSession) { t.split = false; }
      var wrap = document.createElement('div');
      wrap.className = 'view term-view';
      wrap.dataset.view = 'terminal';
      wrap.setAttribute('data-active', '');
      wrap.style.cssText = 'display:flex;flex-direction:column;flex:1;min-height:0;min-width:0';

      var searchState = { q: (t.searchQ || '').trim(), caseSensitive: !!t.searchCase, matches: 0 };
      var bodyHtml;
      if (t.split) {
        var ratio = Math.max(0.25, Math.min(0.75, t.splitRatio || 0.5));
        bodyHtml = '<div class="term-split" id="term-split" style="--term-split:' + (ratio * 100) + '%">' +
          renderPane(session, 'left', searchState) +
          '<div class="term-resizer" id="term-resizer" role="separator" aria-orientation="vertical" title="拖动调整左右宽度，双击恢复均分"></div>' +
          renderPane(splitSession, 'right', searchState) +
          '</div>';
      } else {
        bodyHtml = renderPane(session, 'left', searchState);
      }
      wrap.innerHTML = '<div class="term-top">' + renderTermTabs() + '</div>' + renderSearchBar() + bodyHtml;
      host.appendChild(wrap);

      function paneSession(paneName) {
        if (paneName === 'right' && splitSession) return splitSession;
        return session;
      }
      // 查找命中数
      var cnt = wrap.querySelector('#term-find-count');
      if (cnt) {
        cnt.textContent = searchState.q ? (searchState.matches ? searchState.matches + ' 个结果' : '无结果') : '';
        cnt.dataset.empty = searchState.q && !searchState.matches ? 'true' : 'false';
      }

      // 标签切换 / 关闭
      wrap.querySelectorAll('[data-term-tab]').forEach(function (el) {
        el.addEventListener('click', function (e) {
          if (e.target.closest('[data-term-close]')) return;
          t.active = el.dataset.termTab;
          OS.render();
          setTimeout(function () { var i = document.querySelector('[data-term-input="left"]'); if (i) i.focus(); }, 0);
        });
        el.addEventListener('contextmenu', function (e) {
          e.preventDefault();
          var id = el.dataset.termTab;
          var items = [];
          items.push({ label: '重命名…', icon: 'pencil', run: function () { OS.showInputDialog('重命名终端', sessionById(id).name, function (v) { sessionById(id).name = v; OS.render(); }, { label: '名称', desc: '为终端会话重命名：', okLabel: '重命名' }); } });
          items.push({ label: '重新启动', icon: 'refresh-cw', run: function () { OS.termRestartSession(id); } });
          items.push({ label: '拆分终端', icon: 'panel-right', run: function () { t.active = id; t.split = true; t.splitSession = null; OS.render(); } });
          items.push({ sep: true });
          items.push({ label: '关闭', icon: 'close', run: function () { OS.termCloseSession(id); } });
          items.push({ label: '关闭其他终端', icon: 'close', run: function () { OS.termCloseMany([id], '关闭其他终端', '发送信号并关闭'); } });
          items.push({ label: '关闭全部终端', icon: 'trash', run: function () { OS.termCloseMany([], '关闭全部终端', '发送信号并关闭'); } });
          OS.showMenu(e.clientX, e.clientY, items);
        });
      });
      wrap.querySelectorAll('[data-term-close]').forEach(function (b) {
        b.addEventListener('click', function (e) { e.stopPropagation(); OS.termCloseSession(b.dataset.termClose); });
      });

      // 顶部工具栏动作
      function openShellMenu(anchor, x, y) {
        var shells = data().shells || [];
        var items = shells.map(function (sh) {
          return { label: sh.name + ' · ' + sh.cmd, icon: 'square-terminal', run: function () { OS.termNewSession(sh.id); } };
        });
        items.push({ sep: true });
        items.push({ label: '在默认位置打开', icon: 'folder-open', run: function () { OS.termNewSession(data().defaultShell); } });
        var r = anchor.getBoundingClientRect();
        OS.showMenu(x == null ? r.left : x, y == null ? r.bottom + 2 : y, items);
      }
      wrap.querySelectorAll('[data-term-act]').forEach(function (b) {
        b.addEventListener('click', function (e) {
          e.stopPropagation();
          var act = b.dataset.termAct;
          if (act === 'new') { OS.termNewSession(data().defaultShell); }
          else if (act === 'new-drop') openShellMenu(b);
          else if (act === 'split') { t.split = !t.split; if (t.split) t.splitSession = null; OS.render(); }
          else if (act === 'panel') {
            var r = b.getBoundingClientRect();
            OS.showMenu(r.right - 180, r.bottom + 2, [
              { title: '终端面板位置' },
              { label: '主区标签页（当前）', icon: 'square-terminal', run: function () { OS.toast('终端面板', '主区标签页（演示）', 'info'); } },
              { label: '底部面板', icon: 'panel-bottom', run: function () { OS.toast('终端面板', '底部面板是 VS Code 的常见布局，实际实现按原型当前形态为主区标签页', 'info'); } }
            ]);
          }
          else if (act === 'search') { t.searchOpen = !t.searchOpen; t.focusSearch = t.searchOpen; OS.render(); }
          else if (act === 'search-close') { t.searchOpen = false; OS.render(); }
          else if (act === 'clear') {
            var s = activeSession();
            if (s) { s.blocks = []; t.collapsedBlocks = {}; OS.render(); }
          }
          else if (act === 'restart') { OS.termRestartSession(t.active); }
          else if (act === 'kill') {
            var s2 = activeSession();
            if (sessionBlocking(s2).length) {
              OS.confirm('终止终端', '终端 <b>' + OS.esc(s2.name) + '</b> 中有任务正在阻塞运行，将向进程发送终止信号（Ctrl+C）。', function () {
                terminateSession(s2);
                OS.toast('已终止终端', s2.name, 'warn');
                OS.render();
              }, '发送信号', true);
            } else {
              s2.alive = false;
              OS.toast('已终止终端', s2.name, 'warn');
              OS.render();
            }
          }
          else if (act === 'more') {
            var r2 = b.getBoundingClientRect();
            OS.showMenu(r2.right - 220, r2.bottom + 2, [
              { title: '终端' },
              { label: '新建终端', icon: 'plus', run: function () { OS.termNewSession(data().defaultShell); } },
              { label: '拆分终端', icon: 'panel-right', run: function () { t.split = true; t.splitSession = null; OS.render(); } },
              { label: '全部折叠输出', icon: 'collapse-all', run: function () { var s = activeSession(); (s.blocks || []).forEach(function (_, i) { t.collapsedBlocks[s.id + ':' + i] = true; }); OS.render(); } },
              { label: '全部展开输出', icon: 'expand-all', run: function () { t.collapsedBlocks = {}; OS.render(); } },
              { sep: true },
              { label: '清除回滚缓冲区', icon: 'trash', run: function () { var s = activeSession(); s.blocks = []; t.collapsedBlocks = {}; OS.render(); } },
              { label: '终止终端', icon: 'ban', run: function () { var s3 = activeSession(); terminateSession(s3); OS.render(); } },
              { sep: true },
              { label: '终端设置…', icon: 'settings-2', run: function () { OS.setStateScreen('settings'); setTimeout(function () { if (OS.showSettingsCat) OS.showSettingsCat('terminal'); }, 0); } }
            ]);
          }
        });
      });

      // 查找栏
      var findInput = wrap.querySelector('#term-find-input');
      if (findInput) {
        findInput.addEventListener('input', function () { t.searchQ = findInput.value; safeRender(); });
        findInput.addEventListener('keydown', function (e) { if (e.key === 'Escape') { t.searchOpen = false; OS.render(); } if (e.key === 'Enter') { e.preventDefault(); } });
      }
      var findCase = wrap.querySelector('#term-find-case');
      if (findCase) findCase.addEventListener('click', function () { t.searchCase = !t.searchCase; t.searchFocus = true; safeRender(); });

      // 命令块：折叠 / 复制 / 重跑 / 停止
      wrap.querySelectorAll('[data-term-block-toggle]').forEach(function (b) {
        b.addEventListener('click', function () {
          var paneEl = b.closest('[data-term-pane]');
          var ps = paneSession(paneEl ? paneEl.dataset.termPane : 'left');
          var i = +b.dataset.termBlockToggle; var k = ps.id + ':' + i; t.collapsedBlocks[k] = !t.collapsedBlocks[k]; OS.render();
        });
      });
      wrap.querySelectorAll('[data-term-copy-block]').forEach(function (b) {
        b.addEventListener('click', function () {
          var paneEl = b.closest('[data-term-pane]'); var s = paneSession(paneEl ? paneEl.dataset.termPane : 'left'); var blk = (s.blocks || [])[+b.dataset.termCopyBlock];
          if (blk) OS.copyText([blk.cmd].concat(blk.lines || []).join('\n'));
        });
      });
      wrap.querySelectorAll('[data-term-rerun]').forEach(function (b) {
        b.addEventListener('click', function () {
          var paneEl = b.closest('[data-term-pane]'); var s = paneSession(paneEl ? paneEl.dataset.termPane : 'left'); var blk = (s.blocks || [])[+b.dataset.termRerun];
          if (!blk) return;
          runCommand(s, blk.cmd, paneEl ? paneEl.dataset.termPane : 'left');
          OS.render();
        });
      });
      wrap.querySelectorAll('[data-term-stop]').forEach(function (b) {
        b.addEventListener('click', function () { var paneEl = b.closest('[data-term-pane]'); OS.termStopSession(paneSession(paneEl ? paneEl.dataset.termPane : 'left').id); });
      });
      wrap.querySelectorAll('[data-term-stop-all]').forEach(function (b) {
        b.addEventListener('click', function () { var paneName = b.dataset.termStopAll; OS.termStopSession(paneSession(paneName).id); });
      });
      wrap.querySelectorAll('[data-term-restart]').forEach(function (b) {
        b.addEventListener('click', function () { var paneName = b.dataset.termRestart; OS.termRestartSession(paneSession(paneName).id); });
      });
      wrap.querySelectorAll('[data-term-reconnect]').forEach(function (b) {
        b.addEventListener('click', function () { OS.connReconnectSession(b.dataset.termReconnect); });
      });

      // 链接打开浏览器
      wrap.querySelectorAll('.term-link').forEach(function (a) {
        a.addEventListener('click', function () { OS.openBrowserTab(a.dataset.href); });
      });

      // 点击终端输出区域空白处聚焦内联输入
      wrap.querySelectorAll('.term-body').forEach(function (bodyEl) {
        var pn = bodyEl.dataset.termBody;
        bodyEl.addEventListener('mousedown', function (e) {
          if (e.target.closest('input') || e.target.closest('button') || e.target.closest('a')) return;
          var inp = bodyEl.querySelector('[data-term-input="' + pn + '"]');
          if (inp) setTimeout(function () { inp.focus(); }, 0);
        });
      });
      // 输入框
      var inputs = wrap.querySelectorAll('[data-term-input]');
      inputs.forEach(function (input) {
        var paneName = input.dataset.termInput;
        input.addEventListener('focus', function () { t.paneActive = paneName; });
        input.addEventListener('keydown', function (e) {
          var s = paneSession(paneName);
          if (s.alive === false) { if (e.key.length === 1 || e.key === 'Enter') { e.preventDefault(); OS.termRestartSession(s.id); } return; }
          if (e.key === 'Enter') {
            e.preventDefault();
            var v = input.value;
            if (!v.trim()) return;
            input.value = '';
            OS.termRunCommand(paneName, v, s);
            return;
          }
          if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
            e.preventDefault();
            var h = s.history || [];
            if (!h.length) return;
            if (s.histIdx == null) s.histIdx = h.length;
            if (e.key === 'ArrowUp') s.histIdx = Math.max(0, s.histIdx - 1);
            else s.histIdx = Math.min(h.length, s.histIdx + 1);
            input.value = s.histIdx >= h.length ? '' : h[s.histIdx];
            setTimeout(function () { input.setSelectionRange(input.value.length, input.value.length); }, 0);
            return;
          }
          if (e.ctrlKey && e.key.toLowerCase() === 'c') {
            if (!window.getSelection().toString() && input.selectionStart === input.selectionEnd) {
              e.preventDefault();
              var running = (s.blocks || []).some(function (x) { return x.running; });
              if (running) OS.termStopSession(s.id);
            }
            return;
          }
          if (e.key === 'l' && e.ctrlKey) { e.preventDefault(); s.blocks = []; OS.render(); }
        });
      });
      wrap.querySelectorAll('[data-term-run]').forEach(function (b) {
        b.addEventListener('click', function () {
          var paneName = b.dataset.termRun;
          var input = wrap.querySelector('[data-term-input="' + paneName + '"]');
          if (input && input.value.trim()) { var v = input.value; input.value = ''; OS.termRunCommand(paneName, v, paneSession(paneName)); }
          else { var el = wrap.querySelector('[data-term-input="' + paneName + '"]'); if (el) el.focus(); }
        });
      });

      // 终端区域快捷键：Ctrl+C 停止，Ctrl+L 清屏（焦点不在输入框时兜底）
      wrap.addEventListener('keydown', function (e) {
        if (e.ctrlKey && e.key.toLowerCase() === 'c' && e.target && e.target.classList && e.target.classList.contains('term-body')) {
          var sel = window.getSelection(); if (sel && sel.toString()) return;
          e.preventDefault();
          var ps = paneSession(t.paneActive);
          if ((ps.blocks || []).some(function (x) { return x.running; })) OS.termStopSession(ps.id);
        }
      });
      // 分屏拖动条
      var splitEl = wrap.querySelector('#term-split');
      var resizer = wrap.querySelector('#term-resizer');
      if (splitEl && resizer) {
        resizer.addEventListener('mousedown', function (e) {
          e.preventDefault();
          var rect = splitEl.getBoundingClientRect();
          resizer.classList.add('is-dragging');
          document.body.style.cursor = 'col-resize';
          document.body.style.userSelect = 'none';
          function onMove(ev) {
            var ratio = (ev.clientX - rect.left) / rect.width;
            ratio = Math.max(0.25, Math.min(0.75, ratio));
            t.splitRatio = ratio;
            splitEl.style.setProperty('--term-split', (ratio * 100) + '%');
          }
          function onUp() {
            resizer.classList.remove('is-dragging');
            document.body.style.cursor = '';
            document.body.style.userSelect = '';
            document.removeEventListener('mousemove', onMove);
            document.removeEventListener('mouseup', onUp);
          }
          document.addEventListener('mousemove', onMove);
          document.addEventListener('mouseup', onUp);
        });
        resizer.addEventListener('dblclick', function (e) {
          e.preventDefault();
          t.splitRatio = 0.5;
          splitEl.style.setProperty('--term-split', '50%');
        });
      }

      // 滚动到底 & 聚焦
      wrap.querySelectorAll('.term-body').forEach(function (body) { body.scrollTop = body.scrollHeight; });
      if (t.focusSearch && t.searchOpen) {
        var fi = wrap.querySelector('#term-find-input');
        if (fi) { fi.focus(); fi.select(); }
        t.focusSearch = false;
      }
      var focusPane = t.split ? (t.paneActive === 'right' ? 'right' : 'left') : 'left';
      var targetInput = wrap.querySelector('[data-term-input="' + focusPane + '"]');
      if (targetInput) setTimeout(function () { if (!t.searchOpen) targetInput.focus(); }, 0);
    }
  };

  // 终端基础能力（供连接功能创建 / 重连 SSH 会话）
  OS.termIsSsh = isSsh;
  OS.termData = data;
  OS.termSessionById = sessionById;
  OS.termActiveSession = activeSession;
  OS.termNextSessionId = nextSessionId;
  OS.termHomeOf = homeOf;
  OS.termShellOf = shellOf;
  OS.termSessionBlocking = sessionBlocking;
  OS.termTerminateSession = terminateSession;
  OS.termRunInitCommand = function (session, cmd) { runCommand(session, cmd, 'left', { init: true }); };
  OS.termFocusInput = function (paneName) {
    setTimeout(function () { var i = document.querySelector('[data-term-input="' + (paneName || 'left') + '"]'); if (i) i.focus(); }, 0);
  };

  // 副栏模式按钮（终端标签页副栏默认隐藏）
  OS.termBindSubbar = function () {};
})();
