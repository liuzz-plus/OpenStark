// 连接功能：左侧工具栏独立侧栏「连接」（分组连接目录树）+ 一级标签页连接工作区
// - 左侧栏：多级分组、搜索、新建连接/分组、连接右键（连接、编辑、编辑权限与认证、复制、移至分组、删除）
// - 双击或右键连接打开最上方的一级标签页（id conn:<connId>，标签名 协议@IP，每个连接仅一个标签页）
// - 标签页内：左侧远端服务器文件树（新建/重命名/删除/权限编辑等），右侧可新建多个此连接的终端
// - 连接配置保存在安装目录 data/connections/connections.toml（演示数据在 OS.data.connections）
(function () {
  var OS = window.OS;

  var CS = OS.connectionsState = OS.connectionsState || { q: '', collapsed: {}, selected: null, openSeq: 0 };
  OS.connRuntime = OS.connRuntime || {};

  function connData() {
    var d = OS.data.connections || (OS.data.connections = { groups: [], list: [] });
    if (!d.groups) d.groups = [];
    if (!d.list) d.list = [];
    return d;
  }
  function escHtml(s) { return OS.esc(s); }
  function connById(id) { return connData().list.filter(function (c) { return c.id === id; })[0] || null; }
  function groupById(id) { return connData().groups.filter(function (g) { return g.id === id; })[0] || null; }
  function nextConnId() {
    var n = 1;
    connData().list.forEach(function (c) { var m = /^c-(\d+)$/.exec(c.id); if (m && +m[1] >= n) n = +m[1] + 1; });
    return 'c-' + n;
  }
  function nextGroupId() {
    var n = 1;
    connData().groups.forEach(function (g) { var m = /^g-(\d+)$/.exec(g.id); if (m && +m[1] >= n) n = +m[1] + 1; });
    return 'g-' + n;
  }
  var PROTO = {
    ssh: { label: 'SSH', icon: 'conn-ssh', port: 22 },
    rdp: { label: 'RDP', icon: 'conn-rdp', port: 3389 },
    telnet: { label: 'Telnet', icon: 'conn-telnet', port: 23 },
    tunnel: { label: '隧道', icon: 'conn-tunnel', port: 5432 },
    vnc: { label: 'VNC', icon: 'conn-vnc', port: 5900 }
  };
  function protoOf(c) { return PROTO[(c && c.protocol) || 'ssh'] || PROTO.ssh; }
  function protoLabel(p) { return (PROTO[p] || PROTO.ssh).label; }
  function protoIcon(p) { return (PROTO[p] || PROTO.ssh).icon; }
  OS.connProtoIcon = protoIcon;
  OS.connProtoLabel = protoLabel;
  function connUser(c) { return c.user || (c.protocol === 'rdp' ? 'administrator' : 'root'); }
  function connPort(c) { return c.port || protoOf(c).port || 22; }
  function connAddr(c) {
    if (!c) return '';
    var p = connPort(c), def = protoOf(c).port;
    var h = connUser(c) + '@' + c.host;
    if (p && p !== def) h += ':' + p;
    return h;
  }
  function connTabLabel(c) { return ((c && c.protocol) || 'ssh') + '@' + (c && c.host || ''); }
  function connHome(c) {
    var u = connUser(c);
    return u === 'root' || u === 'administrator' ? '/root' : '/home/' + u;
  }
  function connStatus(c) {
    var r = OS.connRuntime[c.id];
    if (!r) return 'idle';
    if (r.connectState === 'connected') return 'connected';
    if (r.connectState === 'connecting') return 'connecting';
    if (r.connectState === 'failed') return 'failed';
    return 'disconnected';
  }
  var STATUS_LABEL = { idle: '未连接', connected: '已连接', connecting: '连接中', failed: '连接失败', disconnected: '已断开' };

  // ===== 连接运行时：文件树 + 多个终端 =====
  function fsNode(name, type, extra) {
    var n = { name: name, type: type, children: type === 'dir' ? [] : null, perm: type === 'dir' ? '755' : '644', owner: 'root', group: 'root' };
    if (extra) for (var k in extra) n[k] = extra[k];
    return n;
  }
  function buildRemoteFs(conn) {
    var home = connHome(conn), u = connUser(conn);
    var root = fsNode(home, 'dir', { perm: '750', owner: u, group: u });
    var app = fsNode('app', 'dir', { perm: '755', owner: u, group: u });
    app.children.push(fsNode('order-service.jar', 'file', { perm: '644', owner: u, group: u, size: '42.6 MB' }));
    var conf = fsNode('conf', 'dir', { perm: '755', owner: u, group: u });
    conf.children.push(fsNode('application.yml', 'file', { perm: '640', owner: u, group: u, size: '2.1 KB' }));
    app.children.push(conf);
    var logs = fsNode('logs', 'dir', { perm: '775', owner: u, group: u });
    logs.children.push(fsNode('app.log', 'file', { perm: '644', owner: u, group: u, size: '1.2 MB' }));
    logs.children.push(fsNode('error.log', 'file', { perm: '644', owner: u, group: u, size: '36 KB' }));
    var scripts = fsNode('scripts', 'dir', { perm: '755', owner: u, group: u });
    scripts.children.push(fsNode('deploy.sh', 'file', { perm: '755', owner: u, group: u, size: '1.4 KB' }));
    scripts.children.push(fsNode('healthcheck.sh', 'file', { perm: '755', owner: u, group: u, size: '812 B' }));
    var systemd = fsNode('systemd', 'dir', { perm: '755', owner: u, group: u });
    systemd.children.push(fsNode('order.service', 'file', { perm: '644', owner: u, group: u, size: '512 B' }));
    root.children.push(app, logs, scripts, systemd, fsNode('README.md', 'file', { perm: '644', owner: u, group: u, size: '1.2 KB' }));
    return root;
  }
  function makeTerminal(conn, idx) {
    var home = connHome(conn);
    return {
      id: 't' + idx, index: idx, cwd: home, cwdRel: home,
      history: [], histIdx: 0, blocks: [{
        sys: true, lines: [
          conn.protocol === 'ssh' ? 'Welcome to ' + conn.host + ' (Ubuntu 22.04.4 LTS)' :
          conn.protocol === 'telnet' ? 'Trying ' + conn.host + '... Connected.' :
          conn.protocol === 'rdp' || conn.protocol === 'vnc' ? '[INFO] 图形会话已建立 · ' + conn.host :
          '[INFO] 隧道会话 · ' + (conn.localHost || '127.0.0.1') + ':' + (conn.localPort || 15432) + ' → ' + (conn.remoteHost || '127.0.0.1') + ':' + (conn.remotePort || connPort(conn)),
          'Last login: 2026-12-30 09:12:41 from 10.0.0.5'
        ]
      }]
    };
  }
  function getRuntime(conn) {
    var r = OS.connRuntime[conn.id];
    if (!r) {
      r = OS.connRuntime[conn.id] = {
        connectState: 'connecting', connectError: '', fs: buildRemoteFs(conn), collapsedFs: {}, selectedFs: null,
        terminals: [], activeTerm: 0, seq: 0, viewMode: 'terminal', _timer: null
      };
      r.terminals.push(makeTerminal(conn, 1));
      r.seq = 1;
      r.activeTerm = 0;
    }
    return r;
  }
  function startConnection(conn, opts) {
    opts = opts || {};
    var r = getRuntime(conn);
    if (r._timer) { clearTimeout(r._timer); r._timer = null; }
    r.connectState = 'connecting';
    r.connectError = '';
    var offline = !!conn.offline;
    r._timer = setTimeout(function () {
      r._timer = null;
      if (offline) {
        r.connectState = 'failed';
        r.connectError = '连接超时（' + conn.host + ':' + connPort(conn) + ' 无响应）';
        OS.render();
        return;
      }
      r.connectState = 'connected';
      if (conn.initCmd && r.terminals[0]) {
        conn.initCmd.split('&&').map(function (x) { return x.trim(); }).filter(Boolean).forEach(function (part) {
          if (part.indexOf('cd ') === 0) {
            var t = r.terminals[0];
            t.cwd = part.slice(3).trim().charAt(0) === '/' ? part.slice(3).trim() : (t.cwd.replace(/\/$/, '') + '/' + part.slice(3).trim());
          } else {
            r.terminals[0].blocks.push({ cmd: part, lines: ['（演示）初始命令已执行：' + part], exitCode: 0 });
          }
        });
      }
      OS.render();
      if (OS.updateTabLabel) OS.updateTabLabel('conn:' + conn.id, connTabLabel(conn));
      OS.connFocusTerminal(conn.id);
    }, offline ? 900 : 600);
  }
  OS.connReconnect = function (connId) {
    var c = connById(connId);
    if (!c) return;
    startConnection(c);
    OS.render();
  };
  OS.connFocusTerminal = function (connId) {
    setTimeout(function () {
      var el = OS.$('.conn-term-input-current') || OS.$('#conn-term-input');
      if (el) el.focus();
    }, 0);
  };
  OS.openConnectionTab = function (connId) {
    var c = connById(connId);
    if (!c) return;
    if (OS.connAddr) {} // noop
    CS.selected = connId;
    OS.openTab({ id: 'conn:' + connId, label: connTabLabel(c), kind: 'connection', payload: { connId: connId, proto: c.protocol || 'ssh' } }, { preview: false });
    var r = OS.connRuntime[connId];
    if (!r || r.connectState !== 'connected' || r.connectState === 'failed') startConnection(c);
  };
  OS.connOpen = OS.openConnectionTab;
  OS.connAddr = connAddr;
  OS.connTabLabel = connTabLabel;
  OS.connStatus = connStatus;
  OS.connOfSession = function (s) { return s && s.connId ? connById(s.connId) : null; };
  OS.connReconnectSession = function (sessionId) {
    var r = null, cid = null;
    Object.keys(OS.connRuntime).forEach(function (k) { if (OS.connRuntime[k].terminals.some(function (t) { return t.id === sessionId; })) { r = OS.connRuntime[k]; cid = k; } });
    if (r && cid) { startConnection(connById(cid)); OS.render(); }
  };

  // ===== 连接配置弹层（按连接类型显示对应参数；五种类型综合常见客户端字段） =====
  function connGroupOpts(selected, allowNone) {
    function pathOf(g) {
      var parts = [], cur = g, guard = 0;
      while (cur && guard++ < 20) { parts.unshift(cur.name); cur = cur.parentId ? groupById(cur.parentId) : null; }
      return parts.join(' / ');
    }
    var opts = allowNone ? '<option value=""' + (!selected ? ' selected' : '') + '>未分组</option>' : '';
    return opts + connData().groups.map(function (g) { return '<option value="' + escHtml(g.id) + '"' + (selected === g.id ? ' selected' : '') + '>' + escHtml(pathOf(g)) + '</option>'; }).join('');
  }
  function groupPath(g) {
    var parts = [], cur = g, guard = 0;
    while (cur && guard++ < 20) { parts.unshift(cur.name); cur = cur.parentId ? groupById(cur.parentId) : null; }
    return parts.join(' / ');
  }
  function connDefaults(protocol) {
    var base = {
      protocol: protocol, port: ({ ssh: 22, rdp: 3389, telnet: 23, tunnel: 5432, vnc: 5900 })[protocol] || 22,
      user: protocol === 'rdp' ? 'administrator' : (protocol === 'vnc' ? 'vncuser' : (protocol === 'tunnel' ? '' : 'root')),
      auth: 'key', keyPath: '', keyText: '', hasPassphrase: false, hasPassword: false,
      jumpId: '', initCmd: '', note: '', encoding: 'UTF-8', keepalive: 60, timeout: 10, compression: false, compressionLevel: 0, x11: false, agentForward: false, pty: 'xterm-256color'
    };
    if (protocol === 'rdp') Object.assign(base, { auth: 'password', security: 'nla', resolution: '1920x1080', fullscreen: false, colorDepth: '32', clipboard: true, audio: true, driveRedirect: false, printerRedirect: false, gateway: '' });
    if (protocol === 'telnet') Object.assign(base, { auth: 'none', telnetTermType: 'xterm-256color', telnetLocalEcho: false, telnetNewLine: 'CRLF', telnetBackspace: 'DEL' });
    if (protocol === 'tunnel') Object.assign(base, { auth: 'password', tunnelType: 'local', localHost: '127.0.0.1', localPort: 15432, remoteHost: '127.0.0.1', remotePort: 5432, autoStart: true, autoReconnect: true });
    if (protocol === 'vnc') Object.assign(base, { auth: 'password', vncEncryption: 'prefer', vncQuality: 'auto', vncScaling: 'fit', vncViewOnly: false, vncShared: true, vncColorDepth: '32' });
    return base;
  }
  function connFieldHtml(label, control, hint) {
    return '<label class="conn-field"><span class="conn-field-label">' + label + '</span>' + control + (hint ? '<span class="conn-field-hint">' + hint + '</span>' : '') + '</label>';
  }
  function connSectionHtml(title, body) {
    return '<div class="conn-section"><div class="conn-section-title">' + escHtml(title) + '</div>' + body + '</div>';
  }
  OS.connOpenDialog = function (connId, opts) {
    opts = opts || {};
    var existing = connId ? connById(connId) : null;
    var existingProto = (existing && existing.protocol) || 'ssh';
    var c = existing ? Object.assign(connDefaults(existingProto), JSON.parse(JSON.stringify(existing))) : Object.assign({
      id: nextConnId(), groupId: opts.groupId != null ? opts.groupId : '', name: '', host: ''
    }, connDefaults('ssh'));
    var proto = c.protocol || 'ssh';
    var protoOpts = ['ssh', 'rdp', 'telnet', 'tunnel', 'vnc'].map(function (p) { return '<option value="' + p + '"' + (proto === p ? ' selected' : '') + '>' + protoLabel(p) + '</option>'; }).join('');
    var encOpts = ['UTF-8', 'GBK', 'GB18030', 'Big5', 'Shift_JIS', 'ISO-8859-1'].map(function (e) { return '<option' + (c.encoding === e ? ' selected' : '') + '>' + e + '</option>'; }).join('');
    var jumps = connData().list.filter(function (x) { return !existing || x.id !== existing.id; }).map(function (x) { return '<option value="' + escHtml(x.id) + '"' + (c.jumpId === x.id ? ' selected' : '') + '>' + escHtml(x.name) + '（' + escHtml(connAddr(x)) + '）</option>'; }).join('');
    var authOptsSsh = [['key', '私钥文件'], ['password', '密码'], ['agent', 'SSH Agent'], ['keyboard', '键盘交互']].map(function (a) { return '<option value="' + a[0] + '"' + (c.auth === a[0] ? ' selected' : '') + '>' + a[1] + '</option>'; }).join('');
    var authOptsRdp = [['password', '密码'], ['smartcard', '智能卡'], ['nla', 'NLA 凭据']].map(function (a) { return '<option value="' + a[0] + '"' + (c.auth === a[0] ? ' selected' : '') + '>' + a[1] + '</option>'; }).join('');
    var authOptsTelnet = [['none', '无认证'], ['password', '密码'], ['keyboard', '键盘交互']].map(function (a) { return '<option value="' + a[0] + '"' + (c.auth === a[0] ? ' selected' : '') + '>' + a[1] + '</option>'; }).join('');
    var authOptsTunnel = [['password', '密码'], ['key', '私钥文件'], ['agent', 'SSH Agent']].map(function (a) { return '<option value="' + a[0] + '"' + (c.auth === a[0] ? ' selected' : '') + '>' + a[1] + '</option>'; }).join('');
    var authOptsVnc = [['password', 'VNC 密码'], ['none', '无认证'], ['dcom', 'Windows 凭据']].map(function (a) { return '<option value="' + a[0] + '"' + (c.auth === a[0] ? ' selected' : '') + '>' + a[1] + '</option>'; }).join('');
    function field(label, control, hint) { return '<label class="conn-field"><span class="conn-field-label">' + label + '</span>' + control + (hint ? '<span class="conn-field-hint">' + hint + '</span>' : '') + '</label>'; }
    function section(id, title, inner) { return '<div class="conn-section" data-conn-section="' + id + '"><div class="conn-section-title">' + escHtml(title) + '</div><div class="conn-section-body">' + inner + '</div></div>'; }
    var html = '<div class="dialog conn-dialog" role="dialog" aria-modal="true">' +
      '<div class="dialog-head"><h2>' + (existing ? '编辑连接' : '新建连接') + '</h2><button class="icon-btn" data-close="1" aria-label="关闭对话框">' + OS.icon('close', 'ico-sm') + '</button></div>' +
      '<div class="dialog-body conn-form">' +
      '<div class="conn-form-grid conn-form-grid-3">' +
      field('名称', '<input class="input" id="cf-name" value="' + escHtml(c.name) + '" placeholder="如 prod-web-01" autocomplete="off" spellcheck="false">') +
      field('分组', '<select class="input" id="cf-group">' + connGroupOpts(c.groupId, true) + '</select>') +
      field('连接类型', '<select class="input" id="cf-proto">' + protoOpts + '</select>') +
      '</div>' +
      '<div class="conn-form-grid conn-form-grid-addr">' +
      field('主机 / IP', '<input class="input" id="cf-host" value="' + escHtml(c.host) + '" placeholder="10.0.1.21 或 host.example.com" autocomplete="off" spellcheck="false">') +
      field('端口', '<input class="input" id="cf-port" type="number" min="1" max="65535" value="' + escHtml(c.port || 22) + '">') +
      field('用户名', '<input class="input" id="cf-user" value="' + escHtml(c.user || '') + '" placeholder="root / administrator" autocomplete="off" spellcheck="false">') +
      '</div>' +
      // SSH section
      '<div data-conn-proto="ssh">' +
      section('ssh-auth', '认证与密钥', '<div class="conn-form-grid">' +
        field('认证方式', '<select class="input" id="cf-auth-ssh">' + authOptsSsh + '</select>') +
        '<label class="conn-field"><span class="conn-field-label">身份文件</span><div class="conn-file-pick"><input class="input" id="cf-keypath" value="' + escHtml(c.keyPath || '') + '" placeholder="选择私钥文件" readonly><button type="button" class="btn btn-sm" data-pick-file="cf-keypath" data-pick-title="选择私钥文件">' + OS.icon('folder-open', 'ico-sm') + '选择</button></div>' +
        '<div class="conn-file-actions"><button type="button" class="btn btn-sm btn-ghost" data-key-paste="cf-keypath">' + OS.icon('copy', 'ico-sm') + '粘贴私钥内容</button><input type="file" id="cf-key-file" class="conn-file-native" accept=".pem,.key,.ppk,*"></div>' +
        '<span class="conn-key-status" id="cf-key-status">' + (c.keyPath ? '已选择：' + escHtml(c.keyPath) : '未选择文件，也可粘贴私钥文本') + '</span></label>' +
        '</div><div class="conn-form-grid conn-form-grid-2">' +
        field('登录密码', '<input class="input" id="cf-password-ssh" type="password" placeholder="' + (c.hasPassword ? '已保存，留空保持不变' : '登录密码') + '" autocomplete="new-password">') +
        '<label class="conn-check conn-check-inline"><input type="checkbox" id="cf-passphrase"' + (c.hasPassphrase ? ' checked' : '') + '><span>私钥带有口令</span></label>' +
        '</div>') +
      section('ssh-adv', 'SSH 终端', '<div class="conn-form-grid">' +
        field('终端类型', '<select class="input" id="cf-pty">' + ['xterm-256color','xterm','vt100','dumb'].map(function (x) { return '<option' + (c.pty === x ? ' selected' : '') + '>' + x + '</option>'; }).join('') + '</select>') +
        field('编码', '<select class="input" id="cf-encoding-ssh">' + encOpts + '</select>') +
        '</div><div class="conn-form-grid">' +
        field('跳板机', '<select class="input" id="cf-jump"><option value="">不使用跳板机</option>' + jumps + '</select>') +
        field('保活间隔', '<input class="input" id="cf-keepalive-ssh" type="number" min="0" max="3600" value="' + escHtml(c.keepalive != null ? c.keepalive : 60) + '">', '秒，0 表示关闭') +
        '</div><div class="conn-check-row"><label class="conn-check"><input type="checkbox" id="cf-compression"' + (c.compression ? ' checked' : '') + '><span>压缩传输</span></label><label class="conn-check"><input type="checkbox" id="cf-agent-forward"' + (c.agentForward ? ' checked' : '') + '><span>转发 SSH Agent</span></label><label class="conn-check"><input type="checkbox" id="cf-x11"' + (c.x11 ? ' checked' : '') + '><span>X11 转发</span></label></div>') +
      '</div>' +
      // RDP section
      '<div data-conn-proto="rdp" hidden>' + section('rdp', 'RDP 参数', '<div class="conn-form-grid">' +
        field('认证方式', '<select class="input" id="cf-auth-rdp">' + authOptsRdp + '</select>') +
        field('登录密码', '<input class="input" id="cf-password-rdp" type="password" placeholder="' + (c.hasPassword ? '已保存，留空保持不变' : '登录密码') + '" autocomplete="new-password">') +
        field('安全协议', '<select class="input" id="cf-rdp-security"><option value="nla"' + (c.security === 'nla' ? ' selected' : '') + '>NLA（推荐）</option><option value="tls"' + (c.security === 'tls' ? ' selected' : '') + '>TLS</option><option value="rdp"' + (c.security === 'rdp' ? ' selected' : '') + '>RDP</option></select>') +
        field('分辨率', '<select class="input" id="cf-rdp-res"><option' + (c.resolution === '1920x1080' ? ' selected' : '') + '>1920x1080</option><option' + (c.resolution === '1280x720' ? ' selected' : '') + '>1280x720</option><option' + (c.resolution === '1024x768' ? ' selected' : '') + '>1024x768</option></select>') +
        field('色深', '<select class="input" id="cf-rdp-color"><option' + (c.colorDepth === '32' ? ' selected' : '') + '>32</option><option' + (c.colorDepth === '16' ? ' selected' : '') + '>16</option><option' + (c.colorDepth === '24' ? ' selected' : '') + '>24</option></select>') +
        field('RD 网关', '<input class="input" id="cf-rdp-gateway" value="' + escHtml(c.gateway || '') + '" placeholder="可选" autocomplete="off" spellcheck="false">') +
        '</div><div class="conn-check-row"><label class="conn-check"><input type="checkbox" id="cf-rdp-full"' + (c.fullscreen ? ' checked' : '') + '><span>全屏启动</span></label><label class="conn-check"><input type="checkbox" id="cf-rdp-clipboard"' + (c.clipboard ? ' checked' : '') + '><span>剪贴板共享</span></label><label class="conn-check"><input type="checkbox" id="cf-rdp-audio"' + (c.audio ? ' checked' : '') + '><span>音频重定向</span></label><label class="conn-check"><input type="checkbox" id="cf-rdp-drive"' + (c.driveRedirect ? ' checked' : '') + '><span>磁盘重定向</span></label></div>') +
      '</div>' +
      // Telnet section
      '<div data-conn-proto="telnet" hidden>' + section('telnet', 'Telnet 参数', '<div class="conn-form-grid">' +
        field('登录密码', '<input class="input" id="cf-password-telnet" type="password" placeholder="' + (c.hasPassword ? '已保存，留空保持不变' : '登录密码') + '" autocomplete="new-password">') +
        field('认证方式', '<select class="input" id="cf-auth-telnet">' + authOptsTelnet + '</select>') +
        field('编码', '<select class="input" id="cf-encoding-telnet">' + encOpts + '</select>') +
        field('终端类型', '<input class="input" id="cf-telnet-term" value="' + escHtml(c.telnetTermType || 'xterm-256color') + '" placeholder="xterm-256color">') +
        field('换行符', '<select class="input" id="cf-telnet-newline"><option value="CRLF"' + (c.telnetNewLine === 'CRLF' ? ' selected' : '') + '>CRLF（Windows）</option><option value="LF"' + (c.telnetNewLine === 'LF' ? ' selected' : '') + '>LF（Unix）</option><option value="CR"' + (c.telnetNewLine === 'CR' ? ' selected' : '') + '>CR</option></select>') +
        '</div><div class="conn-check-row"><label class="conn-check"><input type="checkbox" id="cf-telnet-echo"' + (c.telnetLocalEcho ? ' checked' : '') + '><span>本地回显</span></label></div>') +
      '</div>' +
      // Tunnel section
      '<div data-conn-proto="tunnel" hidden>' + section('tunnel', '隧道与转发', '<div class="conn-form-grid">' +
        field('认证方式', '<select class="input" id="cf-auth-tunnel">' + authOptsTunnel + '</select>') +
        field('登录密码', '<input class="input" id="cf-password-tunnel" type="password" placeholder="' + (c.hasPassword ? '已保存，留空保持不变' : '登录密码') + '" autocomplete="new-password">') +
        '<label class="conn-field"><span class="conn-field-label">身份文件</span><div class="conn-file-pick"><input class="input" id="cf-keypath-tunnel" value="' + escHtml(c.keyPath || '') + '" placeholder="选择私钥文件" readonly><button type="button" class="btn btn-sm" data-pick-file="cf-keypath-tunnel" data-pick-title="选择私钥文件">' + OS.icon('folder-open', 'ico-sm') + '选择</button></div>' +
        '<div class="conn-file-actions"><button type="button" class="btn btn-sm btn-ghost" data-key-paste="cf-keypath-tunnel">' + OS.icon('copy', 'ico-sm') + '粘贴私钥内容</button><input type="file" id="cf-key-file-tunnel" class="conn-file-native" accept=".pem,.key,.ppk,*"></div>' +
        '<span class="conn-key-status" id="cf-key-status-tunnel">' + (c.keyPath ? '已选择：' + escHtml(c.keyPath) : '未选择文件，也可粘贴私钥文本') + '</span></label>' +
        field('隧道类型', '<select class="input" id="cf-tunnel-type"><option value="local"' + (c.tunnelType === 'local' ? ' selected' : '') + '>本地转发（-L）</option><option value="remote"' + (c.tunnelType === 'remote' ? ' selected' : '') + '>远程转发（-R）</option><option value="dynamic"' + (c.tunnelType === 'dynamic' ? ' selected' : '') + '>动态转发（-D / SOCKS）</option></select>') +
        field('本地地址', '<input class="input" id="cf-tunnel-localhost" value="' + escHtml(c.localHost || '127.0.0.1') + '" placeholder="127.0.0.1">') +
        field('本地端口', '<input class="input" id="cf-tunnel-localport" type="number" min="1" max="65535" value="' + escHtml(c.localPort || 15432) + '">') +
        field('远端主机', '<input class="input" id="cf-tunnel-remotehost" value="' + escHtml(c.remoteHost || '127.0.0.1') + '" placeholder="127.0.0.1">') +
        field('远端端口', '<input class="input" id="cf-tunnel-remoteport" type="number" min="1" max="65535" value="' + escHtml(c.remotePort || 5432) + '">') +
        '</div><div class="conn-check-row"><label class="conn-check"><input type="checkbox" id="cf-tunnel-auto"' + (c.autoStart ? ' checked' : '') + '><span>连接后自动启动转发</span></label><label class="conn-check"><input type="checkbox" id="cf-tunnel-reconnect"' + (c.autoReconnect ? ' checked' : '') + '><span>断线自动重连</span></label></div>') +
      '</div>' +
      // VNC section
      '<div data-conn-proto="vnc" hidden>' + section('vnc', 'VNC 参数', '<div class="conn-form-grid">' +
        field('登录密码', '<input class="input" id="cf-password-vnc" type="password" placeholder="' + (c.hasPassword ? '已保存，留空保持不变' : '登录密码') + '" autocomplete="new-password">') +
        field('认证方式', '<select class="input" id="cf-auth-vnc">' + authOptsVnc + '</select>') +
        field('加密方式', '<select class="input" id="cf-vnc-enc"><option value="prefer"' + (c.vncEncryption === 'prefer' ? ' selected' : '') + '>优先加密</option><option value="always"' + (c.vncEncryption === 'always' ? ' selected' : '') + '>强制加密</option><option value="never"' + (c.vncEncryption === 'never' ? ' selected' : '') + '>不加密</option></select>') +
        field('画质', '<select class="input" id="cf-vnc-quality"><option value="auto"' + (c.vncQuality === 'auto' ? ' selected' : '') + '>自动</option><option value="high"' + (c.vncQuality === 'high' ? ' selected' : '') + '>高画质</option><option value="low"' + (c.vncQuality === 'low' ? ' selected' : '') + '>低带宽</option></select>') +
        field('缩放', '<select class="input" id="cf-vnc-scale"><option value="fit"' + (c.vncScaling === 'fit' ? ' selected' : '') + '>适应窗口</option><option value="100"' + (c.vncScaling === '100' ? ' selected' : '') + '>原始比例</option></select>') +
        field('色深', '<select class="input" id="cf-vnc-color"><option' + (c.vncColorDepth === '32' ? ' selected' : '') + '>32</option><option' + (c.vncColorDepth === '16' ? ' selected' : '') + '>16</option></select>') +
        '</div><div class="conn-check-row"><label class="conn-check"><input type="checkbox" id="cf-vnc-viewonly"' + (c.vncViewOnly ? ' checked' : '') + '><span>仅查看模式</span></label><label class="conn-check"><input type="checkbox" id="cf-vnc-shared"' + (c.vncShared ? ' checked' : '') + '><span>共享会话</span></label></div>') +
      '</div>' +
      // common
      section('common', '通用', '<div class="conn-form-grid">' +
        field('超时（秒）', '<input class="input" id="cf-timeout" type="number" min="1" max="120" value="' + escHtml(c.timeout != null ? c.timeout : 10) + '">') +
        field('初始命令', '<input class="input" id="cf-init" value="' + escHtml(c.initCmd || '') + '" placeholder="登录后自动执行，可选（&& 分隔）" autocomplete="off" spellcheck="false">') +
        '</div>' +
      field('备注', '<input class="input" id="cf-note" value="' + escHtml(c.note || '') + '" placeholder="可选" autocomplete="off" spellcheck="false">') +
      '<div class="conn-form-hint">' + OS.icon('info', 'ico-sm') + '<span>连接配置保存在安装目录 <code>data/connections/connections.toml</code>，不写入工作区。</span></div>') +
      '</div>' +
      '<div class="dialog-foot conn-dialog-foot">' +
      '<button class="btn btn-sm btn-ghost" id="cf-test">' + OS.icon('play', 'ico-sm') + '测试连接</button>' +
      '<span class="grow"></span>' +
      '<button class="btn btn-ghost" data-close="1">取消</button>' +
      '<button class="btn" id="cf-save">保存</button>' +
      '<button class="btn btn-primary" id="cf-save-connect">保存并连接</button>' +
      '</div></div>';
    var ov = OS.openOverlay('conn-edit', html);
    function syncForm() {
      var p = ov.querySelector('#cf-proto').value;
      ov.querySelectorAll('[data-conn-proto]').forEach(function (el) { el.hidden = el.dataset.connProto !== p; });
      var authSsh = ov.querySelector('#cf-auth-ssh');
      if (authSsh) {
        var useKey = authSsh.value === 'key';
        var keyField = ov.querySelector('#cf-keypath').closest('.conn-field');
        if (keyField) keyField.style.display = useKey ? '' : 'none';
        var passLabel = ov.querySelector('#cf-passphrase').closest('.conn-check');
        if (passLabel) passLabel.style.display = useKey ? '' : 'none';
        var pwField = ov.querySelector('#cf-password-ssh').closest('.conn-field');
        if (pwField) pwField.style.display = authSsh.value === 'password' ? '' : 'none';
      }
      var authTun = ov.querySelector('#cf-auth-tunnel');
      if (authTun) {
        var tunKey = authTun.value === 'key';
        var tunKeyField = ov.querySelector('#cf-keypath-tunnel').closest('.conn-field');
        if (tunKeyField) tunKeyField.style.display = tunKey ? '' : 'none';
        var tunPw = ov.querySelector('#cf-password-tunnel').closest('.conn-field');
        if (tunPw) tunPw.style.display = authTun.value === 'password' ? '' : 'none';
      }
    }
    syncForm();
    ov.querySelector('#cf-auth-ssh').addEventListener('change', syncForm);
    ov.querySelector('#cf-auth-tunnel').addEventListener('change', syncForm);
    function bindKeyPicker(inputId, fileId) {
      var input = ov.querySelector('#' + inputId);
      var file = ov.querySelector('#' + fileId);
      var btn = ov.querySelector('[data-pick-file="' + inputId + '"]');
      var paste = ov.querySelector('[data-key-paste="' + inputId + '"]');
      var status = ov.querySelector('#cf-key-status' + (inputId === 'cf-keypath' ? '' : '-tunnel'));
      if (btn && file) {
        btn.addEventListener('click', function () { file.click(); });
        file.addEventListener('change', function () {
          if (file.files && file.files[0]) {
            var f0 = file.files[0];
            input.value = f0.name;
            input.dataset.keyFile = f0.name;
            if (status) status.textContent = '已选择：' + f0.name + '（' + Math.max(1, Math.round(f0.size / 1024)) + ' KB）';
            var reader = new FileReader();
            reader.onload = function () { c.keyText = String(reader.result || ''); input.dataset.keyText = c.keyText; };
            reader.readAsText(f0);
            OS.toast('已选择私钥文件', f0.name, 'success');
          }
        });
      }
      if (paste) {
        paste.addEventListener('click', function () {
          var ta = ov.querySelector('#cf-key-text-dlg');
          if (ta) ta.remove();
          var wrap = document.createElement('div');
          wrap.id = 'cf-key-text-dlg';
          wrap.className = 'conn-key-paste';
          wrap.innerHTML = '<textarea class="input" placeholder="粘贴 -----BEGIN ... PRIVATE KEY----- 私钥内容，粘贴后自动填入" rows="5" spellcheck="false"></textarea><div class="conn-key-paste-foot"><span class="conn-field-hint">私钥内容只保存在本地连接配置中</span><button type="button" class="btn btn-sm btn-primary">使用此私钥</button></div>';
          paste.closest('.conn-field').appendChild(wrap);
          var taEl = wrap.querySelector('textarea'); taEl.focus();
          wrap.querySelector('button').addEventListener('click', function () {
            var txt = taEl.value.trim();
            if (!txt) { OS.toast('私钥内容为空', '请粘贴私钥文本', 'warn'); return; }
            input.value = '（已粘贴私钥内容）';
            input.dataset.keyText = txt;
            input.dataset.pastedKey = '1';
            c.keyText = txt;
            if (status) status.textContent = '已粘贴私钥内容（' + txt.split(/\r?\n/).length + ' 行）';
            wrap.remove();
            OS.toast('已粘贴私钥内容', '保存连接后生效', 'success');
          });
        });
      }
    }
    bindKeyPicker('cf-keypath', 'cf-key-file');
    bindKeyPicker('cf-keypath-tunnel', 'cf-key-file-tunnel');
    ov.querySelector('#cf-proto').addEventListener('change', function () {
      var p = ov.querySelector('#cf-proto').value;
      var prev = ov.dataset.lastProto || proto;
      if (!existing) {
        var d = connDefaults(p);
        var portEl = ov.querySelector('#cf-port');
        var prevDef = ({ ssh: 22, rdp: 3389, telnet: 23, tunnel: 5432, vnc: 5900 })[prev] || 22;
        if (+portEl.value === prevDef || !portEl.value) portEl.value = d.port || 22;
        var userEl = ov.querySelector('#cf-user');
        var prevUser = prev === 'rdp' ? 'administrator' : prev === 'vnc' ? 'vncuser' : prev === 'tunnel' ? '' : 'root';
        if (!userEl.value || userEl.value === prevUser) userEl.value = d.user || '';
        if (p === 'rdp') {
          ov.querySelector('#cf-rdp-security').value = d.security;
          ov.querySelector('#cf-rdp-res').value = d.resolution;
          ov.querySelector('#cf-rdp-color').value = d.colorDepth;
          ov.querySelector('#cf-rdp-clipboard').checked = d.clipboard;
          ov.querySelector('#cf-rdp-audio').checked = d.audio;
          ov.querySelector('#cf-rdp-full').checked = d.fullscreen;
          ov.querySelector('#cf-rdp-drive').checked = d.driveRedirect;
        } else if (p === 'telnet') {
          ov.querySelector('#cf-telnet-term').value = d.telnetTermType;
          ov.querySelector('#cf-telnet-newline').value = d.telnetNewLine;
          ov.querySelector('#cf-telnet-echo').checked = d.telnetLocalEcho;
        } else if (p === 'tunnel') {
          ov.querySelector('#cf-tunnel-type').value = d.tunnelType;
          ov.querySelector('#cf-tunnel-localhost').value = d.localHost;
          ov.querySelector('#cf-tunnel-localport').value = d.localPort;
          ov.querySelector('#cf-tunnel-remotehost').value = d.remoteHost;
          ov.querySelector('#cf-tunnel-remoteport').value = d.remotePort;
          ov.querySelector('#cf-tunnel-auto').checked = d.autoStart;
          ov.querySelector('#cf-tunnel-reconnect').checked = d.autoReconnect;
        } else if (p === 'vnc') {
          ov.querySelector('#cf-vnc-enc').value = d.vncEncryption;
          ov.querySelector('#cf-vnc-quality').value = d.vncQuality;
          ov.querySelector('#cf-vnc-scale').value = d.vncScaling;
          ov.querySelector('#cf-vnc-color').value = d.vncColorDepth;
          ov.querySelector('#cf-vnc-viewonly').checked = d.vncViewOnly;
          ov.querySelector('#cf-vnc-shared').checked = d.vncShared;
        }
      }
      ov.dataset.lastProto = p;
      syncForm();
    });
    ov.dataset.lastProto = proto;
    function collect() {
      var p = ov.querySelector('#cf-proto').value;
      var name = ov.querySelector('#cf-name').value.trim();
      var host = ov.querySelector('#cf-host').value.trim();
      var port = +ov.querySelector('#cf-port').value;
      var user = ov.querySelector('#cf-user').value.trim() || (p === 'rdp' ? 'administrator' : p === 'tunnel' ? '' : p === 'vnc' ? 'vncuser' : 'root');
      if (!name) { OS.toast('无法保存连接', '请填写连接名称', 'warn'); ov.querySelector('#cf-name').focus(); return null; }
      if (!host) { OS.toast('无法保存连接', '请填写主机地址', 'warn'); ov.querySelector('#cf-host').focus(); return null; }
      if (!(port >= 1 && port <= 65535)) { OS.toast('无法保存连接', '端口范围 1–65535', 'warn'); ov.querySelector('#cf-port').focus(); return null; }
      var authEl = ov.querySelector(p === 'ssh' ? '#cf-auth-ssh' : '#cf-auth-' + p);
      var auth = authEl ? authEl.value : 'password';
      var pwInput = p === 'ssh' ? ov.querySelector('#cf-password-ssh') : ov.querySelector('#cf-password-' + p);
      var out = {
        id: c.id, groupId: ov.querySelector('#cf-group').value || '', name: name, protocol: p, host: host, port: port, user: user,
        auth: auth, initCmd: ov.querySelector('#cf-init').value.trim(), note: ov.querySelector('#cf-note').value.trim(),
        encoding: p === 'ssh' ? ov.querySelector('#cf-encoding-ssh').value : p === 'telnet' ? ov.querySelector('#cf-encoding-telnet').value : (c.encoding || 'UTF-8'),
        timeout: Math.max(1, +ov.querySelector('#cf-timeout').value || 10),
        keepalive: p === 'ssh' ? Math.max(0, +(ov.querySelector('#cf-keepalive-ssh').value) || 0) : 0,
        hasPassword: (auth === 'password') ? (!!(pwInput && pwInput.value) || !!c.hasPassword) : false
      };
      if (p === 'ssh') {
        Object.assign(out, { keyPath: auth === 'key' ? (ov.querySelector('#cf-keypath').dataset.keyFile || (ov.querySelector('#cf-keypath').dataset.pastedKey ? '（已粘贴私钥内容）' : ov.querySelector('#cf-keypath').value.trim())) : '',
          keyText: auth === 'key' ? (ov.querySelector('#cf-keypath').dataset.keyText || c.keyText || '') : '',
          hasPassphrase: auth === 'key' && ov.querySelector('#cf-passphrase').checked,
          compression: ov.querySelector('#cf-compression').checked, agentForward: ov.querySelector('#cf-agent-forward').checked, x11: ov.querySelector('#cf-x11').checked,
          pty: ov.querySelector('#cf-pty').value.trim(), jumpId: ov.querySelector('#cf-jump').value || '' });
      } else if (p === 'rdp') {
        Object.assign(out, { security: ov.querySelector('#cf-rdp-security').value, resolution: ov.querySelector('#cf-rdp-res').value, colorDepth: ov.querySelector('#cf-rdp-color').value,
          gateway: ov.querySelector('#cf-rdp-gateway').value.trim(), fullscreen: ov.querySelector('#cf-rdp-full').checked, clipboard: ov.querySelector('#cf-rdp-clipboard').checked,
          audio: ov.querySelector('#cf-rdp-audio').checked, driveRedirect: ov.querySelector('#cf-rdp-drive').checked, jumpId: '' });
      } else if (p === 'telnet') {
        Object.assign(out, { telnetTermType: ov.querySelector('#cf-telnet-term').value.trim() || 'xterm-256color', telnetNewLine: ov.querySelector('#cf-telnet-newline').value,
          telnetLocalEcho: ov.querySelector('#cf-telnet-echo').checked, jumpId: '' });
      } else if (p === 'tunnel') {
        Object.assign(out, { tunnelType: ov.querySelector('#cf-tunnel-type').value, localHost: ov.querySelector('#cf-tunnel-localhost').value.trim() || '127.0.0.1',
          localPort: Math.max(1, +ov.querySelector('#cf-tunnel-localport').value || 15432), remoteHost: ov.querySelector('#cf-tunnel-remotehost').value.trim() || '127.0.0.1',
          remotePort: Math.max(1, +ov.querySelector('#cf-tunnel-remoteport').value || 5432), autoStart: ov.querySelector('#cf-tunnel-auto').checked,
          autoReconnect: ov.querySelector('#cf-tunnel-reconnect').checked, keyPath: auth === 'key' ? (ov.querySelector('#cf-keypath-tunnel').dataset.keyFile || (ov.querySelector('#cf-keypath-tunnel').dataset.pastedKey ? '（已粘贴私钥内容）' : ov.querySelector('#cf-keypath-tunnel').value.trim())) : '', keyText: auth === 'key' ? (ov.querySelector('#cf-keypath-tunnel').dataset.keyText || '') : '', jumpId: '' });
      } else if (p === 'vnc') {
        Object.assign(out, { vncEncryption: ov.querySelector('#cf-vnc-enc').value, vncQuality: ov.querySelector('#cf-vnc-quality').value,
          vncScaling: ov.querySelector('#cf-vnc-scale').value, vncColorDepth: ov.querySelector('#cf-vnc-color').value,
          vncViewOnly: ov.querySelector('#cf-vnc-viewonly').checked, vncShared: ov.querySelector('#cf-vnc-shared').checked, jumpId: '' });
      }
      return out;
    }
    function save(connect) {
      var out = collect();
      if (!out) return;
      var list = connData().list;
      var idx = list.findIndex(function (x) { return x.id === out.id; });
      if (idx >= 0) list[idx] = out; else list.push(out);
      delete OS.connRuntime[out.id];
      OS.closeOverlays();
      OS.toast('已保存连接', out.name + ' · ' + connAddr(out), 'success');
      var tab = OS.state.tabs.filter(function (t) { return t.id === 'conn:' + out.id; })[0];
      if (tab) { tab.label = connTabLabel(out); if (connect) OS.openConnectionTab(out.id); else OS.render(); }
      else if (connect) OS.openConnectionTab(out.id);
      else OS.render();
    }
    ov.querySelector('#cf-save').addEventListener('click', function () { save(false); });
    ov.querySelector('#cf-save-connect').addEventListener('click', function () { save(true); });
    ov.querySelector('#cf-test').addEventListener('click', function () {
      var host = ov.querySelector('#cf-host').value.trim();
      var port = +ov.querySelector('#cf-port').value || 22;
      if (!host) { OS.toast('测试连接', '请先填写主机地址', 'warn'); return; }
      var btn = ov.querySelector('#cf-test');
      btn.disabled = true; btn.innerHTML = '<span class="spinner"></span>测试中…';
      setTimeout(function () {
        if (!ov.hasAttribute('data-open')) return;
        btn.disabled = false; btn.innerHTML = OS.icon('play', 'ico-sm') + '测试连接';
        if (/invalid|fail|unreachable/i.test(host)) OS.toast('连接失败', host + ':' + port + ' · 连接超时', 'danger');
        else OS.toast('连接成功', host + ':' + port + ' · 认证通过（演示）', 'success');
      }, 700);
    });
    setTimeout(function () { var n = ov.querySelector(opts.focusAuth ? '#cf-auth-ssh' : '#cf-name'); if (n) { n.focus(); if (n.select) n.select(); } }, 0);
  };

  // ===== 左侧连接分组树 =====
  function addGroup(parentId) {
    OS.showInputDialog('新建分组', '', function (v) {
      connData().groups.push({ id: nextGroupId(), name: v, parentId: parentId || '' });
      if (parentId) CS.collapsed[parentId] = false;
      OS.toast('已新建分组', v, 'success');
      OS.render();
    }, { label: '分组名称', desc: false, okLabel: '创建' });
  }
  function renameGroup(gid) {
    var g = groupById(gid);
    if (!g) return;
    OS.showInputDialog('重命名分组', g.name, function (v) { g.name = v; OS.render(); }, { label: '分组名称', desc: false, okLabel: '重命名' });
  }
  function deleteGroup(gid) {
    var g = groupById(gid);
    if (!g) return;
    var ids = [];
    (function walk(id) { connData().groups.forEach(function (x) { if (x.parentId === id) { ids.push(x.id); walk(x.id); } }); })(gid);
    var allIds = [gid].concat(ids);
    var cf = connData().list.filter(function (c) { return allIds.indexOf(c.groupId) >= 0; }).length;
    OS.confirm('删除分组', '确定删除分组 <b>' + escHtml(g.name) + '</b> 吗？' + (cf ? '其中的 ' + cf + ' 个连接将移至「未分组」，连接配置不受影响。' : ''), function () {
      connData().groups = connData().groups.filter(function (x) { return allIds.indexOf(x.id) < 0; });
      connData().list.forEach(function (c) { if (allIds.indexOf(c.groupId) >= 0) c.groupId = ''; });
      allIds.forEach(function (id) { delete CS.collapsed[id]; });
      OS.toast('已删除分组', g.name, 'warn');
      OS.render();
    }, '删除', true);
  }
  OS.connDelete = function (id) {
    var c = connById(id);
    if (!c) return;
    OS.confirm('删除连接', '确定删除连接 <b>' + escHtml(c.name) + '</b>（' + escHtml(connAddr(c)) + '）吗？此操作不可恢复。', function () {
      connData().list = connData().list.filter(function (x) { return x.id !== id; });
      connData().list.forEach(function (x) { if (x.jumpId === id) x.jumpId = ''; });
      delete OS.connRuntime[id];
      var st = OS.state;
      st.tabs = st.tabs.filter(function (t) { return t.id !== 'conn:' + id; });
      if (st.activeTab === 'conn:' + id) st.activeTab = st.tabs[0] ? st.tabs[0].id : null;
      if (CS.selected === id) CS.selected = null;
      OS.toast('已删除连接', c.name, 'warn');
      OS.render();
    }, '删除', true);
  };
  OS.connDuplicate = function (id) {
    var c = connById(id);
    if (!c) return;
    var copy = JSON.parse(JSON.stringify(c));
    copy.id = nextConnId(); copy.name = c.name + ' 副本';
    connData().list.push(copy);
    OS.toast('已复制连接', copy.name, 'success');
    OS.render();
  };
  function treeMenu(x, y, kind, id) {
    if (kind === 'conn') {
      var c = connById(id);
      if (!c) return;
      OS.showMenu(x, y, [
        { title: c.name },
        { label: '连接', icon: 'play', key: 'Enter', run: function () { OS.openConnectionTab(id); } },
        { label: '编辑连接…', icon: 'pencil', run: function () { OS.connOpenDialog(id); } },
        { label: '编辑权限与认证…', icon: 'file-key', run: function () { OS.connOpenDialog(id, { focusAuth: true }); } },
        { label: '复制连接', icon: 'copy', run: function () { OS.connDuplicate(id); } },
        { label: '移至分组', icon: 'folder', children: [{ label: '未分组', run: function () { c.groupId = ''; OS.render(); } }].concat(connData().groups.map(function (g) { return { label: groupPath(g), run: function () { c.groupId = g.id; OS.render(); } }; })) },
        { sep: true },
        { label: '删除连接', icon: 'trash', run: function () { OS.connDelete(id); } }
      ]);
    } else {
      var g = groupById(id);
      if (!g) return;
      OS.showMenu(x, y, [
        { title: g.name },
        { label: '新建连接…', icon: 'plus', run: function () { OS.connOpenDialog(null, { groupId: id }); } },
        { label: '新建子分组…', icon: 'folder-plus', run: function () { addGroup(id); } },
        { sep: true },
        { label: '重命名分组…', icon: 'pencil', run: function () { renameGroup(id); } },
        { label: '删除分组', icon: 'trash', run: function () { deleteGroup(id); } }
      ]);
    }
  }
  function visibleConns() {
    var q = (CS.q || '').trim().toLowerCase();
    if (!q) return connData().list;
    return connData().list.filter(function (c) {
      var g = groupById(c.groupId);
      return [c.name, c.host, c.user, c.note, protoLabel(c.protocol), g && g.name].filter(Boolean).join(' ').toLowerCase().indexOf(q) >= 0;
    });
  }
  function connRowHtml(c, depth) {
    var st = connStatus(c);
    var selected = CS.selected === c.id;
    var indent = OS.treeIndent ? OS.treeIndent(depth || 0) : (2 + (depth || 0) * 12);
    return '<button class="tree-row conn-node' + (selected ? ' is-selected' : '') + '" role="treeitem" tabindex="0" data-conn-open="' + escHtml(c.id) + '" style="padding-left:' + indent + 'px" title="' + escHtml(protoLabel(c.protocol) + ' · ' + connAddr(c) + (c.note ? ' · ' + c.note : '')) + '">' +
      '<span class="tree-arrow is-leaf" aria-hidden="true">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
      '<span class="tree-ico conn-node-ico">' + OS.icon(protoIcon(c.protocol), 'ico-sm') + '</span>' +
      '<span class="conn-node-main"><span class="conn-node-name">' + escHtml(c.name) + '</span><span class="conn-node-sub">' + escHtml(connUser(c) + '@' + c.host) + '</span></span>' +
      '<span class="conn-status is-' + st + '" title="' + STATUS_LABEL[st] + '"></span>' +
      '</button>';
  }
  function treeHtml() {
    var shown = visibleConns();
    var q = (CS.q || '').trim();
    var map = {};
    connData().groups.forEach(function (g) { map[g.id] = { g: g, items: [], children: [] }; });
    shown.forEach(function (c) { if (c.groupId && map[c.groupId]) map[c.groupId].items.push(c); });
    var roots = [];
    Object.keys(map).forEach(function (id) { var n = map[id]; if (n.g.parentId && map[n.g.parentId]) map[n.g.parentId].children.push(n); else roots.push(n); });
    function renderNode(n, depth) {
      var collapsed = !!CS.collapsed[n.g.id] && !q;
      var tot = 0;
      (function cnt(x) { tot += x.items.length; x.children.forEach(cnt); })(n);
      if (q && !tot) return '';
      var items = n.items.map(function (c) { return connRowHtml(c, depth + 1); }).join('');
      var kids = n.children.map(function (ch) { return renderNode(ch, depth + 1); }).join('');
      var indent = OS.treeIndent ? OS.treeIndent(depth) : (2 + depth * 12);
      return '<div class="conn-grp' + (collapsed ? ' is-collapsed' : '') + '">' +
        '<button class="tree-row tree-dir conn-grp-row' + (collapsed ? '' : ' is-open') + '" role="treeitem" aria-expanded="' + !collapsed + '" data-conn-group-toggle="' + escHtml(n.g.id) + '" style="padding-left:' + indent + 'px">' +
        '<span class="tree-arrow' + (collapsed ? '' : ' is-open') + '">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
        '<span class="tree-ico">' + OS.folderIcon('normal') + '</span>' +
        '<span class="name conn-grp-name">' + escHtml(n.g.name) + '</span><span class="conn-grp-count">' + tot + '</span></button>' +
        (collapsed ? '' : '<div class="conn-grp-children">' + items + kids + '</div>') + '</div>';
    }
    var html = roots.map(function (r) { return renderNode(r, 0); }).join('');
    var ungrouped = shown.filter(function (c) { return !c.groupId || !groupById(c.groupId); });
    if (ungrouped.length) {
      html += '<div class="conn-grp"><button class="tree-row tree-dir conn-grp-row is-static is-open" style="padding-left:' + (OS.treeIndent ? OS.treeIndent(0) : 2) + 'px"><span class="tree-arrow is-leaf"></span><span class="tree-ico">' + OS.folderIcon('normal') + '</span><span class="name conn-grp-name">未分组</span><span class="conn-grp-count">' + ungrouped.length + '</span></button><div class="conn-grp-children">' + ungrouped.map(function (c) { return connRowHtml(c, 1); }).join('') + '</div></div>';
    }
    if (!html) html = '<div class="conn-empty">' + (q ? '没有匹配的连接' : '还没有连接<br>点击上方 + 新建连接') + '</div>';
    return html;
  }
  function bindTree(root) {
    OS.$$('[data-conn-group-toggle]', root).forEach(function (row) {
      row.addEventListener('click', function () { CS.collapsed[row.dataset.connGroupToggle] = !CS.collapsed[row.dataset.connGroupToggle]; refreshConnTree(); });
      row.addEventListener('contextmenu', function (e) { e.preventDefault(); e.stopPropagation(); treeMenu(e.clientX, e.clientY, 'group', row.dataset.connGroupToggle); });
    });
    OS.$$('[data-conn-open]', root).forEach(function (row) {
      row.addEventListener('click', function (e) { e.stopPropagation(); CS.selected = row.dataset.connOpen; OS.render(); });
      row.addEventListener('dblclick', function (e) { e.preventDefault(); e.stopPropagation(); OS.openConnectionTab(row.dataset.connOpen); });
      row.addEventListener('keydown', function (e) { if (e.key === 'Enter') { e.preventDefault(); OS.openConnectionTab(row.dataset.connOpen); } });
      row.addEventListener('contextmenu', function (e) { e.preventDefault(); e.stopPropagation(); CS.selected = row.dataset.connOpen; OS.render(); treeMenu(e.clientX, e.clientY, 'conn', row.dataset.connOpen); });
    });
  }
  function refreshConnTree() {
    var host = OS.$('#conn-tree-host') || OS.$('#conn-view-tree');
    if (host) { var sc = host.parentNode ? host.parentNode.scrollTop : 0; host.innerHTML = treeHtml(); bindTree(host); if (host.parentNode) host.parentNode.scrollTop = sc; }
  }
  OS.connPanel = {
    title: '连接',
    headActions: '<button class="icon-btn" data-conn-head="new" title="新建连接" aria-label="新建连接">' + OS.icon('plus', 'ico-sm') + '</button>' +
      '<button class="icon-btn" data-conn-head="new-group" title="新建分组" aria-label="新建分组">' + OS.icon('folder-plus', 'ico-sm') + '</button>' +
      '<button class="icon-btn" data-conn-head="refresh" title="刷新" aria-label="刷新">' + OS.icon('refresh-cw', 'ico-sm') + '</button>',
    bind: function () {
      OS.$$('[data-conn-head]').forEach(function (b) {
        b.addEventListener('click', function (e) {
          e.stopPropagation();
          var act = b.dataset.connHead;
          if (act === 'new') OS.connOpenDialog(null, {});
          else if (act === 'new-group') addGroup('');
          else if (act === 'refresh') { OS.toast('已刷新', '连接目录已更新', 'info'); }
        });
      });
    },
    render: function (body) {
      body.innerHTML = '<div class="conn-search-wrap">' + OS.icon('search', 'ico-sm') + '<input id="conn-search" placeholder="搜索连接 / IP / 分组" value="' + escHtml(CS.q || '') + '" autocomplete="off" spellcheck="false"></div>' +
        '<div class="conn-panel-tree" id="conn-tree-host">' + treeHtml() + '</div>';
      var search = body.querySelector('#conn-search');
      if (search) {
        search.addEventListener('input', function () { CS.q = search.value; refreshConnTree(); });
        search.addEventListener('keydown', function (e) { if (e.key === 'Escape') { search.value = ''; CS.q = ''; refreshConnTree(); } });
      }
      bindTree(body);
    }
  };

  // ===== 一级标签页：连接工作区（左远端文件树 + 右多终端） =====
  function findNode(root, path) {
    var p = String(path || '');
    var rootName = root.name;
    if (p === rootName) return root;
    if (p.indexOf(rootName + '/') === 0) p = p.slice(rootName.length + 1);
    else if (p.charAt(0) === '/') {
      if (rootName.charAt(0) === '/' && p.indexOf(rootName + '/') !== 0) return null;
      p = p.replace(/^\//, '');
    }
    var parts = p.split('/').filter(Boolean);
    var cur = root;
    for (var i = 0; i < parts.length; i++) {
      if (!cur || cur.type !== 'dir') return null;
      cur = cur.children.filter(function (x) { return x.name === parts[i]; })[0] || null;
    }
    return cur || null;
  }
  function relativePath(root, p) {
    p = String(p || '');
    if (p === root.name) return '';
    if (p.indexOf(root.name + '/') === 0) return p.slice(root.name.length + 1);
    return p.replace(/^\//, '');
  }
  function parentDirPath(root, p) {
    p = String(p || '');
    if (p.indexOf(root.name + '/') === 0) return p.slice(0, p.lastIndexOf('/'));
    return root.name;
  }
  function fsTreeHtml(root, r, depth) {
    var q = '';
    var node = fsTreeHtml.node;
    return '';
  }
  function renderFsNode(node, path, r, depth) {
    var isDir = node.type === 'dir';
    var collapsed = isDir && !!r.collapsedFs[path];
    var sel = r.selectedFs === path;
    var open = isDir && !collapsed;
    var html = '<div class="conn-fs-row' + (sel ? ' is-selected' : '') + '" data-fs-path="' + escHtml(path) + '" data-fs-type="' + node.type + '" role="treeitem" aria-expanded="' + (isDir ? open : 'false') + '" style="padding-left:' + (2 + depth * 12) + 'px">' +
      '<span class="conn-fs-arrow' + (isDir ? (open ? ' is-open' : '') : ' is-leaf') + '"' + (isDir ? ' data-fs-arrow="1"' : '') + '>' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
      '<span class="conn-fs-ico">' + (isDir ? OS.folderIcon('normal') : OS.fileIcon(node.name)) + '</span>' +
      '<span class="conn-fs-name">' + escHtml(node.name) + '</span>' +
      '<span class="conn-fs-perm">' + escHtml(node.perm || '') + '</span></div>';
    if (isDir && !collapsed && node.children) {
      html += node.children.map(function (ch) { return renderFsNode(ch, path + '/' + ch.name, r, depth + 1); }).join('');
    }
    return html;
  }
  function fsTreeHtmlOf(root, r) {
    return renderFsNode(root, root.name, r, 0);
  }
  function addFsEntry(root, r, parentPath, name, type) {
    var dir = findNode(root, parentPath);
    if (!dir || dir.type !== 'dir') dir = root;
    dir.children.push({ name: name, type: type, children: type === 'dir' ? [] : null, perm: type === 'dir' ? '755' : '644', owner: dir.owner || 'root', group: dir.group || 'root', size: type === 'file' ? '0 B' : undefined });
    r.collapsedFs[parentPath] = false;
    OS.toast(type === 'dir' ? '已新建文件夹' : '已新建文件', name, 'success');
    OS.render();
  }
  function fsCtxMenu(x, y, path, conn, r) {
    var root = r.fs;
    var node = findNode(root, path);
    if (!node) return;
    r.selectedFs = path;
    var isDir = node.type === 'dir';
    OS.showMenu(x, y, [
      { title: node.name },
      (isDir ? { label: '新建文件', icon: 'file-plus', run: function () { OS.showInputDialog('新建文件', '', function (v) { addFsEntry(root, r, path, v, 'file'); }, { label: '文件名', desc: '在 ' + relativePath(root, path || root.name) + ' 下新建文件：', okLabel: '创建' }); } } : { label: '打开', icon: 'external-link', run: function () { OS.toast('打开文件', relativePath(root, path) || node.name, 'info'); } }),
      isDir ? { label: '新建文件夹', icon: 'folder-plus', run: function () { OS.showInputDialog('新建文件夹', '', function (v) { addFsEntry(root, r, path, v, 'dir'); }, { label: '文件夹名', desc: '在 ' + relativePath(root, path || root.name) + ' 下新建文件夹：', okLabel: '创建' }); } } : null,
      { sep: true },
      { label: '重命名…', icon: 'pencil', run: function () { OS.showInputDialog('重命名', node.name, function (v) { node.name = v; OS.render(); }, { label: '新名称', desc: '重命名 ' + relativePath(root, path) + '：', okLabel: '重命名' }); } },
      { label: '权限与属主…', icon: 'file-key', run: function () { openPermDialog(node, relativePath(root, path)); } },
      { label: '复制路径', icon: 'copy', run: function () { OS.copyText(path); } },
      { sep: true },
      { label: '删除', icon: 'trash', run: function () {
        OS.confirm('删除' + (isDir ? '文件夹' : '文件'), '确定删除 <b>' + escHtml(relativePath(root, path) || node.name) + '</b> 吗？' + (isDir && node.children.length ? '其中内容将一并删除。' : ''), function () {
          var parent = findNode(root, parentDirPath(root, path));
          if (parent && parent.children) parent.children = parent.children.filter(function (x) { return x.name !== node.name; });
          if (r.selectedFs === path) r.selectedFs = null;
          OS.toast('已删除', node.name, 'warn');
          OS.render();
        }, '删除', true);
      } }
    ].filter(Boolean));
  }
  function openPermDialog(node, rel) {
    var html = '<div class="dialog dialog-sm" role="dialog" aria-modal="true">' +
      '<div class="dialog-head"><h2>权限与属主</h2><button class="icon-btn" data-close="1" aria-label="关闭">' + OS.icon('close', 'ico-sm') + '</button></div>' +
      '<div class="dialog-body conn-form">' +
      '<div class="conn-form-grid">' +
      '<label class="conn-field"><span class="conn-field-label">权限（chmod）</span><input class="input" id="perm-mode" value="' + escHtml(node.perm || '644') + '"></label>' +
      '<label class="conn-field"><span class="conn-field-label">属主</span><input class="input" id="perm-owner" value="' + escHtml(node.owner || 'root') + '"></label>' +
      '</div>' +
      '<div class="conn-form-grid">' +
      '<label class="conn-field"><span class="conn-field-label">属组</span><input class="input" id="perm-group" value="' + escHtml(node.group || 'root') + '"></label>' +
      '<label class="conn-field"><span class="conn-field-label">对象</span><input class="input" value="' + escHtml(rel || node.name) + '" readonly></label>' +
      '</div>' +
      '<div class="conn-form-hint">' + OS.icon('info', 'ico-sm') + '<span>演示：权限与属主保存到当前连接文件树，不写入本地工作区。</span></div>' +
      '</div>' +
      '<div class="dialog-foot"><button class="btn btn-ghost" data-close="1">取消</button><button class="btn btn-primary" id="perm-save">保存</button></div></div>';
    var ov = OS.openOverlay('conn-perm', html);
    ov.querySelector('#perm-save').addEventListener('click', function () {
      var mode = ov.querySelector('#perm-mode').value.trim();
      if (!/^[0-7]{3,4}$/.test(mode)) { OS.toast('无法保存权限', '权限需为 3-4 位八进制，如 755', 'warn'); return; }
      node.perm = mode;
      node.owner = ov.querySelector('#perm-owner').value.trim() || 'root';
      node.group = ov.querySelector('#perm-group').value.trim() || 'root';
      OS.closeOverlays();
      OS.toast('已更新权限', node.name + ' · ' + mode + ' ' + node.owner + ':' + node.group, 'success');
      OS.render();
    });
  }

  // 终端逻辑：一个连接内多个终端会话
  function termOf(r) { return r.terminals[r.activeTerm] || r.terminals[0]; }
  function addTerminal(conn, r) {
    r.seq++;
    r.terminals.push(makeTerminal(conn, r.seq));
    r.activeTerm = r.terminals.length - 1;
    OS.render();
    OS.connFocusTerminal(conn.id);
  }
  function closeTerminal(conn, r, idx) {
    if (r.terminals.length <= 1) { OS.toast('关闭终端', '至少保留一个终端', 'warn'); return; }
    var t = r.terminals[idx];
    function go() { r.terminals.splice(idx, 1); r.activeTerm = Math.min(idx, r.terminals.length - 1); OS.render(); }
    var running = (t.blocks || []).some(function (b) { return b.running; });
    if (running) OS.confirm('关闭终端', '终端中有任务正在运行，关闭将先发送终止信号（Ctrl+C）。', function () { go(); OS.toast('已关闭终端', t.id, 'warn'); }, '发送信号并关闭', true);
    else go();
  }
  function runTermCmd(conn, r, cmd) {
    var t = termOf(r);
    var v = cmd.trim();
    if (!v) return;
    var home = connHome(conn);
    var rel = relativePath(r.fs, t.cwd || r.fs.name);
    var here = findNode(r.fs, rel ? r.fs.name + '/' + rel : r.fs.name);
    t.history = t.history || [];
    if (t.history[t.history.length - 1] !== v) t.history.push(v);
    t.histIdx = t.history.length;
    if (v === 'clear' || v === 'cls') { t.blocks = []; return; }
    if (v === 'exit') { t.blocks.push({ cmd: v, lines: ['logout'], exitCode: 0 }); OS.toast('终端已退出（演示）', conn.name + ' · ' + t.id, 'info'); return; }
    if (v === 'pwd') { t.blocks.push({ cmd: v, lines: [t.cwd || home], exitCode: 0 }); return; }
    if (v === 'cd' || v.indexOf('cd ') === 0) {
      var arg = v.slice(3).trim();
      if (!arg || arg === '~') t.cwd = home;
      else if (arg === '..') t.cwd = (t.cwd || home).split('/').slice(0, -1).join('/') || '/';
      else if (arg.charAt(0) === '/') t.cwd = arg;
      else t.cwd = ((t.cwd || home).replace(/\/$/, '') + '/' + arg);
      var targetRel = relativePath(r.fs, t.cwd);
      var target = findNode(r.fs, targetRel ? r.fs.name + '/' + targetRel : r.fs.name);
      if (!target) { t.cwd = (t.cwd || '').split('/').slice(0, -1).join('/') || home; t.blocks.push({ cmd: v, lines: ['cd: no such file or directory: ' + arg], exitCode: 1 }); }
      else { t.cwd = (targetRel ? home.replace(/\/$/, '') + '/' + targetRel : home); t.blocks.push({ cmd: v, lines: [], exitCode: 0 }); }
      return;
    }
    if (v === 'ls' || v.indexOf('ls ') === 0) {
      var dir = here && here.type === 'dir' ? here : r.fs;
      t.blocks.push({ cmd: v, lines: [dir.children.map(function (x) { return x.name + (x.type === 'dir' ? '/' : ''); }).join('  ')], exitCode: 0 });
      return;
    }
    if (v === 'cat' || v.indexOf('cat ') === 0) {
      var file = v.slice(4).trim();
      var n = file ? findNode(r.fs, (t.cwd || home).indexOf(home) === 0 ? r.fs.name + (t.cwd || home).slice(home.length) + '/' + file : file) : null;
      if (n && n.type === 'file') t.blocks.push({ cmd: v, lines: ['# ' + n.name, '（演示）文件内容：' + relativePath(r.fs, (t.cwd || home).indexOf(home) === 0 ? r.fs.name + (t.cwd || home).slice(home.length) : '') + '/' + file, 'owner=' + n.owner + ':' + n.group + ' perm=' + n.perm], exitCode: 0 });
      else t.blocks.push({ cmd: v, lines: ['cat: ' + (file || 'missing') + ': No such file or directory'], exitCode: 1 });
      return;
    }
    if (v === 'help') { t.blocks.push({ cmd: v, lines: ['演示连接终端支持：help / pwd / cd / ls / cat / clear / exit'], exitCode: 0 }); return; }
    if (/^(java|mvn|gradle|npm|git|docker|systemctl|tail|ps|df|free|uptime|uname)(\s|$)/.test(v)) {
      t.blocks.push({ cmd: v, running: false, lines: ['（演示）远端 ' + conn.host + ' 执行：' + v, '[INFO] 完成'], exitCode: 0 });
      return;
    }
    t.blocks.push({ cmd: v, lines: ['（演示输出）命令已接收：' + v], exitCode: 0 });
  }

  function fileTreeHtml(root, r) { return fsTreeHtmlOf(root, r); }
  function bindConnWork(conn, r, wrap, hostTab) {
    var resizer = wrap.querySelector('#conn-resizer');
    var fsSide = wrap.querySelector('#conn-fs-side');
    if (resizer && fsSide) {
      resizer.addEventListener('mousedown', function (e) {
        e.preventDefault();
        var bodyEl = resizer.parentNode;
        var rect = bodyEl.getBoundingClientRect();
        resizer.classList.add('is-dragging');
        document.body.style.cursor = 'col-resize';
        document.body.style.userSelect = 'none';
        function move(ev) {
          var w = Math.max(180, Math.min(rect.width - 240, ev.clientX - rect.left));
          r.fsWidth = w;
          fsSide.style.width = w + 'px';
        }
        function up() {
          resizer.classList.remove('is-dragging');
          document.body.style.cursor = '';
          document.body.style.userSelect = '';
          document.removeEventListener('mousemove', move);
          document.removeEventListener('mouseup', up);
        }
        document.addEventListener('mousemove', move);
        document.addEventListener('mouseup', up);
      });
      resizer.addEventListener('dblclick', function (e) {
        e.preventDefault();
        r.fsWidth = 280;
        fsSide.style.width = '280px';
      });
    }
    OS.$$('[data-fs-path]', wrap).forEach(function (row) {
      row.addEventListener('click', function (e) {
        e.stopPropagation();
        var p = row.dataset.fsPath;
        if (e.target.closest('[data-fs-arrow]')) {
          var n = findNode(r.fs, p);
          if (n && n.type === 'dir') { r.collapsedFs[p] = !r.collapsedFs[p]; OS.render(); }
          return;
        }
        r.selectedFs = p;
        OS.render();
      });
      row.addEventListener('dblclick', function (e) {
        e.stopPropagation();
        var p = row.dataset.fsPath;
        var node = findNode(r.fs, p);
        if (node && node.type === 'dir') { r.collapsedFs[p] = !r.collapsedFs[p]; OS.render(); }
        else if (node) {
          if (r.activeTerm >= 0) { var t = termOf(r); t.blocks.push({ cmd: 'cat ' + relativePath(r.fs, p), lines: ['（演示）远端文件：' + relativePath(r.fs, p), 'owner=' + node.owner + ':' + node.group + ' perm=' + node.perm], exitCode: 0 }); OS.render(); }
        }
      });
      row.addEventListener('contextmenu', function (e) {
        e.preventDefault(); e.stopPropagation();
        fsCtxMenu(e.clientX, e.clientY, row.dataset.fsPath, conn, r);
      });
    });
    OS.$$('[data-fs-act]', wrap).forEach(function (b) {
      b.addEventListener('click', function (e) {
        e.stopPropagation();
        var act = b.dataset.fsAct;
        if (act === 'new-file') OS.showInputDialog('新建文件', '', function (v) { addFsEntry(r.fs, r, r.fs.name, v, 'file'); }, { label: '文件名', desc: '在 ' + r.fs.name + ' 下新建文件：', okLabel: '创建' });
        else if (act === 'new-dir') OS.showInputDialog('新建文件夹', '', function (v) { addFsEntry(r.fs, r, r.fs.name, v, 'dir'); }, { label: '文件夹名', desc: '在 ' + r.fs.name + ' 下新建文件夹：', okLabel: '创建' });
        else if (act === 'collapse') {
          r.collapsedFs = {};
          (function walk(n, p) { if (n.type === 'dir') n.children.forEach(function (ch) { if (ch.type === 'dir') { r.collapsedFs[p + '/' + ch.name] = true; walk(ch, p + '/' + ch.name); } }); })(r.fs, r.fs.name);
          OS.render();
        } else if (act === 'refresh') { OS.toast('已刷新', conn.name + ' 远端文件树已更新', 'info'); OS.render(); }
      });
    });
    // terminal tabs
    OS.$$('[data-cterm-tab]', wrap).forEach(function (el) {
      el.addEventListener('click', function (e) {
        if (e.target.closest('[data-cterm-close]')) return;
        r.activeTerm = +el.dataset.ctermTab;
        OS.render();
        OS.connFocusTerminal(conn.id);
      });
      el.addEventListener('contextmenu', function (e) {
        e.preventDefault();
        OS.showMenu(e.clientX, e.clientY, [
          { label: '关闭终端', icon: 'close', run: function () { closeTerminal(conn, r, +el.dataset.ctermTab); } }
        ]);
      });
    });
    OS.$$('[data-cterm-close]', wrap).forEach(function (b) {
      b.addEventListener('click', function (e) { e.stopPropagation(); closeTerminal(conn, r, +b.dataset.ctermClose); });
    });
    OS.$$('[data-cterm-new]', wrap).forEach(function (b) {
      b.addEventListener('click', function (e) { e.stopPropagation(); addTerminal(conn, r); });
    });
    OS.$$('[data-cterm-mode]', wrap).forEach(function (b) {
      b.addEventListener('click', function (e) { e.stopPropagation(); r.viewMode = b.dataset.ctermMode; OS.render(); });
    });
    OS.$$('[data-conn-reconnect]', wrap).forEach(function (b) {
      b.addEventListener('click', function () { startConnection(conn); OS.render(); });
    });
    var inp = wrap.querySelector('#conn-term-input');
    if (inp) {
      inp.addEventListener('keydown', function (e) {
        if (e.key === 'Enter') {
          e.preventDefault();
          var v = inp.value;
          inp.value = '';
          runTermCmd(conn, r, v);
          OS.render();
          OS.connFocusTerminal(conn.id);
          return;
        }
        if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
          e.preventDefault();
          var t = termOf(r), h = t.history || [];
          if (!h.length) return;
          if (t.histIdx == null) t.histIdx = h.length;
          if (e.key === 'ArrowUp') t.histIdx = Math.max(0, t.histIdx - 1); else t.histIdx = Math.min(h.length, t.histIdx + 1);
          inp.value = t.histIdx >= h.length ? '' : h[t.histIdx];
        }
        if (e.ctrlKey && e.key.toLowerCase() === 'l') { e.preventDefault(); termOf(r).blocks = []; OS.render(); OS.connFocusTerminal(conn.id); }
      });
      setTimeout(function () { inp.focus(); }, 0);
      wrap.querySelectorAll('[data-conn-term-body]').forEach(function (bodyEl) {
        bodyEl.addEventListener('mousedown', function (e) {
          if (e.target.closest('input')) return;
          var i = bodyEl.querySelector('#conn-term-input');
          if (i) setTimeout(function () { i.focus(); }, 0);
        });
      });
    }
  }
  function promptLineHtml(conn, t) {
    return '<span class="conn-term-prompt">' + escHtml(connUser(conn) + '@' + conn.host + ':' + (t.cwd || connHome(conn)) + ' $') + ' </span>' +
      '<input id="conn-term-input" class="conn-term-input-current conn-term-inline-input" autocomplete="off" spellcheck="false" placeholder="输入命令，Enter 执行；↑↓ 历史" aria-label="终端输入">';
  }
  function termPaneHtml(conn, r, t) {
    var blocks = (t.blocks || []).map(function (b) {
      if (b.sys) return '<div class="conn-term-sys">' + b.lines.map(function (l) { return '<div>' + escHtml(l) + '</div>'; }).join('') + '</div>';
      return '<div class="conn-term-block"><div class="conn-term-prompt">' + escHtml(connUser(conn) + '@' + conn.host + ':' + (t.cwd || connHome(conn)) + ' $') + ' <span class="conn-term-cmd">' + escHtml(b.cmd || '') + '</span></div>' +
        (b.lines || []).map(function (l) { return '<div class="conn-term-out' + (/Error|No such|^cat:|timeout/i.test(l) ? ' terr' : '') + '">' + escHtml(l) + '</div>'; }).join('') + '</div>';
    }).join('');
    return '<div class="conn-term-pane">' +
      '<div class="conn-term-body" data-conn-term-body="1">' +
      '<div class="conn-term-lines">' + blocks + '</div>' +
      '<div class="conn-term-input-line">' + promptLineHtml(conn, t) + '</div>' +
      '</div></div>';
  }
  function blocksToHtml(t, conn) {
    return (t.blocks || []).map(function (b) {
      if (b.sys) return '<div class="conn-term-sys">' + b.lines.map(function (l) { return '<div>' + escHtml(l) + '</div>'; }).join('') + '</div>';
      return '<div class="conn-term-block"><div class="conn-term-prompt">' + escHtml(connUser(conn) + '@' + conn.host + ':' + (t.cwd || connHome(conn)) + ' $') + ' <span class="conn-term-cmd">' + escHtml(b.cmd || '') + '</span></div>' + (b.lines || []).map(function (l) { return '<div class="conn-term-out">' + escHtml(l) + '</div>'; }).join('') + '</div>';
    }).join('');
  }

  OS.views.connection = {
    render: function (host, tab) {
      var conn = connById(tab.payload && tab.payload.connId);
      var wrap = document.createElement('div');
      wrap.className = 'view conn-workspace';
      wrap.dataset.view = 'connection';
      wrap.setAttribute('data-active', '');
      if (!conn) {
        wrap.innerHTML = '<div class="conn-welcome">' + OS.icon('connections', 'ico') + '<strong>连接不存在</strong><p>该连接可能已被删除。</p></div>';
        host.appendChild(wrap);
        return;
      }
      var r = getRuntime(conn);
      var st = r.connectState || 'connecting';
      if (tab.label !== connTabLabel(conn)) tab.label = connTabLabel(conn);
      var home = connHome(conn);
      var title = connTabLabel(conn);
      var body = '';
      if (st === 'connecting') {
        body = '<div class="conn-state-msg"><span class="spinner"></span><span>正在连接 ' + escHtml(connUser(conn) + '@' + conn.host + ':' + connPort(conn)) + '…</span></div>';
      } else if (st === 'failed') {
        body = '<div class="conn-state-msg is-err">' + OS.icon('triangle-alert', 'ico-sm') + '<span>连接失败：' + escHtml(r.connectError || '无法连接到主机') + '</span><button class="btn btn-sm" data-conn-reconnect="1">重新连接</button></div>';
      } else if (st === 'disconnected') {
        body = '<div class="conn-state-msg"><span class="dot"></span><span>连接已断开</span><button class="btn btn-sm" data-conn-reconnect="1">重新连接</button></div>';
      } else {
        var t = termOf(r);
        var fsHtml = fileTreeHtml(r.fs, r);
        var termsHtml = r.terminals.map(function (x, i) {
          return '<div class="conn-ctab' + (i === r.activeTerm ? ' is-active' : '') + '" data-cterm-tab="' + i + '">' + OS.icon('square-terminal', 'ico-sm') + '<span>终端 ' + x.index + '</span>' +
            (r.terminals.length > 1 ? '<button class="conn-ctab-close" data-cterm-close="' + i + '" title="关闭终端" aria-label="关闭终端">' + OS.icon('close', 'ico-sm') + '</button>' : '') + '</div>';
        }).join('');
        var modeHtml = (conn.protocol === 'rdp' || conn.protocol === 'vnc') ? '<span class="conn-act-sep"></span>' +
          '<button class="btn btn-ghost btn-sm conn-mode-btn" data-cterm-mode="terminal" aria-pressed="' + (r.viewMode !== 'desktop') + '">终端</button>' +
          '<button class="btn btn-ghost btn-sm conn-mode-btn" data-cterm-mode="desktop" aria-pressed="' + (r.viewMode === 'desktop') + '">桌面</button>' : '';
        var rightHtml;
        if ((conn.protocol === 'rdp' || conn.protocol === 'vnc') && r.viewMode === 'desktop') {
          rightHtml = '<div class="conn-desktop-pane"><div class="conn-gui-screen"><div class="conn-gui-bar">' + escHtml(conn.protocol === 'rdp' ? 'Windows Server 2022 · 远程桌面' : 'VNC Desktop · 图形界面') + '</div><div class="conn-gui-taskbar"><span>开始</span><span>文件资源管理器</span><span>浏览器</span><span class="grow"></span><span>' + escHtml(connUser(conn) + '@' + conn.host) + '</span></div></div></div>';
        } else if (conn.protocol === 'tunnel') {
          rightHtml = '<div class="conn-term-pane"><div class="conn-term-body" data-conn-term-body="1"><div class="conn-tunnel-box"><div class="conn-tunnel-row"><span>本地监听</span><code>' + escHtml((conn.localHost || '127.0.0.1') + ':' + (conn.localPort || 15432)) + '</code></div><div class="conn-tunnel-row"><span>远端目标</span><code>' + escHtml((conn.remoteHost || '127.0.0.1') + ':' + (conn.remotePort || connPort(conn))) + '</code></div><div class="conn-tunnel-row"><span>状态</span><span class="conn-status is-connected"></span><span>已转发</span></div></div><div class="conn-term-lines">' + blocksToHtml(t, conn) + '</div><div class="conn-term-input-line">' + promptLineHtml(conn, t) + '</div></div></div>';
        } else {
          rightHtml = termPaneHtml(conn, r, t);
        }
        body = '<div class="conn-work-body">' +
          '<div class="conn-fs-side" id="conn-fs-side" style="width:' + (r.fsWidth || 280) + 'px">' +
          '<div class="conn-fs-toolbar"><span class="conn-fs-title">' + OS.icon('folder-closed', 'ico-sm') + '<span>远端文件</span><span class="conn-fs-host">' + escHtml(conn.host) + '</span></span><span class="grow"></span>' +
          '<button class="icon-btn" data-fs-act="new-file" title="新建文件" aria-label="新建文件">' + OS.icon('file-plus', 'ico-sm') + '</button>' +
          '<button class="icon-btn" data-fs-act="new-dir" title="新建文件夹" aria-label="新建文件夹">' + OS.icon('folder-plus', 'ico-sm') + '</button>' +
          '<button class="icon-btn" data-fs-act="collapse" title="折叠全部文件夹" aria-label="折叠全部文件夹">' + OS.icon('list-collapse', 'ico-sm') + '</button>' +
          '<button class="icon-btn" data-fs-act="refresh" title="刷新" aria-label="刷新">' + OS.icon('refresh-cw', 'ico-sm') + '</button></div>' +
          '<div class="conn-fs-tree" role="tree" aria-label="远端文件树">' + fsHtml + '</div>' +
          '<div class="conn-fs-foot">' + (r.selectedFs ? '<span>' + escHtml(relativePath(r.fs, r.selectedFs) || r.fs.name) + '</span>' + (function () { var n = findNode(r.fs, r.selectedFs); return n ? '<span class="conn-fs-foot-perm">' + escHtml(n.perm + ' ' + n.owner + ':' + n.group) + '</span>' : ''; })() : '<span>' + escHtml(home) + '</span>') + '</div>' +
          '</div>' +
          '<div class="conn-resizer" id="conn-resizer" role="separator" aria-orientation="vertical" title="拖动调整左右宽度，双击恢复均分"></div>' +
          '<div class="conn-term-side">' +
          '<div class="conn-term-tabs"><div class="conn-term-tabs-row">' + termsHtml + '</div>' +
          '<button class="icon-btn" data-cterm-new="1" title="新建终端" aria-label="新建终端">' + OS.icon('plus', 'ico-sm') + '</button>' + modeHtml + '</div>' +
          '<div class="conn-term-area">' + rightHtml + '</div>' +
          '</div>' +
          '</div>';
      }
      wrap.innerHTML = body;
      host.appendChild(wrap);
      if (st === 'connected') {
        bindConnWork(conn, r, wrap, tab);
        var termBody = wrap.querySelector('[data-conn-term-body]');
        if (termBody) termBody.scrollTop = termBody.scrollHeight;
      }
    }
  };
  function blocksToHtml(t, conn) {
    return (t.blocks || []).map(function (b) {
      if (b.sys) return '<div class="conn-term-sys">' + b.lines.map(function (l) { return '<div>' + escHtml(l) + '</div>'; }).join('') + '</div>';
      return '<div class="conn-term-block"><div class="conn-term-prompt">' + escHtml(connUser(conn) + '@' + conn.host + ':' + (t.cwd || connHome(conn)) + ' $') + ' <span class="conn-term-cmd">' + escHtml(b.cmd || '') + '</span></div>' + (b.lines || []).map(function (l) { return '<div class="conn-term-out">' + escHtml(l) + '</div>'; }).join('') + '</div>';
    }).join('');
  }
  // 提供给核心的标签关闭保护（连接工作区内终端有阻塞任务时确认）
  OS.connRequestCloseTab = function (connId, onDone) {
    var r = OS.connRuntime[connId];
    if (r && r.terminals.some(function (t) { return (t.blocks || []).some(function (b) { return b.running; }); })) {
      OS.confirm('关闭连接标签页', '连接 <b>' + escHtml(connTabLabel(connById(connId) || { protocol: 'ssh', host: connId })) + '</b> 中有终端任务正在运行，关闭将先发送终止信号（Ctrl+C）。', function () { delete OS.connRuntime[connId]; onDone(); }, '发送信号并关闭', true);
      return;
    }
    onDone();
  };


  // ===== 中间内容区：连接分组页面（kind connections） =====
  OS.views.connections = {
    render: function (host, tab) {
      var wrap = document.createElement('div');
      wrap.className = 'view conn-manager';
      wrap.dataset.view = 'connections';
      wrap.setAttribute('data-active', '');
      wrap.style.cssText = 'display:flex;flex-direction:column;flex:1;min-height:0;min-width:0';
      wrap.innerHTML = '<div class="conn-manager-head"><span class="conn-manager-title">' + OS.icon('connections', 'ico-sm') + '<span>连接分组</span></span>' +
        '<span class="conn-manager-sub">双击连接打开一级标签页；右键编辑权限与认证</span><span class="grow"></span>' +
        '<button class="btn btn-sm" data-cm-act="new"><span>' + OS.icon('plus', 'ico-sm') + '</span>新建连接</button>' +
        '<button class="btn btn-sm" data-cm-act="group"><span>' + OS.icon('folder-plus', 'ico-sm') + '</span>新建分组</button>' +
        '</div>' +
        '<div class="conn-manager-main"><div class="conn-manager-side"><div class="conn-search-wrap">' + OS.icon('search', 'ico-sm') + '<input id="conn-view-search" placeholder="搜索连接 / IP / 分组" value="' + escHtml(CS.q || '') + '" autocomplete="off" spellcheck="false"></div><div class="conn-panel-tree" id="conn-view-tree">' + treeHtml() + '</div></div>' +
        '<div class="conn-manager-content"><div class="conn-welcome">' + OS.icon('connections', 'ico') + '<strong>选择连接</strong><p>双击左侧连接打开一级标签页，在标签页内操作远端文件并创建多个终端。</p></div></div></div>';
      host.appendChild(wrap);
      function refresh() { var h = wrap.querySelector('#conn-view-tree'); if (h) { h.innerHTML = treeHtml(); bindTree(h); } }
      var search = wrap.querySelector('#conn-view-search');
      if (search) {
        search.addEventListener('input', function () { CS.q = search.value; refresh(); });
        search.addEventListener('keydown', function (e) { if (e.key === 'Escape') { search.value = ''; CS.q = ''; refresh(); } });
      }
      OS.$$('[data-cm-act]', wrap).forEach(function (b) {
        b.addEventListener('click', function (e) { e.stopPropagation(); if (b.dataset.cmAct === 'new') OS.connOpenDialog(null, {}); else addGroup(''); });
      });
      bindTree(wrap);
    }
  };

  OS.connQuickConnect = null;
  OS.connTreeHtml = treeHtml;
})();
