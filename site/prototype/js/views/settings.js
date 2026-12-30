// 设置视图：IDEA 风格两栏（左侧分类导航 + 右侧设置分组），改动即时生效（演示）
(function () {
  var OS = window.OS;
  OS.settingsCat = 'appearance';
  OS.settingsSub = OS.settingsSub || {};

  var cats = [
    { id: 'appearance', label: '外观与行为', icon: 'palette', subs: [
      { id: 'theme', label: '主题与强调色' },
      { id: 'ui', label: '界面与字体' },
      { id: 'explorer', label: '资源管理器' }
    ] },
    { id: 'editor', label: '编辑器', icon: 'square-pen', subs: [
      { id: 'font', label: '字体与排版' },
      { id: 'behavior', label: '编辑行为' },
      { id: 'filetypes', label: '按文件类型覆盖' }
    ] },
    { id: 'lsp', label: '语言与环境', icon: 'code', subs: [
      { id: 'servers', label: '语言服务器' },
      { id: 'jdk', label: 'JDK 与运行时' },
      { id: 'tools', label: '外部工具' },
      { id: 'builtin', label: '内置能力范围' }
    ] },
    { id: 'terminal', label: '终端与连接', icon: 'square-terminal', subs: [
      { id: 'shell', label: '终端' },
      { id: 'connections', label: '连接' }
    ] },
    { id: 'knowledge', label: '知识库', icon: 'book-open', subs: [] },
    { id: 'updates', label: '更新与最近项目', icon: 'download', subs: [
      { id: 'update', label: '版本更新' },
      { id: 'recent', label: '最近项目' }
    ] },
    { id: 'shortcuts', label: '快捷键', icon: 'keyboard', subs: [] }
  ];

  // 设置模型：默认值 + 会话内持久化；演示原型写入内存，真实实现落盘 data/config/settings.toml
  OS.settingsState = OS.settingsState || {
    theme: 'light', uiFontSize: 13, codeFontSize: 13, codeLineHeight: 1.55,
    explorerRowH: 24, explorerIndent: 12, uiFont: 'Noto Sans SC（默认，苹方风格）',
    codeFont: 'JetBrains Mono', wrap: true, indent: '空格: 4', formatOnSave: false,
    autoSave: false, trimTrailing: false, finalNewline: true, bracketColor: true,
    lspAutoStart: true, lspAutoDetect: true, lspTooltipDelay: 300, lspLogLevel: 'info',
    termShell: 'powershell', termFontSize: 13, termTrim: true, termScrollback: 5000,
    termCursorStyle: 'bar', termBlink: true, connTimeout: 10,
    kbBackup: false, kbIndexMode: '增量', kbAttachPreview: true,
    updateChannel: 'stable', updateAutoCheck: false,
    /* 运行时环境快照（探测结果） */ runtime: {
      jdk: { path: 'C:\\Program Files\\Java\\jdk-17.0.12', version: '17.0.12', source: 'JAVA_HOME', ok: true },
      jre: { path: 'C:\\Program Files\\Java\\jre-17', version: '17.0.12', ok: true },
      node: { path: 'C:\\Program Files\\nodejs\\node.exe', version: '20.11.1', source: 'PATH', ok: true },
      npm: { path: 'C:\\Program Files\\nodejs\\npm.cmd', version: '10.2.4', ok: true },
      python: { path: '', version: '', ok: false, source: '' },
      git: { path: 'C:\\Program Files\\Git\\cmd\\git.exe', version: '2.43.0', source: 'PATH', ok: true },
      maven: { path: 'C:\\Program Files\\Apache\\maven-3.9.6\\bin\\mvn.cmd', version: '3.9.6', ok: true },
      gradle: { path: '', version: '', ok: false, source: '' }
    },
    /* 语言服务器覆盖路径（留空 = 自动探测） */
    lspPaths: { java: '', typescript: '', xml: '', yaml: '' },
    lspDisabled: {}
  };
  OS.settingsState.theme = OS.state.theme || 'light';

  var tokens = {
    indent: { '空格: 2': 2, '空格: 4': 4, 'Tab': 4 }
  };
  function ss() { return OS.settingsState; }
  function esc(s) { return OS.esc(s == null ? '' : s); }
  function row(label, desc, ctrl) {
    return '<div class="set-row"><div class="set-label"><div class="l">' + esc(label) + '</div>' + (desc ? '<div class="d">' + desc + '</div>' : '') + '</div><div class="set-ctrl">' + ctrl + '</div></div>';
  }
  function switchHtml(id, on, disabled) {
    return '<button class="switch" role="switch" aria-checked="' + (on ? 'true' : 'false') + '" aria-label="开关"' + (disabled ? ' disabled' : '') + ' data-switch="' + id + '"></button>';
  }
  function segHtml(items, active, dataKey) {
    return '<div class="seg"' + (dataKey ? ' data-seg="' + dataKey + '"' : '') + '>' + items.map(function (it) {
      var v = typeof it === 'object' ? it.v : it, t = typeof it === 'object' ? it.t : it;
      return '<button type="button" aria-pressed="' + (v === active) + '" data-seg-val="' + esc(v) + '">' + t + '</button>';
    }).join('') + '</div>';
  }
  function numInput(id, value, unit, min, max, step) {
    return '<span class="set-num"><input class="input" type="number" id="' + id + '" value="' + esc(value) + '" min="' + min + '" max="' + max + '" step="' + (step || 1) + '"><span class="set-unit">' + unit + '</span></span>';
  }
  function selectHtml(id, opts, cur, width) {
    return '<select class="input" id="' + id + '" style="width:' + (width || 220) + 'px">' + opts.map(function (o) {
      var v = typeof o === 'object' ? o.v : o, t = typeof o === 'object' ? o.t : o;
      return '<option value="' + esc(v) + '"' + (v === cur ? ' selected' : '') + '>' + t + '</option>';
    }).join('') + '</select>';
  }
  function chip(text, kind) {
    return '<span class="set-chip' + (kind ? ' is-' + kind : '') + '">' + esc(text) + '</span>';
  }
  function codeTag(t) { return '<code class="set-code">' + esc(t) + '</code>'; }
  function group(title, inner, note) {
    return '<div class="set-group"><div class="set-group-title">' + esc(title) + (note ? '<span class="set-group-note">' + esc(note) + '</span>' : '') + '</div>' + inner + '</div>';
  }
  function banner(kind, icon, html) {
    return '<div class="banner ' + kind + ' set-banner">' + OS.icon(icon || 'info', 'ico-sm') + '<span class="grow">' + html + '</span></div>';
  }

  // 强调色预设（界面内部强调色，默认克莱因蓝）
  OS.accentPresets = [
    { name: '克莱因蓝', color: '#002FA7' },
    { name: '系统蓝', color: '#2563EB' },
    { name: '青色', color: '#0E7490' },
    { name: '翠绿', color: '#15803D' },
    { name: '琥珀', color: '#B45309' },
    { name: '玫紫', color: '#9D174D' },
    { name: '紫罗兰', color: '#6D28D9' }
  ];
  function accentHtml(active) {
    var presetList = OS.accentPresets.map(function (p) {
      return '<button type="button" class="accent-swatch" style="background:' + p.color + '" data-accent="' + p.color + '" aria-pressed="' + (p.color.toLowerCase() === String(active).toLowerCase()) + '" title="' + p.name + ' · ' + p.color + '" aria-label="' + p.name + '"></button>';
    }).join('');
    return '<div class="accent-swatches">' + presetList +
      '<span class="accent-custom">自定义 <input type="color" id="accent-custom" value="' + esc(active) + '" aria-label="自定义强调色"></span></div>';
  }

  // 分类导航：一级分类 + 展开的二级子分类；当前分类的子项高亮
  var settingsSubClosed = {}; // 用户手动收起的分组；活动分类默认展开，其余展开状态保留
  function defaultSub(catId) {
    var c = cats.filter(function (x) { return x.id === catId; })[0];
    return c && c.subs && c.subs.length ? c.subs[0].id : '';
  }
  function currentSub() {
    var c = OS.settingsCat;
    var cur = OS.settingsSub[c];
    var cobj = cats.filter(function (x) { return x.id === c; })[0];
    if (!cobj || !cobj.subs || !cobj.subs.length) return '';
    if (!cur || !cobj.subs.some(function (s) { return s.id === cur; })) { cur = cobj.subs[0].id; OS.settingsSub[c] = cur; }
    return cur;
  }
  function navHtml() {
    var cat = OS.settingsCat;
    return '<div class="settings-nav" role="tablist" aria-label="设置分类">' + cats.map(function (c) {
      var isCur = c.id === cat;
      var sub = OS.settingsSub[c.id] || defaultSub(c.id);
      var expanded = !settingsSubClosed[c.id];
      var hasSub = c.subs && c.subs.length > 0;
      var html = '<div class="sn-cat-wrap">' +
        '<button class="sn-cat' + (isCur ? ' is-active' : '') + '" type="button" role="tab" aria-selected="' + isCur + '" data-scat="' + c.id + '">' +
          OS.icon(c.icon, 'ico-sm') + '<span class="sn-label">' + esc(c.label) + '</span>' +
          (hasSub ? '<span class="sn-chev' + (expanded ? ' is-open' : '') + '" data-scat-toggle="' + c.id + '">' + OS.icon('chevron-right', 'ico-sm') + '</span>' : '') +
        '</button>';
      if (hasSub && expanded) {
        html += '<div class="sn-subs">' + c.subs.map(function (s) {
          var sCur = isCur && s.id === sub;
          return '<button class="sn-sub' + (sCur ? ' is-active' : '') + '" type="button" data-ssub="' + s.id + '" data-sparent="' + c.id + '">' + esc(s.label) + '</button>';
        }).join('') + '</div>';
      }
      html += '</div>';
      return html;
    }).join('') + '</div>';
  }

  // ===== 各分类面板 =====
  function panelAppearance(sub) {
    var s = ss();
    if (sub === 'theme') {
      return group('主题', '' +
          row('界面主题', '亮色为默认主题，可跟随系统', segHtml([{ v: 'light', t: '亮色' }, { v: 'dark', t: '暗色' }, { v: 'system', t: '跟随系统' }], s.theme, 'theme')) +
          row('强调色', '界面选中态、主按钮与链接跟随；默认克莱因蓝', accentHtml(OS.state.accent))) +
        group('外观行为', '' +
          row('紧凑模式', '缩小侧栏与标签行高，适合小屏', switchHtml('compact', false)) +
          row('撤销/重做提示', '状态栏显示最近一次编辑操作', switchHtml('undoHint', false)) +
          row('菜单栏数据', '左侧齿轮菜单中显示最近项目与操作记录', switchHtml('menuRecent', true)));
    }
    if (sub === 'ui') {
      return group('界面字体', '' +
          row('界面字体', '作用于应用菜单、面板与对话框（不改变编辑器代码字体）', selectHtml('ui-font', [
            'Noto Sans SC（默认，苹方风格）', '苹方 / SF Pro', 'HarmonyOS Sans SC', 'MiSans', '系统默认（Segoe UI Variable）', 'Microsoft YaHei UI'
          ], s.uiFont, 260)) +
          row('界面字号', '12–15px，以 13px 为基准整体换算', numInput('ui-font-size', s.uiFontSize, 'px', 12, 15, 1))) +
        group('代码连字与字重', '' +
          row('启用连字', 'JetBrains Mono / Cascadia Code 等字体连字', switchHtml('ligatures', true)) +
          row('中等字重', '界面与代码均使用中等字重提升可读性', switchHtml('mediumWeight', false)));
    }
    if (sub === 'explorer') {
      return group('资源管理器', '' +
        row('行高', '20–36px，默认 24px', numInput('explorer-row-h', s.explorerRowH, 'px', 20, 36, 1)) +
        row('缩进', '8–28px，默认 12px', numInput('explorer-indent', s.explorerIndent, 'px', 8, 28, 1)) +
        row('自动显示隐藏文件', '显示以点开头的文件与目录', switchHtml('showHidden', false)) +
        row('双击文件夹折叠', '与 VS Code 单击折叠行为二选一', switchHtml('dblClickFolder', false)));
    }
    return '';
  }
  function panelEditor(sub) {
    var s = ss();
    if (sub === 'font') {
      return group('字体与排版', '' +
          row('编辑器字体', '候选为本机已安装的等宽字体；默认 JetBrains Mono', selectHtml('code-font', [
            'JetBrains Mono', 'Cascadia Code', 'Cascadia Mono', 'Consolas', 'Maple Mono', 'Fira Code', 'IBM Plex Mono'
          ], s.codeFont, 220)) +
          row('字号', '默认 13px', numInput('code-font-size', s.codeFontSize, 'px', 10, 24, 1)) +
          row('行高倍数', '默认 1.55', numInput('code-line-height', s.codeLineHeight, '×', 1.1, 2.2, 0.05))) +
        group('字体回退链', '' +
          row('CJK 回退', '中文与西文共用一套渲染，回退 Microsoft YaHei UI', codeTag('"JetBrains Mono", "Microsoft YaHei UI", monospace')) +
          row('字体平滑', 'LCD 子像素抗锯齿（Windows 桌面）', switchHtml('fontSmoothing', true)));
    }
    if (sub === 'behavior') {
      return group('编辑行为', '' +
          row('自动换行', '全局默认值；编辑器头部开关只作用于当前文件', switchHtml('wrap', s.wrap)) +
          row('缩进', '空格 / Tab', segHtml(['空格: 2', '空格: 4', 'Tab'], s.indent, 'indent')) +
          row('保存时格式化', '调用当前语言服务器格式化（无 LSP 时跳过）', switchHtml('formatOnSave', s.formatOnSave)) +
          row('自动保存', '停止输入 1 秒后保存当前文件', switchHtml('autoSave', s.autoSave))) +
        group('文本清理', '' +
          row('删除行尾空格', '保存时清理每行末尾空白', switchHtml('trimTrailing', s.trimTrailing)) +
          row('文件末尾换行', '确保保存时以换行结尾', switchHtml('finalNewline', s.finalNewline)) +
          row('括号对高亮', '光标位于括号上时高亮配对括号', switchHtml('bracketColor', s.bracketColor)));
    }
    if (sub === 'filetypes') {
      return group('按文件类型覆盖', '' +
          row('Java', '默认继承全局字体与缩进', '<button class="btn btn-sm" data-set-action="ft-override" data-ft="java">配置…</button>') +
          row('Markdown', '默认继承全局字体与缩进', '<button class="btn btn-sm" data-set-action="ft-override" data-ft="md">配置…</button>') +
          row('YAML', '默认继承全局字体与缩进', '<button class="btn btn-sm" data-set-action="ft-override" data-ft="yml">配置…</button>') +
          row('SQL', '默认继承全局字体与缩进', '<button class="btn btn-sm" data-set-action="ft-override" data-ft="sql">配置…</button>')) +
        group('覆盖优先级', '' +
          row('工作区覆盖', '工作区 .openstark 设置优先于用户设置', codeTag('data/workspaces/<id>/workspace.toml')) +
          row('重置全部覆盖', '恢复所有文件类型为全局设置', '<button class="btn btn-sm btn-ghost" data-set-action="ft-reset">重置</button>'));
    }
    return '';
  }
  function panelLSP(sub) {
    var s = ss();
    var rt = s.runtime;
    var servers = OS.lspServers || [];
    var runningCount = servers.filter(function (x) { return x.state === 'running'; }).length;
    var installedCount = servers.filter(function (x) { return x.state !== 'not-installed'; }).length;
    if (sub === 'servers') {
      var cards = servers.map(function (sv) {
        var st = sv.state;
        var stLabel = st === 'running' ? '运行中' : st === 'stopped' ? '已停止' : '未安装';
        var dot = st === 'running' ? 'run' : st === 'stopped' ? 'stop' : 'none';
        var custom = (sv.source === '手动配置' ? (sv.path || '') : (s.lspPaths[sv.key] || ''));
        var actions = '<button class="btn btn-sm" data-lsp-action="probe" data-lsp-id="' + sv.id + '">探测</button>';
        if (st === 'not-installed') actions += '<button class="btn btn-sm btn-primary" data-lsp-action="install" data-lsp-id="' + sv.id + '">安装引导</button>';
        else if (st === 'stopped') actions += '<button class="btn btn-sm btn-primary" data-lsp-action="start" data-lsp-id="' + sv.id + '">启动</button>';
        else actions += '<button class="btn btn-sm" data-lsp-action="stop" data-lsp-id="' + sv.id + '">停止</button>';
        return '<div class="lsp-set-card" data-lsp-card="' + sv.id + '">' +
          '<div class="lsp-set-head"><span class="set-dot ' + dot + '"></span><strong>' + esc(sv.name) + '</strong>' + chip(sv.lang) + chip(stLabel, st === 'running' ? 'ok' : st === 'stopped' ? '' : 'warn') +
            '<span class="grow"></span>' + actions + '</div>' +
          '<div class="lsp-set-detail">' +
            '<div class="lsp-set-row"><span class="lsp-set-k">可执行文件</span><code class="set-code">' + esc(custom || sv.bin || sv.name + '（未探测到路径）') + '</code></div>' +
            '<div class="lsp-set-row"><span class="lsp-set-k">来源</span><span>' + esc(custom ? '手动配置' : sv.source || '自动探测（PATH / 常见目录）') + '</span></div>' +
            '<div class="lsp-set-row"><span class="lsp-set-k">启动参数</span><code class="set-code">' + esc(sv.args || '默认') + '</code></div>' +
            (sv.detail ? '<div class="lsp-set-hint">' + OS.icon('info', 'ico-sm') + '<span>' + esc(sv.detail) + '</span></div>' : '') +
            (st === 'not-installed' ? '<div class="lsp-set-hint is-warn">' + OS.icon('triangle-alert', 'ico-sm') + '<span>未在本机环境找到该语言服务器；点击「安装引导」查看已安装命令或官方地址，不自动联网安装。</span></div>' : '') +
          '</div>' +
          '<div class="lsp-set-path"><input class="input lsp-path-input" data-lsp-path="' + sv.id + '" value="' + esc(custom) + '" placeholder="留空 = 自动探测（PATH / 常见安装目录）" autocomplete="off" spellcheck="false"><button class="btn btn-sm" data-lsp-action="pick" data-lsp-id="' + sv.id + '">' + OS.icon('folder-open', 'ico-sm') + '选择文件</button>' + (custom ? '<button class="btn btn-sm btn-ghost" data-lsp-action="clear" data-lsp-id="' + sv.id + '">恢复自动</button>' : '') + '</div>' +
          ((sv.userPath && sv.userPath.length) ? '<div class="lsp-set-userpaths">检测到的可执行文件：' + sv.userPath.map(function (p) { return '<code class="set-code">' + esc(p) + '</code>'; }).join(' ') + '</div>' : '') +
          '</div>';
      }).join('');
      return group('语言服务器', '' +
          '<div class="set-band">' + chip(installedCount + ' / ' + servers.length + ' 已装', 'ok') + chip(runningCount + ' 运行中', '') +
            '<span class="set-band-text">语言服务器由本机提供，OpenStark 只内置 LSP 客户端，不内置 JDK、Node 或任何语言服务器</span></div>' +
          cards +
          row('自动启动', '打开文件时按文件类型拉起对应语言服务器', switchHtml('lspAutoStart', s.lspAutoStart)) +
          row('自动探测', '启动时扫描 PATH、JAVA_HOME、常见安装目录与包管理器目录', switchHtml('lspAutoDetect', s.lspAutoDetect)) +
          row('悬停提示延迟', '鼠标悬停多久触发补全/文档提示', numInput('lsp-hover-delay', s.lspTooltipDelay, 'ms', 100, 2000, 50)) +
          row('日志级别', '排查语言服务器问题时调整；日志写入 data/logs/lsp.log', selectHtml('lsp-log-level', [{ v: 'error', t: 'error' }, { v: 'info', t: 'info' }, { v: 'debug', t: 'debug' }], s.lspLogLevel, 140)),
          '不安装第三方语言服务器');
    }
    if (sub === 'jdk') {
      return banner('info', 'info', 'OpenStark 不内置 JDK、JRE、Node 等运行时；只读取本机已安装的环境并做能力降级，不自动下载。') +
        group('JDK 与 JRE', '' +
          row('JDK 路径', '留空自动探测 AVA_HOME / JAVA_HOME / PATH / 常见目录', '<div class="lsp-set-path"><input class="input lsp-path-input" id="env-jdk-path" value="' + esc(s.jdkPath || '') + '" placeholder="自动探测（' + esc(rt.jdk.path || '未找到') + '）" autocomplete="off" spellcheck="false"><button class="btn btn-sm" data-set-action="pick-env" data-env="jdk">' + OS.icon('folder-open', 'ico-sm') + '选择目录</button></div>') +
          row('JDK 版本要求', 'jdtls 与项目编译使用同一 JDK；低于 17 时 Java 智能能力降级', chip(rt.jdk.version ? '检测到 ' + rt.jdk.version : '未检测到', rt.jdk.ok ? 'ok' : 'warn') + chip(rt.jdk.source || 'PATH')) +
          row('检测到的 JRE', '运行时环境（仅用于运行，不用于编译）', rt.jre.ok ? codeTag(rt.jre.path) + chip(rt.jre.version) : chip('未检测到', 'warn'))) +
        group('运行时探测', '' +
          row('Node.js', 'TypeScript / JavaScript 语言服务器依赖本机 Node', rt.node.ok ? codeTag(rt.node.path) + chip('v' + rt.node.version, 'ok') : chip('未检测到', 'warn')) +
          row('npm', 'TypeScript 语言服务器由 npm 全局安装', rt.npm.ok ? codeTag(rt.npm.path) + chip(rt.npm.version, 'ok') : chip('未检测到', 'warn')) +
          row('Git', 'Git 功能优先调用内置 git2；复杂操作回退本机 git', rt.git.ok ? codeTag(rt.git.path) + chip(rt.git.version, 'ok') : chip('未检测到', 'warn')) +
          row('Maven', '运行 Spring Boot / 构建任务时使用本机 Maven', rt.maven.ok ? codeTag(rt.maven.path) + chip(rt.maven.version, 'ok') : chip('未检测到', 'warn')) +
          row('Gradle', '未检测到时项目可使用自带 gradlew / mvnw 包装器', rt.gradle.ok ? codeTag(rt.gradle.path) + chip(rt.gradle.version, 'ok') : chip('未检测到（可用 mvnw/gradlew）', 'warn')) +
          row('Python', '可选；当前编辑器不依赖 Python 实现功能', rt.python.ok ? codeTag(rt.python.path) + chip(rt.python.version, 'ok') : chip('未检测到', ''))) +
        group('探测顺序', '' +
          row('探测来源', '按优先级从高到低查找，遇到第一个可用即采用；也可在下方自定义覆盖', codeTag('JAVA_HOME') + ' → ' + codeTag('PATH') + ' → ' + codeTag('常见安装目录') + ' → ' + codeTag('注册表')) +
          row('重新探测环境', '刷新本机运行时与工具版本（不修改 PATH）', '<button class="btn btn-sm" data-set-action="redetect-env">' + OS.icon('refresh-cw', 'ico-sm') + '重新探测</button>'));
    }
    if (sub === 'tools') {
      return group('外部工具路径', '' +
          row('Git', '留空 = 本机 PATH（当前：' + esc(rt.git.path || '未检测到') + '）', '<input class="input set-path-input" id="tool-git" value="' + esc(s.gitPath || '') + '" placeholder="自动探测">') +
          row('Maven', '留空 = 本机 PATH（当前：' + esc(rt.maven.path || '未检测到') + '）', '<input class="input set-path-input" id="tool-maven" value="' + esc(s.mavenPath || '') + '" placeholder="自动探测">') +
          row('Gradle', '留空 = 本机 PATH / 项目 gradlew', '<input class="input set-path-input" id="tool-gradle" value="' + esc(s.gradlePath || '') + '" placeholder="自动探测">') +
          row('JDK（终端）', '影响终端内构建/运行时的 java 与 javac', '<input class="input set-path-input" id="tool-jdk" value="' + esc(s.jdkPath || '') + '" placeholder="自动探测">')) +
        banner('info', 'info', '只使用本机已有工具，不随安装包分发；路径留空时回退自动探测，探测不到时仅禁用对应功能。');
    }
    if (sub === 'builtin') {
      return banner('info', 'info', '轻量级原则：编辑器核心、语法高亮、搜索、终端、Git、预览与知识库预览均在进程内完成，不依赖任何第三方插件市场或扩展包。') +
        group('内置（不依赖第三方）', '' +
          row('文本模型', 'ropey 封装在 TextBuffer trait 后，负责行索引与撤销重做', chip('内置', 'ok') + codeTag('ropey')) +
          row('语法高亮', 'tree-sitter 增量解析，视口内渲染，按语言内置语法包', chip('内置', 'ok') + codeTag('tree-sitter')) +
          row('全局搜索', '进程内调用 ripgrep 内核（grep-searcher + ignore）', chip('内置', 'ok')) +
          row('终端', 'alacritty_terminal VT 解析 + portable-pty 创建 ConPTY', chip('内置', 'ok')) +
          row('Git', 'git2（libgit2）为主，复杂交互操作回退本机 git 命令行', chip('内置', 'ok')) +
          row('Markdown / HTML / 图片预览', 'WebView2 子窗口宿主（无可降级到 gpui 原生），无内置浏览器内核包', chip('内置', 'ok'))) +
        group('按需使用本机环境（不内置）', '' +
          row('语言服务器', 'jdtls / typescript-language-server / lemminx / yaml-language-server 等由本机提供', chip('本机', 'warn')) +
          row('JDK / Node / Python', '只探测，不内置运行时，不自动下载', chip('本机', 'warn')) +
          row('扩展与插件', '不做扩展机制与插件市场，避免引入第三方包依赖', chip('不提供', '')));
    }
    return '';
  }
  function panelTerminal(sub) {
    var s = ss();
    if (sub === 'shell') {
      return group('终端', '' +
          row('默认 Shell', '本地终端启动的命令', selectHtml('term-shell', [
            { v: 'powershell', t: 'PowerShell' }, { v: 'cmd', t: '命令提示符 (cmd)' }, { v: 'gitbash', t: 'Git Bash' }, { v: 'wsl', t: 'WSL Ubuntu' }
          ], s.termShell, 200)) +
          row('字体大小', '等宽 13px', numInput('term-font-size', s.termFontSize, 'px', 10, 24, 1)) +
          row('光标样式', '条状 / 块状 / 下划线', segHtml([{ v: 'bar', t: '条状' }, { v: 'block', t: '块状' }, { v: 'underline', t: '下划线' }], s.termCursorStyle, 'term-cursor')) +
          row('复制时自动去空格', '从终端复制文本时去掉行尾填充', switchHtml('term-trim', s.termTrim)) +
          row('光标闪烁', '终端输入光标闪烁', switchHtml('term-blink', s.termBlink)) +
          row('回滚缓冲区', '保留输出行数，默认 5000', numInput('term-scrollback', s.termScrollback, '行', 100, 50000, 100))) +
        banner('info', 'info', '终端全部功能内置（PTY + VT 渲染），不依赖 Windows Terminal 或第三方终端组件。');
    }
    if (sub === 'connections') {
      return group('连接', '' +
          row('连接配置', '连接目录树、类型（SSH / RDP / Telnet / 隧道 / VNC）与认证方式保存位置（不写入工作区）', codeTag('data/connections')) +
          row('连接超时', '建立连接的最长等待时间，默认 10 秒', numInput('conn-timeout', s.connTimeout, '秒', 1, 120, 1)) +
          row('SSH 诊断日志', '排查连接问题时开启，日志写入 data/logs/ssh.log', switchHtml('sshLog', false))) +
        banner('info', 'info', '连接与终端相互独立：连接位于左侧工具栏「连接」侧栏，终端位于底部快捷入口；SSH 使用 russh，RDP / VNC 使用内置图形协议客户端。');
    }
    return '';
  }
  function panelKnowledge() {
    var s = ss();
    return group('知识库', '' +
        row('目录', '相对安装目录 data/，只写安装目录内', codeTag('data/knowledge')) +
        row('索引方式', '启动时增量更新，或手动重建索引', segHtml(['增量', '手动'], s.kbIndexMode, 'kb-index')) +
        row('自动备份', '上次备份：尚未备份', '<button class="btn btn-sm" data-set-action="kb-backup">立即备份…</button>' + switchHtml('kb-backup', s.kbBackup)) +
        row('附件预览', 'PDF / 图片 / 音视频在只读查看器中渲染', switchHtml('kb-attach-preview', s.kbAttachPreview)));
  }
  function panelUpdates(sub) {
    var s = ss();
    if (sub === 'update') {
      return group('更新', '' +
          row('更新通道', '稳定版只接受正式版本；预览版可接收测试构建', segHtml([{ v: 'stable', t: '稳定版' }, { v: 'preview', t: '预览版' }], s.updateChannel, 'update-channel')) +
          row('检查更新', '优先请求 Gitee 镜像，失败自动切 GitHub', '<button class="btn btn-sm" id="set-check">检查更新</button>') +
          '<div id="set-update-result"></div>' +
          row('启动时自动检查', '后台检查新版本，只写入通知历史，不弹浮动通知', switchHtml('update-auto', s.updateAutoCheck)));
    }
    if (sub === 'recent') {
      return group('最近项目', OS.data.recent.map(function (r) {
        return row(esc(r.name), codeTag(r.path), '<button class="btn btn-sm" data-set-action="open-recent">打开</button>');
      }).join('') + row('清除最近项目', '只清除列表记录，不删除磁盘文件', '<button class="btn btn-sm btn-ghost" data-set-action="clear-recent">清除</button>'));
    }
    return '';
  }
  function panelShortcuts() {
    var list = [['打开命令面板', 'Ctrl+Shift+P'], ['快速打开文件', 'Ctrl+P'], ['打开设置', 'Ctrl+,'], ['打开 Git 提交窗口', 'Ctrl+Shift+K'], ['切换专注模式', 'Ctrl+Shift+F'], ['展开/收起侧栏', 'Ctrl+B'], ['编辑器内查找', 'Ctrl+F'], ['关闭浮层 / 退出专注', 'Esc']];
    return group('快捷键', list.map(function (k) {
      return row(k[0], '', '<kbd class="set-kbd">' + esc(k[1]) + '</kbd>');
    }).join('')) + banner('info', 'info', '快捷键可在设置中后续自定义；当前原型展示常用默认绑定。');
  }

  function panelHtml() {
    var cat = OS.settingsCat;
    var sub = currentSub();
    if (cat === 'appearance') return panelAppearance(sub);
    if (cat === 'editor') return panelEditor(sub);
    if (cat === 'lsp') return panelLSP(sub);
    if (cat === 'terminal') return panelTerminal(sub);
    if (cat === 'knowledge') return panelKnowledge();
    if (cat === 'updates') return panelUpdates(sub);
    if (cat === 'shortcuts') return panelShortcuts();
    return '';
  }

  function applyUiFont(name) {
    var map = {
      'Noto Sans SC（默认，苹方风格）': '"Noto Sans SC", "PingFang SC", "SF Pro Text", "HarmonyOS Sans SC", "Segoe UI Variable Text", "Microsoft YaHei UI", system-ui, sans-serif',
      '苹方 / SF Pro': '"PingFang SC", "SF Pro Text", "SF Pro Display", "HarmonyOS Sans SC", "Noto Sans SC", "Segoe UI Variable Text", "Microsoft YaHei UI", system-ui, sans-serif',
      'HarmonyOS Sans SC': '"HarmonyOS Sans SC", "Source Han Sans SC", "Microsoft YaHei UI", sans-serif',
      'MiSans': '"MiSans", "Segoe UI Variable Text", "Microsoft YaHei UI", system-ui, sans-serif',
      '系统默认（Segoe UI Variable）': '"Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI", system-ui, sans-serif',
      'Microsoft YaHei UI': '"Microsoft YaHei UI", "Segoe UI", sans-serif'
    };
    document.documentElement.style.setProperty('--font-ui', map[name] || map['Noto Sans SC（默认，苹方风格）']);
  }
  function applyCodeFont(name) {
    document.documentElement.style.setProperty('--font-mono', '"' + name + '", "Cascadia Code", Consolas, monospace');
  }
  OS.applySettingsAppearance = function () {
    var s = ss();
    applyUiFont(s.uiFont);
    applyCodeFont(s.codeFont);
    document.documentElement.style.setProperty('--ui-font', s.uiFontSize + 'px');
    document.documentElement.style.setProperty('--code-font', s.codeFontSize + 'px');
  };

  // 环境探测（演示）：保留已检测项，未检测项给出明确降级说明
  OS.redetectEnv = function () {
    var rt = ss().runtime;
    var found = [];
    Object.keys(rt).forEach(function (k) { if (rt[k].ok) found.push(k); });
    OS.toast('环境探测完成', '已发现 ' + found.length + ' 项（JDK / Node / Git 等），未发现的项将自动降级对应能力', 'info', { force: true });
  };
  OS.openEnvPicker = function (envKey) {
    var html = '<div class="dialog dialog-sm set-pick-dialog" role="dialog" aria-modal="true">' +
      '<div class="dialog-head"><h2>选择' + (envKey === 'jdk' ? ' JDK' : '') + '目录</h2><button class="icon-btn" data-close="1" aria-label="关闭对话框">' + OS.icon('close', 'ico-sm') + '</button></div>' +
      '<div class="dialog-body"><p>演示原型：真实实现将打开系统目录选择框，并把路径写入 <code>data/config/settings.toml</code> 的运行时配置。</p>' +
      '<div class="set-pick-options">' +
        '<button class="set-pick-opt" data-pick-value="C:\\Program Files\\Java\\jdk-17.0.12"><strong>jdk-17.0.12</strong><span>C:\\Program Files\\Java\\jdk-17.0.12</span></button>' +
        '<button class="set-pick-opt" data-pick-value="C:\\Program Files\\Java\\jdk-21"><strong>jdk-21</strong><span>C:\\Program Files\\Java\\jdk-21</span></button>' +
      '</div></div>' +
      '<div class="dialog-foot"><button class="btn btn-ghost" data-close="1">取消</button><button class="btn btn-primary" id="set-pick-ok">使用所选目录</button></div></div>';
    var ov = OS.openOverlay('set-pick', html);
    ov.querySelectorAll('.set-pick-opt').forEach(function (b) {
      b.addEventListener('click', function () {
        ov.querySelectorAll('.set-pick-opt').forEach(function (x) { x.classList.remove('is-selected'); });
        b.classList.add('is-selected');
        ov.dataset.picked = b.dataset.pickValue;
      });
    });
    ov.querySelector('#set-pick-ok').addEventListener('click', function () {
      var val = ov.dataset.picked || 'C:\\Program Files\\Java\\jdk-17.0.12';
      ss().jdkPath = val;
      OS.closeOverlays();
      OS.render();
    });
  };

  OS.views.settings = {
    render: function (host, tab) {
      var st = OS.state;
      var s = ss();
      s.theme = st.theme === 'dark' ? 'dark' : 'light';
      var cat = OS.settingsCat;
      var sub = currentSub();
      var wrap = document.createElement('div');
      wrap.className = 'view settings-wrap';
      wrap.dataset.view = 'settings';
      wrap.setAttribute('data-active', '');
      wrap.style.cssText = 'display:flex;flex:1;min-height:0;min-width:0';

      var catObj = cats.filter(function (c) { return c.id === cat; })[0] || { label: '设置', subs: [] };
      var subObj = catObj.subs.filter(function (x) { return x.id === sub; })[0] || null;
      wrap.innerHTML = '<div class="settings-side"><div class="settings-title-row"><span class="settings-title">设置</span><span class="settings-cat-count">' + cats.length + ' 个分类</span></div>' +
        navHtml() + '</div>' +
        '<div class="settings-content" id="settings-content">' +
          '<div class="settings-head"><div class="settings-head-main"><div class="settings-head-title">' + esc(catObj.label) + '</div>' +
            '<div class="settings-head-sub">' + esc(subObj ? subObj.label : '') + '</div></div>' +
            '<span class="grow"></span><span class="settings-save-hint">改动即时生效 · 写入 data/config/settings.toml</span></div>' +
          '<div class="settings-scroll" id="settings-scroll">' + panelHtml() + '</div>' +
        '</div>';
      host.appendChild(wrap);

      // 分类 / 子分类切换
      wrap.querySelectorAll('[data-scat]').forEach(function (b) {
        b.addEventListener('click', function (e) {
          if (e.target.closest('[data-scat-toggle]')) {
            settingsSubClosed[b.dataset.scat] = !settingsSubClosed[b.dataset.scat];
            OS.render();
            return;
          }
          if (OS.settingsCat === b.dataset.scat && cats.filter(function (c) { return c.id === b.dataset.scat; })[0].subs.length) {
            settingsSubClosed[b.dataset.scat] = !settingsSubClosed[b.dataset.scat];
          } else {
            OS.settingsCat = b.dataset.scat;
            settingsSubClosed[OS.settingsCat] = false;
            OS.settingsSub[OS.settingsCat] = currentSub();
          }
          OS.render();
        });
      });
      wrap.querySelectorAll('[data-ssub]').forEach(function (b) {
        b.addEventListener('click', function (e) {
          e.stopPropagation();
          OS.settingsCat = b.dataset.sparent;
          OS.settingsSub[b.dataset.sparent] = b.dataset.ssub;
          OS.render();
        });
      });

      // 开关
      wrap.querySelectorAll('[data-switch]').forEach(function (b) {
        b.addEventListener('click', function () {
          var on = b.getAttribute('aria-checked') !== 'true';
          b.setAttribute('aria-checked', String(on));
          var k = b.dataset.switch;
          var mapKey = { 'wrap': 'wrap', 'format': 'formatOnSave', 'format-save': 'formatOnSave', 'auto-save': 'autoSave', 'trim-trailing': 'trimTrailing', 'final-newline': 'finalNewline', 'bracket-color': 'bracketColor', 'term-trim': 'termTrim', 'term-blink': 'termBlink', 'kb-backup': 'kbBackup', 'kb-attach-preview': 'kbAttachPreview', 'update-auto': 'updateAutoCheck', 'lsp-auto-start': 'lspAutoStart', 'lsp-auto-detect': 'lspAutoDetect', 'lspAutoStart': 'lspAutoStart', 'lspAutoDetect': 'lspAutoDetect' };
          if (mapKey[k]) s[mapKey[k]] = on;
          if (k === 'kb-backup' && on) OS.toast('已开启自动备份', '知识库将在每次修改后生成快照', 'success', { force: true });
          OS.renderSidebarOnly && 0;
        });
      });
      wrap.querySelectorAll('[data-seg]').forEach(function (seg) {
        seg.querySelectorAll('button').forEach(function (b) {
          b.addEventListener('click', function () {
            var key = seg.dataset.seg, val = b.dataset.segVal;
            if (key === 'theme') {
              if (val === 'system') { OS.setTheme('light'); OS.toast('跟随系统', '演示原型使用系统亮色主题', 'info', { force: true }); }
              else OS.setTheme(val);
              s.theme = val;
              OS.render();
              return;
            }
            if (key === 'indent') s.indent = val;
            else if (key === 'term-cursor') s.termCursorStyle = val;
            else if (key === 'kb-index') s.kbIndexMode = val;
            else if (key === 'update-channel') s.updateChannel = val;
            OS.render();
          });
        });
      });
      // 强调色
      wrap.querySelectorAll('[data-accent]').forEach(function (b) {
        b.addEventListener('click', function () { OS.setAccent(b.dataset.accent); });
      });
      var custom = wrap.querySelector('#accent-custom');
      if (custom) custom.addEventListener('input', function () { OS.setAccent(custom.value.toUpperCase()); });
      // 字体与数值
      var uiFont = wrap.querySelector('#ui-font');
      if (uiFont) uiFont.addEventListener('change', function () { s.uiFont = uiFont.value; applyUiFont(uiFont.value); });
      var codeFont = wrap.querySelector('#code-font');
      if (codeFont) codeFont.addEventListener('change', function () { s.codeFont = codeFont.value; applyCodeFont(codeFont.value); });
      function bindNum(id, key, after) {
        var el = wrap.querySelector('#' + id);
        if (!el) return;
        el.addEventListener('change', function () {
          var v = parseFloat(el.value);
          if (isNaN(v)) v = parseFloat(el.min) || 0;
          v = Math.max(parseFloat(el.min), Math.min(parseFloat(el.max), v));
          el.value = v;
          s[key] = v;
          if (after) after(v);
        });
      }
      bindNum('ui-font-size', 'uiFontSize', function (v) { document.documentElement.style.setProperty('--ui-font', v + 'px'); });
      bindNum('code-font-size', 'codeFontSize', function (v) { document.documentElement.style.setProperty('--code-font', v + 'px'); });
      bindNum('code-line-height', 'codeLineHeight');
      bindNum('explorer-row-h', 'explorerRowH');
      bindNum('explorer-indent', 'explorerIndent');
      bindNum('lsp-hover-delay', 'lspTooltipDelay');
      bindNum('term-font-size', 'termFontSize');
      bindNum('term-scrollback', 'termScrollback');
      bindNum('conn-timeout', 'connTimeout');
      var logLevel = wrap.querySelector('#lsp-log-level');
      if (logLevel) logLevel.addEventListener('change', function () { s.lspLogLevel = logLevel.value; });
      var termShell = wrap.querySelector('#term-shell');
      if (termShell) termShell.addEventListener('change', function () { s.termShell = termShell.value; if (OS.data.terminal) OS.data.terminal.defaultShell = termShell.value; });
      // LSP 路径：输入、选择文件、恢复自动
      wrap.querySelectorAll('[data-lsp-path]').forEach(function (inp) {
        inp.addEventListener('change', function () {
          var sv = (OS.lspServers || []).filter(function (x) { return x.id === inp.dataset.lspPath; })[0];
          if (!sv) return;
          var val = inp.value.trim();
          if (val) { sv.userPath = [val]; sv.path = val; sv.source = '手动配置'; if (sv.key) s.lspPaths[sv.key] = val; }
          else { sv.userPath = []; sv.path = sv.bin || ''; sv.source = '自动探测'; if (sv.key) s.lspPaths[sv.key] = ''; }
          OS.render();
        });
      });
      // 操作按钮
      wrap.querySelectorAll('[data-set-action]').forEach(function (b) {
        b.addEventListener('click', function () {
          var act = b.dataset.setAction;
          if (act === 'ft-override') OS.toast('按文件类型覆盖', '演示原型：可单独设置该类型的字体、字号与缩进', 'info', { force: true });
          else if (act === 'ft-reset') { OS.toast('已重置覆盖', '全部文件类型已恢复全局设置', 'success', { force: true }); }
          else if (act === 'kb-backup') { s.kbBackup = true; OS.toast('已备份知识库', 'data/knowledge 已生成快照', 'success', { force: true }); OS.render(); }
          else if (act === 'open-recent') OS.openFile('OrderService.java');
          else if (act === 'clear-recent') { OS.data.recent = []; OS.toast('已清除最近项目', '列表已清空', 'warn', { force: true }); OS.render(); }
          else if (act === 'redetect-env') OS.redetectEnv();
          else if (act === 'pick-env') OS.openEnvPicker(b.dataset.env);
        });
      });
      // 语言服务器操作
      wrap.querySelectorAll('[data-lsp-action]').forEach(function (b) {
        b.addEventListener('click', function () {
          var id = b.dataset.lspId;
          var sv = (OS.lspServers || []).filter(function (x) { return x.id === id; })[0];
          if (!sv) return;
          var act = b.dataset.lspAction;
          if (act === 'start') { sv.state = 'running'; sv.detail = ''; OS.render(); }
          else if (act === 'stop') { sv.state = 'stopped'; OS.render(); }
          else if (act === 'probe') { OS.toast('探测语言服务器', sv.name + '：' + (sv.state === 'not-installed' ? '未在本机找到可执行文件' : (sv.path || '已找到可执行文件')), sv.state === 'not-installed' ? 'warn' : 'info', { force: true }); }
          else if (act === 'install') {
            var guide = sv.install || '请在 PATH 中安装该可执行文件，或在下方填写绝对路径';
            OS.openOverlay('set-guide', '<div class="dialog dialog-sm" role="dialog" aria-modal="true"><div class="dialog-head"><h2>安装引导 · ' + esc(sv.name) + '</h2><button class="icon-btn" data-close="1" aria-label="关闭对话框">' + OS.icon('close', 'ico-sm') + '</button></div><div class="dialog-body"><p>OpenStark 不内置语言服务器，也不会自动下载；请在本机安装后重新打开文件。</p><pre class="set-guide-code">' + esc(guide) + '</pre></div><div class="dialog-foot"><button class="btn btn-primary" data-close="1">知道了</button></div></div>');
          } else if (act === 'clear') {
            sv.userPath = []; sv.path = ''; sv.source = '自动探测'; s.lspPaths[sv.key] = '';
            OS.render();
          } else if (act === 'pick') {
            // 用文件选择框（不手输地址）
            var f = document.createElement('input'); f.type = 'file'; f.accept = '*';
            f.addEventListener('change', function () {
              if (f.files && f.files[0]) { sv.userPath = [f.files[0].name]; sv.path = f.files[0].name; sv.source = '手动配置'; s.lspPaths[sv.key] = f.files[0].name; OS.render(); }
            });
            f.click();
          }
        });
      });
      // 更新检查
      var check = wrap.querySelector('#set-check');
      if (check) check.addEventListener('click', function () {
        check.disabled = true;
        check.innerHTML = '<span class="spinner"></span>检查中…';
        setTimeout(function () {
          check.disabled = false;
          check.textContent = '检查更新';
          var res = wrap.querySelector('#set-update-result');
          if (res) res.innerHTML = '<div class="set-result-card"><div class="set-result-main">' + OS.icon('download', 'ico-sm') + '<span>发现新版本 0.1.0</span></div><div class="set-result-sub">当前版本 0.0.13 · 稳定版通道</div><div class="set-result-actions"><button class="btn btn-sm" data-set-action="release-page">打开发布页</button><button class="btn btn-sm btn-primary" data-set-action="start-update">下载安装包</button></div></div>';
          if (OS.notifyUpdateAvailable) OS.notifyUpdateAvailable();
        }, 900);
      });
      wrap.querySelectorAll('[data-set-action="release-page"]').forEach(function (b) {
        b.addEventListener('click', function () { OS.openBrowserTab ? OS.openBrowserTab('https://liuzz.github.io/OpenStark/') : OS.toast('打开发布页', '演示', 'info', { force: true }); });
      });
      wrap.querySelectorAll('[data-set-action="start-update"]').forEach(function (b) {
        b.addEventListener('click', function () { var n = OS.state.notifications.filter(function (x) { return x.type === 'update'; })[0]; if (n) OS.startUpdateDownload(n); OS.toast('开始下载', '进度显示在通知中心', 'info', { force: true }); });
      });
    }
  };

  OS.showSettingsCat = function (cat, sub) {
    if (cat) OS.settingsCat = cat;
    if (sub) OS.settingsSub[cat] = sub;
    var cur = OS.currentTab && OS.currentTab();
    if (!cur || cur.kind !== 'settings') {
      if (OS.setStateScreen) OS.setStateScreen('settings');
      else OS.render();
      return;
    }
    OS.render();
  };
})();
