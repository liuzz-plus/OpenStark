// 数据库管理：左侧工具栏独立侧栏「数据库」+ 一级标签页数据库工作区
// 支持类型：MySQL / Oracle / PostgreSQL / Doris / SQLite / DuckDB（SQL 类）、Redis / ETCD（KV 类）、S3（对象存储）、Kafka / RocketMQ / RabbitMQ（消息队列）
// - 左侧栏：多级分组、搜索、新建连接/分组、连接右键（连接、编辑、复制、移至分组、删除）
// - 双击或右键连接打开一级标签页（id db:<connId>，标签名 类型@主机，每个连接仅一个标签页）
// - SQL 类工作区：左侧数据库列表（单击选中、双击加载并查看表）；顶部操作栏提供新增数据库 / 数据同步 / 查询 / 事务 / 刷新；右侧多标签页（SQL 控制台、表数据、监控、用户管理、授权管理）
// - Redis DB/键 + 键详情；ETCD 键树 + 值编辑；S3 存储桶 + 对象详情；消息队列主题/队列 + 消息列表/详情
// - 连接配置保存在安装目录 data/databases/databases.toml（演示数据在 OS.data.db）
(function () {
  var OS = window.OS;

  var DS = OS.dbState = OS.dbState || { q: '', collapsed: {}, selected: null };
  OS.dbRuntime = OS.dbRuntime || {};

  function dbData() {
    var d = OS.data.db || (OS.data.db = {});
    if (!d.groups) d.groups = [];
    if (!d.list) d.list = [];
    return d;
  }
  function escHtml(s) { return OS.esc(s); }
  function dbConnById(id) { return dbData().list.filter(function (c) { return c.id === id; })[0] || null; }
  function dbGroupById(id) { return dbData().groups.filter(function (g) { return g.id === id; })[0] || null; }
  function nextConnId() {
    var n = 1;
    dbData().list.forEach(function (c) { var m = /^db-c(\d+)$/.exec(c.id); if (m && +m[1] >= n) n = +m[1] + 1; });
    return 'db-c' + n;
  }
  function nextGroupId() {
    var n = 1;
    dbData().groups.forEach(function (g) { var m = /^dg-c(\d+)$/.exec(g.id); if (m && +m[1] >= n) n = +m[1] + 1; });
    return 'dg-c' + n;
  }

  var DBT = {
    mysql:    { label: 'MySQL',      icon: 'db-mysql',    kind: 'sql',      port: 3306, addr: true, user: 'root',     group: '关系型与分析型' },
    oracle:   { label: 'Oracle',     icon: 'db-oracle',   kind: 'sql',      port: 1521, addr: true, user: 'system',   group: '关系型与分析型' },
    postgres: { label: 'PostgreSQL', icon: 'db-postgres', kind: 'sql',      port: 5432, addr: true, user: 'postgres', group: '关系型与分析型' },
    doris:    { label: 'Doris',      icon: 'db-doris',    kind: 'sql',      port: 9030, addr: true, user: 'root',     group: '关系型与分析型' },
    sqlite:   { label: 'SQLite',     icon: 'db-sqlite',   kind: 'sql-file', group: '关系型与分析型' },
    duckdb:   { label: 'DuckDB',     icon: 'db-duckdb',   kind: 'sql-file', group: '关系型与分析型' },
    redis:    { label: 'Redis',      icon: 'db-redis',    kind: 'kv',       port: 6379, addr: true, user: '',         group: '键值与元数据' },
    etcd:     { label: 'ETCD',       icon: 'db-etcd',     kind: 'kv',       port: 2379, user: '',                     group: '键值与元数据' },
    s3:       { label: 'S3',         icon: 'db-s3',       kind: 'object',   user: '',                                     group: '对象存储' },
    kafka:    { label: 'Kafka',      icon: 'db-kafka',    kind: 'mq',       port: 9092, user: '',                     group: '消息队列' },
    rocketmq: { label: 'RocketMQ',   icon: 'db-rocketmq', kind: 'mq',       port: 9876, user: '',                     group: '消息队列' },
    rabbitmq: { label: 'RabbitMQ',   icon: 'db-rabbitmq', kind: 'mq',       port: 5672, addr: true, user: 'guest',    group: '消息队列' }
  };
  var TYPE_GROUPS = [
    { label: '关系型与分析型', types: ['mysql', 'oracle', 'postgres', 'doris', 'sqlite', 'duckdb'] },
    { label: '键值与元数据', types: ['redis', 'etcd'] },
    { label: '对象存储', types: ['s3'] },
    { label: '消息队列', types: ['kafka', 'rocketmq', 'rabbitmq'] }
  ];
  var ADDR_TYPES = ['mysql', 'oracle', 'postgres', 'doris', 'redis', 'rabbitmq'];

  function typeMeta(type) { return DBT[type] || DBT.mysql; }
  function typeLabel(type) { return typeMeta(type).label; }
  function typeIcon(type) { return typeMeta(type).icon; }
  function kindOf(type) { return typeMeta(type).kind; }
  function isAddrType(type) { return ADDR_TYPES.indexOf(type) >= 0; }
  OS.dbTypeLabel = typeLabel;
  OS.dbTypeIcon = typeIcon;

  function baseName(p) { return String(p || '').replace(/\\/g, '/').split('/').pop() || ''; }
  function hostOnly(v) {
    var s = String(v || '').split(',')[0].trim();
    s = s.replace(/^[a-z][a-z0-9+.-]*:\/\//i, '');
    return s.split('/')[0].split(':')[0];
  }
  function endpointHost(v) {
    var s = String(v || '').split(',')[0].trim();
    s = s.replace(/^[a-z][a-z0-9+.-]*:\/\//i, '');
    return s.split('/')[0];
  }
  function dbHostish(c) {
    var t = c.type || 'mysql';
    if (t === 'sqlite' || t === 'duckdb') return baseName(c.file) || (t === 'sqlite' ? 'local.db' : 'local.duckdb');
    if (t === 'etcd') return hostOnly(c.endpoints) || 'localhost';
    if (t === 's3') return c.bucket || hostOnly(c.endpoint) || 's3';
    if (t === 'kafka') return hostOnly(c.bootstrap) || 'localhost';
    if (t === 'rocketmq') return hostOnly(c.nameserver) || 'localhost';
    return c.host || 'localhost';
  }
  function dbEndpointText(c) {
    var t = c.type || 'mysql';
    if (t === 'sqlite' || t === 'duckdb') return c.file || baseName(c.file) || '';
    if (t === 'etcd') return endpointHost(c.endpoints) || c.endpoints || '';
    if (t === 's3') return c.endpoint || c.bucket || '';
    if (t === 'kafka') return c.bootstrap || '';
    if (t === 'rocketmq') return c.nameserver || '';
    var port = c.port || typeMeta(t).port;
    return (c.host || '') + (port ? ':' + port : '');
  }
  function dbAddr(c) {
    var t = c.type || 'mysql';
    if (t === 'sqlite' || t === 'duckdb') return typeLabel(t) + ' · ' + (baseName(c.file) || '未选择文件');
    if (t === 'etcd') return typeLabel(t) + ' · ' + (endpointHost(c.endpoints) || '未填写地址');
    if (t === 's3') return typeLabel(t) + ' · ' + (c.endpoint || c.bucket || '未填写 Endpoint');
    if (t === 'kafka') return typeLabel(t) + ' · ' + (c.bootstrap || '未填写地址');
    if (t === 'rocketmq') return typeLabel(t) + ' · ' + (c.nameserver || '未填写地址');
    var port = c.port || typeMeta(t).port;
    return typeLabel(t) + ' · ' + (c.host || 'localhost') + (port ? ':' + port : '');
  }
  function dbTabLabel(c) { return (c.type || 'mysql') + '@' + dbHostish(c); }
  function dbStatus(c) {
    var r = OS.dbRuntime[c.id];
    if (!r || r.state === 'idle') return 'idle';
    if (r.state === 'connected') return 'connected';
    if (r.state === 'connecting') return 'connecting';
    if (r.state === 'failed') return 'failed';
    return 'idle';
  }
  var DB_STATUS_LABEL = { idle: '未连接', connected: '已连接', connecting: '连接中', failed: '连接失败' };
  function statusDotClass(st) {
    if (st === 'failed') return 'conn-dot err';
    if (st === 'connecting') return 'conn-dot warn';
    if (st === 'connected') return 'conn-dot';
    return 'conn-dot off';
  }
  function fmtBytes(n) {
    if (n == null) return '';
    if (n < 1024) return n + ' B';
    if (n < 1048576) return (n / 1024).toFixed(n < 10240 ? 1 : 0) + ' KB';
    if (n < 1073741824) return (n / 1048576).toFixed(1) + ' MB';
    return (n / 1073741824).toFixed(2) + ' GB';
  }
  function pad2(n) { return (n < 10 ? '0' : '') + n; }
  function nowStamp() {
    var d = new Date();
    return d.getFullYear() + '-' + pad2(d.getMonth() + 1) + '-' + pad2(d.getDate()) + ' ' + pad2(d.getHours()) + ':' + pad2(d.getMinutes()) + ':' + pad2(d.getSeconds());
  }
  function sqlifyId(v) { return String(v == null ? '' : v).replace(/'/g, "''"); }

  // ===== 运行时初始值 =====
  function defaultSqlEditor(conn, r, db) {
    var t = conn.type || 'mysql';
    var name = db || r.sqlCurrentDb || '';
    var tb = name ? (sqlDbTables(conn, name)[0] || '') : '';
    if (t === 'doris' || t === 'duckdb') {
      if (name && sqlDbTables(conn, name).indexOf('order_daily') >= 0) return "SELECT dt, order_count, gmv, refund_amount\nFROM order_daily\nORDER BY dt DESC\nLIMIT 30;";
    }
    if (tb === 'orders') return "SELECT id, order_no, status, amount, expire_at\nFROM orders\nWHERE status != 'CLOSED'\nORDER BY id LIMIT 100;";
    if (tb) return sqlForTable(conn, tb);
    return 'SELECT 1;';
  }
  function redisDbs() { return (OS.data.db && OS.data.db.redis && OS.data.db.redis.dbs) || []; }
  function etcdKeys() { return (OS.data.db && OS.data.db.etcd && OS.data.db.etcd.keys) || []; }
  function s3Buckets() { return (OS.data.db && OS.data.db.s3 && OS.data.db.s3.buckets) || []; }
  function mqStore(type) {
    var mq = (OS.data.db && OS.data.db.mq) || {};
    return mq[type] || {};
  }
  function mqTargets(type) {
    var m = mqStore(type);
    if (type === 'kafka') return m.topics || [];
    if (type === 'rocketmq') return m.topics || [];
    if (type === 'rabbitmq') return m.queues || [];
    return [];
  }
  function newSqlTab(kind, title, opts) {
    opts = opts || {};
    return {
      id: 'dbt-' + (++sqlTabSeq), kind: kind, title: title || '',
      db: opts.db || '', schema: opts.schema || '', table: opts.table || '',
      sql: opts.sql || '', result: null, dirty: !!opts.dirty, sqlHistory: [], sqlHistIdx: -1,
      sync: opts.sync || { src: '', target: '', tables: [] }, runAt: ''
    };
  }
  var sqlTabSeq = 0;
  function getRuntime(conn) {
    var r = OS.dbRuntime[conn.id];
    if (!r) {
      r = OS.dbRuntime[conn.id] = {
        state: 'idle', error: '', _timer: null, _sqlTimer: null,
        editorH: 150, sideWidth: 230,
        redisDb: (conn.dbIndex != null ? conn.dbIndex : 0), redisKey: null, redisCollapsed: {},
        etcdKey: null, etcdCollapsed: {}, etcdDraft: {},
        s3Bucket: null, s3Object: null, s3Collapsed: {},
        mqTarget: null, msgId: null, mqListPct: 55
      };
      if (kindOf(conn.type) === 'sql' || kindOf(conn.type) === 'sql-file') initSqlRuntime(conn, r);
      initRuntimeSelection(conn, r);
    }
    return r;
  }
  function sqlDbList(conn) {
    var all = (OS.data.db && OS.data.db.sqlDbs && OS.data.db.sqlDbs[conn.type]) || [];
    if (conn.type === 'sqlite' || conn.type === 'duckdb') {
      if (all.length) return all;
      return [{ name: conn.type === 'sqlite' ? (baseName(conn.file) || 'main') : 'main', tables: ['orders', 'order_items', 'payments', 'outbox'] }];
    }
    return all;
  }
  function findSqlDb(conn, name) { return sqlDbList(conn).filter(function (d) { return d.name === name; })[0] || null; }
  function sqlSchemaOf(conn, dbName) {
    var db = findSqlDb(conn, dbName);
    if (!db) return '';
    if (db.schemas && db.schemas.length) return conn.type === 'postgres' ? (conn.schema || 'public') : db.schemas[0].name;
    return '';
  }
  function tablesInDbSchema(conn, dbName, schemaName) {
    var db = findSqlDb(conn, dbName);
    if (!db) return [];
    if (db.schemas) {
      var s = db.schemas.filter(function (x) { return x.name === schemaName; })[0];
      return s ? (s.tables || []) : [];
    }
    return db.tables || [];
  }
  function sqlDbTables(conn, dbName, schemaName) {
    if (schemaName != null) return tablesInDbSchema(conn, dbName, schemaName);
    var db = findSqlDb(conn, dbName);
    if (!db) return [];
    if (db.schemas) {
      var out = [];
      db.schemas.forEach(function (s) { if (!schemaName || s.name === schemaName) out = out.concat(s.tables || []); });
      return out;
    }
    return db.tables || [];
  }
  function sqlTableRowsOf(conn, dbName, schemaName, tableName) {
    var defs = sqlTableDefs();
    var base = defs[tableName];
    if (!base) return 0;
    var n = base.rows.length;
    if (conn.type === 'oracle' && tableName === 'orders') return 4;
    if (conn.type === 'sqlite' && dbName === 'archive' && tableName === 'orders_2025') return 3;
    if (conn.type === 'postgres' && dbName === 'report_db' && tableName === 'order_daily') return 4;
    if (tableName === 'orders' && dbName && dbName.indexOf('archive') >= 0) return 3;
    return n;
  }
  function defaultDbSelection(conn) {
    var list = sqlDbList(conn);
    var def = '';
    if (conn.type === 'oracle') def = conn.schema || '';
    else if (conn.type === 'sqlite' || conn.type === 'duckdb') def = 'main';
    else def = conn.database || '';
    var found = list.filter(function (d) { return d.name === def; })[0];
    if (!found) found = list.filter(function (d) { return !d.system; })[0] || list[0] || null;
    return found ? { db: found.name, schema: found.schemas ? (conn.type === 'postgres' ? (conn.schema || 'public') : (found.schemas[0] && found.schemas[0].name) || '') : '' } : { db: '', schema: '' };
  }
  function initSqlRuntime(conn, r) {
    var sel = defaultDbSelection(conn);
    r.sqlCurrentDb = sel.db;
    r.sqlCurrentSchema = sel.schema;
    r.sqlLoaded = {}; r.sqlCollapsed = {}; r.sqlCols = {}; r.sqlSel = null;
    r.sqlTabs = [];
    r.sqlActive = null;
    r.sqlTxAuto = true; r.sqlTxActive = false;
    var tab = newSqlTab('console', 'SQL 控制台', { db: sel.db, schema: sel.schema, sql: defaultSqlEditor(conn, r, sel.db), dirty: false });
    r.sqlTabs.push(tab);
    r.sqlActive = tab.id;
  }
  function initRuntimeSelection(conn, r) {
    var t = conn.type || 'mysql';
    if (t === 'redis') {
      var dbs = redisDbs();
      if (dbs.length && !dbs.some(function (d) { return d.index === r.redisDb; })) r.redisDb = dbs[0].index;
    } else if (t === 'etcd') {
      var keys = etcdKeys();
      if (keys.length) r.etcdKey = keys[0].key;
    } else if (t === 's3') {
      var bs = s3Buckets();
      if (bs.length) r.s3Bucket = bs[0].name;
    } else if (kindOf(t) === 'mq') {
      var targets = mqTargets(t);
      if (targets.length) {
        r.mqTarget = targets[0].name;
        var msgs = targets[0].messages || [];
        if (msgs.length) r.msgId = msgs[0].id;
      }
    }
  }
  function startDbConnection(conn) {
    var r = getRuntime(conn);
    if (r._timer) { clearTimeout(r._timer); r._timer = null; }
    if (r._sqlTimer) { clearTimeout(r._sqlTimer); r._sqlTimer = null; }
    r.state = 'connecting';
    r.error = '';
    var offline = !!conn.offline;
    r._timer = setTimeout(function () {
      r._timer = null;
      if (offline) {
        r.state = 'failed';
        r.error = '连接超时（' + dbEndpointText(conn) + ' 无响应）';
        OS.render();
        return;
      }
      r.state = 'connected';
      if (OS.updateTabLabel) OS.updateTabLabel('db:' + conn.id, dbTabLabel(conn));
      OS.render();
    }, offline ? 900 : 600);
  }
  OS.dbReconnect = function (connId) {
    var c = dbConnById(connId);
    if (!c) return;
    startDbConnection(c);
    OS.render();
  };
  OS.dbOpenTab = function (connId) {
    var c = dbConnById(connId);
    if (!c) return false;
    DS.selected = connId;
    var r = OS.dbRuntime[connId];
    if (!r || r.state === 'failed' || r.state === 'idle') startDbConnection(c);
    OS.openTab({ id: 'db:' + connId, label: dbTabLabel(c), kind: 'db', payload: { connId: connId, proto: c.type || 'mysql' } }, { preview: false });
    return true;
  };
  OS.dbAddr = dbAddr;
  OS.dbTabLabel = dbTabLabel;
  OS.dbStatus = dbStatus;

  // ===== 数据库连接弹层（按 12 种类型显示参数区） =====
  function dbDefaults(protocol) {
    var base = { type: protocol, timeout: 10, note: '', hasPassword: false, hasSecret: false };
    switch (protocol) {
      case 'mysql': return Object.assign(base, { port: 3306, user: 'root', database: '', charset: 'utf8mb4', ssl: 'prefer', timeout: 10 });
      case 'doris': return Object.assign(base, { port: 9030, user: 'root', database: '', charset: 'utf8mb4', timeout: 10 });
      case 'postgres': return Object.assign(base, { port: 5432, user: 'postgres', database: '', schema: 'public', ssl: 'prefer', timeout: 10 });
      case 'oracle': return Object.assign(base, { port: 1521, user: 'system', connectType: 'service', serviceName: '', sid: '', schema: '', role: 'normal', timeout: 10 });
      case 'sqlite': return Object.assign(base, { file: '', readonly: false, timeout: 10 });
      case 'duckdb': return Object.assign(base, { file: '', readonly: false, timeout: 10 });
      case 'redis': return Object.assign(base, { port: 6379, auth: 'password', user: '', dbIndex: 0, tls: false, timeout: 5 });
      case 'etcd': return Object.assign(base, { endpoints: '', auth: 'none', user: '', tls: false, timeout: 5 });
      case 's3': return Object.assign(base, { endpoint: '', region: '', bucket: '', accessKey: '', pathStyle: false, timeout: 10 });
      case 'kafka': return Object.assign(base, { bootstrap: '', security: 'PLAINTEXT', saslMechanism: 'PLAIN', user: '', timeout: 10 });
      case 'rocketmq': return Object.assign(base, { nameserver: '', accessKey: '', timeout: 10 });
      case 'rabbitmq': return Object.assign(base, { port: 5672, vhost: '/', user: 'guest', timeout: 10 });
    }
    return base;
  }
  function dbGroupPath(g) {
    var parts = [], cur = g, guard = 0;
    while (cur && guard++ < 20) { parts.unshift(cur.name); cur = cur.parentId ? dbGroupById(cur.parentId) : null; }
    return parts.join(' / ');
  }
  function dbGroupOpts(selected, allowNone) {
    var opts = allowNone ? '<option value=""' + (!selected ? ' selected' : '') + '>未分组</option>' : '';
    return opts + dbData().groups.map(function (g) {
      return '<option value="' + escHtml(g.id) + '"' + (selected === g.id ? ' selected' : '') + '>' + escHtml(dbGroupPath(g)) + '</option>';
    }).join('');
  }
  function fld(label, control, wrapId, hint) {
    return '<label class="conn-field"' + (wrapId ? ' id="' + wrapId + '"' : '') + '><span class="conn-field-label">' + label + '</span>' + control + (hint ? '<span class="conn-field-hint">' + hint + '</span>' : '') + '</label>';
  }
  function sec(title, inner) {
    return '<div class="conn-section"><div class="conn-section-title">' + escHtml(title) + '</div><div class="conn-section-body">' + inner + '</div></div>';
  }
  function selectHtml(id, opts, cur) {
    return '<select class="input" id="' + id + '">' + opts.map(function (o) {
      return '<option value="' + escHtml(o[0]) + '"' + (cur === o[0] ? ' selected' : '') + '>' + escHtml(o[1]) + '</option>';
    }).join('') + '</select>';
  }
  OS.dbOpenDialog = function (connId, opts) {
    opts = opts || {};
    var existing = connId ? dbConnById(connId) : null;
    var proto = (existing && existing.type) || 'mysql';
    var c = existing ? Object.assign(dbDefaults(proto), JSON.parse(JSON.stringify(existing)))
      : Object.assign({ id: nextConnId(), groupId: opts.groupId != null ? opts.groupId : '', name: '' }, dbDefaults(proto));
    function vv(key, def) { return c[key] != null && c[key] !== '' ? c[key] : (def != null ? def : ''); }
    var typeOpts = TYPE_GROUPS.map(function (g) {
      return '<optgroup label="' + g.label + '">' + g.types.map(function (t) {
        return '<option value="' + t + '"' + (proto === t ? ' selected' : '') + '>' + typeLabel(t) + '</option>';
      }).join('') + '</optgroup>';
    }).join('');
    var encOpts = [['utf8mb4', 'utf8mb4'], ['utf8', 'utf8'], ['gbk', 'gbk'], ['latin1', 'latin1']];
    var sslOpts = [['disable', '禁用'], ['prefer', '优先'], ['require', '必须']];
    var portVal = c.port || typeMeta(proto).port || 3306;
    var userVal = c.user != null ? c.user : (dbDefaults(proto).user || '');
    var passPh = c.hasPassword ? '已保存，留空保持不变' : '密码';
    var fileVal = c.file || '';

    // 共享：主机 / 端口 / 用户名 / 密码（6 种网络类数据库）
    var addrSec = '<div data-db-type="mysql oracle postgres doris redis rabbitmq">' +
      sec('连接地址', '<div class="conn-form-grid db-form-grid-addr">' +
        fld('主机 / IP', '<input class="input" id="df-host" value="' + escHtml(c.host || '') + '" placeholder="10.0.1.31 或 host.example.com" autocomplete="off" spellcheck="false">', 'df-host-field') +
        fld('端口', '<input class="input" id="df-port" type="number" min="1" max="65535" value="' + escHtml(portVal) + '">', 'df-port-field') +
        fld('用户名', '<input class="input" id="df-user" value="' + escHtml(userVal) + '" placeholder="root / postgres / system" autocomplete="off" spellcheck="false">', 'df-user-field') +
        fld('密码', '<input class="input" id="df-pass" type="password" placeholder="' + escHtml(passPh) + '" autocomplete="new-password">', 'df-pass-field') +
      '</div>') +
      '</div>';

    var mysqlSec = '<div data-db-type="mysql">' +
      sec('MySQL 选项', '<div class="conn-form-grid conn-form-grid-3">' +
        fld('数据库', '<input class="input" id="df-database" value="' + escHtml(c.database || '') + '" placeholder="order_db" autocomplete="off" spellcheck="false">') +
        fld('字符集', selectHtml('df-charset', encOpts, vv('charset', 'utf8mb4'))) +
        fld('SSL 模式', selectHtml('df-ssl', sslOpts, vv('ssl', 'prefer'))) +
      '</div>') +
      '</div>';
    var dorisSec = '<div data-db-type="doris">' +
      sec('Doris 选项', '<div class="conn-form-grid conn-form-grid-2">' +
        fld('数据库', '<input class="input" id="df-doris-database" value="' + escHtml(c.database || '') + '" placeholder="dw" autocomplete="off" spellcheck="false">') +
        fld('字符集', selectHtml('df-doris-charset', encOpts, vv('charset', 'utf8mb4'))) +
      '</div>') +
      '</div>';
    var pgSec = '<div data-db-type="postgres">' +
      sec('PostgreSQL 选项', '<div class="conn-form-grid conn-form-grid-3">' +
        fld('数据库', '<input class="input" id="df-pg-database" value="' + escHtml(c.database || '') + '" placeholder="order_db" autocomplete="off" spellcheck="false">') +
        fld('Schema', '<input class="input" id="df-pg-schema" value="' + escHtml(vv('schema', 'public')) + '" placeholder="public" autocomplete="off" spellcheck="false">') +
        fld('SSL 模式', selectHtml('df-pg-ssl', sslOpts, vv('ssl', 'prefer'))) +
      '</div>') +
      '</div>';
    var oracleSec = '<div data-db-type="oracle">' +
      sec('Oracle 选项', '<div class="conn-form-grid conn-form-grid-3">' +
        fld('连接方式', selectHtml('df-oracle-conn', [['service', '服务名'], ['sid', 'SID']], vv('connectType', 'service'))) +
        fld('服务名', '<input class="input" id="df-service" value="' + escHtml(c.serviceName || '') + '" placeholder="ORCL" autocomplete="off" spellcheck="false">', 'df-service-field') +
        fld('SID', '<input class="input" id="df-sid" value="' + escHtml(c.sid || '') + '" placeholder="ORCL" autocomplete="off" spellcheck="false">', 'df-sid-field') +
      '</div><div class="conn-form-grid conn-form-grid-2">' +
        fld('模式（Schema）', '<input class="input" id="df-oracle-schema" value="' + escHtml(c.schema || '') + '" placeholder="ORDER，留空使用用户名" autocomplete="off" spellcheck="false">') +
        fld('角色', selectHtml('df-oracle-role', [['normal', 'Normal'], ['sysdba', 'SYSDBA'], ['sysoper', 'SYSOPER']], vv('role', 'normal'))) +
      '</div>') +
      '</div>';
    var fileSec = '<div data-db-type="sqlite duckdb">' +
      sec('数据库文件', '<div class="conn-field" id="df-file-field"><span class="conn-field-label">文件</span>' +
        '<div class="conn-file-pick"><input class="input" id="df-file" value="' + escHtml(fileVal) + '" placeholder="选择 SQLite / DuckDB 数据库文件" readonly>' +
        '<button type="button" class="btn btn-sm" id="df-file-pick">' + OS.icon('folder-open', 'ico-sm') + '选择</button></div>' +
        '<input type="file" id="df-file-native" class="conn-file-native" accept=".db,.sqlite,.sqlite3,.db3,.duckdb,application/octet-stream">' +
        '<span class="conn-field-hint" id="df-file-hint">' + OS.icon('info', 'ico-sm') + ' 从本地选择数据库文件，路径保存在连接配置中</span></div>' +
        '<div class="conn-check-row"><label class="conn-check"><input type="checkbox" id="df-readonly"' + (c.readonly ? ' checked' : '') + '><span>以只读方式打开</span></label></div>') +
      '</div>';
    var redisSec = '<div data-db-type="redis">' +
      sec('Redis 选项', '<div class="conn-form-grid conn-form-grid-2">' +
        fld('认证方式', selectHtml('df-redis-auth', [['none', '无认证'], ['password', '密码'], ['username', '用户名与密码']], vv('auth', 'password'))) +
        fld('DB 索引', '<input class="input" id="df-redis-db" type="number" min="0" max="15" value="' + escHtml(c.dbIndex != null ? c.dbIndex : 0) + '">') +
      '</div><div class="conn-check-row"><label class="conn-check"><input type="checkbox" id="df-redis-tls"' + (c.tls ? ' checked' : '') + '><span>启用 TLS 加密连接</span></label></div>') +
      '</div>';
    var etcdSec = '<div data-db-type="etcd">' +
      sec('ETCD 选项', '<div class="conn-form-grid"><div class="conn-field">' +
        '<span class="conn-field-label">Endpoints</span><input class="input" id="df-etcd-endpoints" value="' + escHtml(c.endpoints || '') + '" placeholder="http://10.0.1.81:2379，多个以逗号分隔" autocomplete="off" spellcheck="false">' +
        '</div></div><div class="conn-form-grid conn-form-grid-2">' +
        fld('认证方式', selectHtml('df-etcd-auth', [['none', '无认证'], ['password', '用户名与密码']], vv('auth', 'none'))) +
        fld('用户名', '<input class="input" id="df-etcd-user" value="' + escHtml(c.user || '') + '" placeholder="root" autocomplete="off" spellcheck="false">', 'df-etcd-user-field') +
        fld('密码', '<input class="input" id="df-etcd-pass" type="password" placeholder="' + escHtml(c.hasPassword ? '已保存，留空保持不变' : '密码') + '" autocomplete="new-password">', 'df-etcd-pass-field') +
      '</div><div class="conn-check-row"><label class="conn-check"><input type="checkbox" id="df-etcd-tls"' + (c.tls ? ' checked' : '') + '><span>启用 TLS 加密连接</span></label></div>') +
      '</div>';
    var s3Sec = '<div data-db-type="s3">' +
      sec('S3 选项', '<div class="conn-form-grid conn-form-grid-2">' +
        fld('Endpoint', '<input class="input" id="df-s3-endpoint" value="' + escHtml(c.endpoint || '') + '" placeholder="https://s3.internal.example.com" autocomplete="off" spellcheck="false">') +
        fld('Region', '<input class="input" id="df-s3-region" value="' + escHtml(c.region || '') + '" placeholder="cn-north-1" autocomplete="off" spellcheck="false">') +
        fld('Bucket', '<input class="input" id="df-s3-bucket" value="' + escHtml(c.bucket || '') + '" placeholder="acme-assets" autocomplete="off" spellcheck="false">') +
        fld('Access Key', '<input class="input" id="df-s3-ak" value="' + escHtml(c.accessKey || '') + '" placeholder="Access Key ID" autocomplete="off" spellcheck="false">') +
        fld('Secret Key', '<input class="input" id="df-s3-sk" type="password" placeholder="' + escHtml(c.hasSecret ? '已保存，留空保持不变' : 'Secret Access Key') + '" autocomplete="new-password">') +
      '</div><div class="conn-check-row"><label class="conn-check"><input type="checkbox" id="df-s3-pathstyle"' + (c.pathStyle ? ' checked' : '') + '><span>使用 path-style 访问（兼容 MinIO / Ceph）</span></label></div>') +
      '</div>';
    var kafkaSec = '<div data-db-type="kafka">' +
      sec('Kafka 选项', '<div class="conn-form-grid"><div class="conn-field">' +
        '<span class="conn-field-label">Bootstrap 服务器</span><input class="input" id="df-kafka-bootstrap" value="' + escHtml(c.bootstrap || '') + '" placeholder="10.0.1.61:9092,10.0.1.62:9092" autocomplete="off" spellcheck="false">' +
        '</div></div><div class="conn-form-grid conn-form-grid-2">' +
        fld('安全协议', selectHtml('df-kafka-security', [['PLAINTEXT', 'PLAINTEXT'], ['SSL', 'SSL'], ['SASL_PLAINTEXT', 'SASL_PLAINTEXT'], ['SASL_SSL', 'SASL_SSL']], vv('security', 'PLAINTEXT'))) +
        fld('SASL 机制', selectHtml('df-kafka-mechanism', [['PLAIN', 'PLAIN'], ['SCRAM-SHA-256', 'SCRAM-SHA-256'], ['SCRAM-SHA-512', 'SCRAM-SHA-512']], vv('saslMechanism', 'PLAIN')), 'df-kafka-mechanism-field') +
        fld('用户名', '<input class="input" id="df-kafka-user" value="' + escHtml(c.user || '') + '" placeholder="SASL 用户名" autocomplete="off" spellcheck="false">', 'df-kafka-user-field') +
        fld('密码', '<input class="input" id="df-kafka-pass" type="password" placeholder="' + escHtml(c.hasPassword ? '已保存，留空保持不变' : 'SASL 密码') + '" autocomplete="new-password">', 'df-kafka-pass-field') +
      '</div>') +
      '</div>';
    var rmqSec = '<div data-db-type="rocketmq">' +
      sec('RocketMQ 选项', '<div class="conn-form-grid"><div class="conn-field">' +
        '<span class="conn-field-label">NameServer</span><input class="input" id="df-rmq-ns" value="' + escHtml(c.nameserver || '') + '" placeholder="10.0.1.51:9876" autocomplete="off" spellcheck="false">' +
        '</div></div><div class="conn-form-grid conn-form-grid-2">' +
        fld('Access Key', '<input class="input" id="df-rmq-ak" value="' + escHtml(c.accessKey || '') + '" placeholder="ACL Access Key（可选）" autocomplete="off" spellcheck="false">') +
        fld('Secret Key', '<input class="input" id="df-rmq-sk" type="password" placeholder="' + escHtml(c.hasSecret ? '已保存，留空保持不变' : 'ACL Secret Key（可选）') + '" autocomplete="new-password">') +
      '</div>') +
      '</div>';
    var rabbitSec = '<div data-db-type="rabbitmq">' +
      sec('RabbitMQ 选项', '<div class="conn-form-grid conn-form-grid-2">' +
        fld('Virtual Host', '<input class="input" id="df-rabbit-vhost" value="' + escHtml(vv('vhost', '/')) + '" placeholder="/" autocomplete="off" spellcheck="false">') +
      '</div>') +
      '</div>';

    var html = '<div class="dialog conn-dialog db-conn-dialog" role="dialog" aria-modal="true">' +
      '<div class="dialog-head"><h2>' + (existing ? '编辑连接' : '新建连接') + '</h2><button class="icon-btn" data-close="1" aria-label="关闭对话框">' + OS.icon('close', 'ico-sm') + '</button></div>' +
      '<div class="dialog-body conn-form">' +
      '<div class="conn-form-grid conn-form-grid-3">' +
        fld('名称', '<input class="input" id="df-name" value="' + escHtml(c.name) + '" placeholder="如 order-mysql" autocomplete="off" spellcheck="false">') +
        fld('分组', '<select class="input" id="df-group">' + dbGroupOpts(c.groupId, true) + '</select>') +
        fld('连接类型', '<select class="input" id="df-type">' + typeOpts + '</select>') +
      '</div>' +
      addrSec + mysqlSec + dorisSec + pgSec + oracleSec + fileSec + redisSec + etcdSec + s3Sec + kafkaSec + rmqSec + rabbitSec +
      sec('通用', '<div class="conn-form-grid conn-form-grid-2">' +
        fld('超时（秒）', '<input class="input" id="df-timeout" type="number" min="1" max="120" value="' + escHtml(c.timeout != null ? c.timeout : 10) + '">') +
        fld('备注', '<input class="input" id="df-note" value="' + escHtml(c.note || '') + '" placeholder="可选" autocomplete="off" spellcheck="false">') +
      '</div>' +
      '<div class="conn-form-hint">' + OS.icon('info', 'ico-sm') + '<span>连接配置保存在安装目录 <code>data/databases/databases.toml</code>，密码与密钥以系统凭据加密后保存，不写入工作区。</span></div>') +
      '</div>' +
      '<div class="dialog-foot conn-dialog-foot">' +
      '<button class="btn btn-sm btn-ghost" id="df-test">' + OS.icon('play', 'ico-sm') + '测试连接</button>' +
      '<span class="grow"></span>' +
      '<button class="btn btn-ghost" data-close="1">取消</button>' +
      '<button class="btn" id="df-save">保存</button>' +
      '<button class="btn btn-primary" id="df-save-open">保存并打开</button>' +
      '</div></div>';

    var ov = OS.openOverlay('db-edit', html);
    function showField(id, on) { var el = ov.querySelector('#' + id); if (el) el.style.display = on ? '' : 'none'; }
    function syncForm() {
      var p = ov.querySelector('#df-type').value;
      ov.querySelectorAll('[data-db-type]').forEach(function (el) {
        el.hidden = el.dataset.dbType.split(' ').indexOf(p) < 0;
      });
      // 共享地址字段：Redis 按认证方式显隐用户名 / 密码
      if (p === 'redis') {
        var ra = ov.querySelector('#df-redis-auth').value;
        showField('df-user-field', ra === 'username');
        showField('df-pass-field', ra !== 'none');
      } else {
        showField('df-user-field', true);
        showField('df-pass-field', true);
      }
      var isSid = ov.querySelector('#df-oracle-conn').value === 'sid';
      showField('df-service-field', !isSid);
      showField('df-sid-field', isSid);
      var etcdAuth = ov.querySelector('#df-etcd-auth').value;
      showField('df-etcd-user-field', etcdAuth === 'password');
      showField('df-etcd-pass-field', etcdAuth === 'password');
      var ks = ov.querySelector('#df-kafka-security').value;
      var sasl = ks === 'SASL_PLAINTEXT' || ks === 'SASL_SSL';
      showField('df-kafka-mechanism-field', sasl);
      showField('df-kafka-user-field', sasl);
      showField('df-kafka-pass-field', sasl);
    }
    syncForm();
    ov.querySelector('#df-oracle-conn').addEventListener('change', syncForm);
    ov.querySelector('#df-redis-auth').addEventListener('change', syncForm);
    ov.querySelector('#df-etcd-auth').addEventListener('change', syncForm);
    ov.querySelector('#df-kafka-security').addEventListener('change', syncForm);
    ov.querySelector('#df-type').addEventListener('change', function () {
      var p = ov.querySelector('#df-type').value;
      var prev = ov.dataset.lastType || proto;
      if (!existing) {
        var prevDef = dbDefaults(prev), newDef = dbDefaults(p);
        var portEl = ov.querySelector('#df-port');
        var userEl = ov.querySelector('#df-user');
        if (portEl && (!portEl.value || +portEl.value === (prevDef.port || 0))) portEl.value = newDef.port || '';
        if (userEl && (!userEl.value || userEl.value === (prevDef.user || ''))) userEl.value = newDef.user || '';
      }
      ov.dataset.lastType = p;
      syncForm();
    });
    ov.dataset.lastType = proto;

    // 文件选择
    var fileInput = ov.querySelector('#df-file');
    var fileNative = ov.querySelector('#df-file-native');
    var pickBtn = ov.querySelector('#df-file-pick');
    if (pickBtn && fileNative) {
      pickBtn.addEventListener('click', function () { fileNative.click(); });
      fileNative.addEventListener('change', function () {
        var f = fileNative.files && fileNative.files[0];
        if (f) {
          fileInput.value = f.name;
          fileInput.dataset.picked = f.name;
          var hint = ov.querySelector('#df-file-hint');
          if (hint) hint.textContent = '已选择：' + f.name + '（' + fmtBytes(f.size) + '）';
          OS.toast('已选择数据库文件', f.name, 'success');
        }
      });
    }

    function collect() {
      var p = ov.querySelector('#df-type').value;
      var name = ov.querySelector('#df-name').value.trim();
      var timeout = Math.max(1, +ov.querySelector('#df-timeout').value || 10);
      var note = ov.querySelector('#df-note').value.trim();
      if (!name) { OS.toast('无法保存连接', '请填写连接名称', 'warn'); ov.querySelector('#df-name').focus(); return null; }
      var out = { id: c.id, groupId: ov.querySelector('#df-group').value || '', name: name, type: p, timeout: timeout, note: note, hasPassword: false, hasSecret: false };
      if (isAddrType(p)) {
        var host = ov.querySelector('#df-host').value.trim();
        var port = +ov.querySelector('#df-port').value;
        if (!host) { OS.toast('无法保存连接', '请填写主机地址', 'warn'); ov.querySelector('#df-host').focus(); return null; }
        if (!(port >= 1 && port <= 65535)) { OS.toast('无法保存连接', '端口范围 1–65535', 'warn'); ov.querySelector('#df-port').focus(); return null; }
        out.host = host;
        out.port = port;
        var pw = ov.querySelector('#df-pass').value;
        if (p === 'redis') {
          var auth = ov.querySelector('#df-redis-auth').value;
          out.auth = auth;
          out.user = auth === 'username' ? ov.querySelector('#df-user').value.trim() : '';
          out.hasPassword = auth !== 'none' ? (!!pw || !!c.hasPassword) : false;
          out.dbIndex = Math.max(0, Math.min(15, +ov.querySelector('#df-redis-db').value || 0));
          out.tls = ov.querySelector('#df-redis-tls').checked;
        } else {
          out.user = ov.querySelector('#df-user').value.trim();
          out.hasPassword = !!pw || !!c.hasPassword;
        }
      }
      if (p === 'mysql') {
        out.database = ov.querySelector('#df-database').value.trim();
        out.charset = ov.querySelector('#df-charset').value;
        out.ssl = ov.querySelector('#df-ssl').value;
      } else if (p === 'doris') {
        out.database = ov.querySelector('#df-doris-database').value.trim();
        out.charset = ov.querySelector('#df-doris-charset').value;
      } else if (p === 'postgres') {
        out.database = ov.querySelector('#df-pg-database').value.trim();
        out.schema = ov.querySelector('#df-pg-schema').value.trim() || 'public';
        out.ssl = ov.querySelector('#df-pg-ssl').value;
      } else if (p === 'oracle') {
        var ct = ov.querySelector('#df-oracle-conn').value;
        out.connectType = ct;
        out.serviceName = ct === 'service' ? ov.querySelector('#df-service').value.trim() : '';
        out.sid = ct === 'sid' ? ov.querySelector('#df-sid').value.trim() : '';
        if (ct === 'service' && !out.serviceName) { OS.toast('无法保存连接', '请填写服务名', 'warn'); ov.querySelector('#df-service').focus(); return null; }
        if (ct === 'sid' && !out.sid) { OS.toast('无法保存连接', '请填写 SID', 'warn'); ov.querySelector('#df-sid').focus(); return null; }
        out.schema = ov.querySelector('#df-oracle-schema').value.trim();
        out.role = ov.querySelector('#df-oracle-role').value;
      } else if (p === 'sqlite' || p === 'duckdb') {
        out.file = (fileInput.dataset.picked || fileInput.value).trim();
        if (!out.file) { OS.toast('无法保存连接', '请选择数据库文件', 'warn'); pickBtn && pickBtn.focus(); return null; }
        out.readonly = ov.querySelector('#df-readonly').checked;
      } else if (p === 'etcd') {
        out.endpoints = ov.querySelector('#df-etcd-endpoints').value.trim();
        if (!out.endpoints) { OS.toast('无法保存连接', '请填写 Endpoints 地址', 'warn'); ov.querySelector('#df-etcd-endpoints').focus(); return null; }
        out.auth = ov.querySelector('#df-etcd-auth').value;
        out.user = out.auth === 'password' ? ov.querySelector('#df-etcd-user').value.trim() : '';
        out.hasPassword = out.auth === 'password' ? (!!ov.querySelector('#df-etcd-pass').value || !!c.hasPassword) : false;
        out.tls = ov.querySelector('#df-etcd-tls').checked;
      } else if (p === 's3') {
        out.endpoint = ov.querySelector('#df-s3-endpoint').value.trim();
        out.region = ov.querySelector('#df-s3-region').value.trim();
        out.bucket = ov.querySelector('#df-s3-bucket').value.trim();
        out.accessKey = ov.querySelector('#df-s3-ak').value.trim();
        out.hasSecret = !!ov.querySelector('#df-s3-sk').value || !!c.hasSecret;
        out.pathStyle = ov.querySelector('#df-s3-pathstyle').checked;
        if (!out.endpoint) { OS.toast('无法保存连接', '请填写 Endpoint', 'warn'); ov.querySelector('#df-s3-endpoint').focus(); return null; }
        if (!out.bucket) { OS.toast('无法保存连接', '请填写 Bucket', 'warn'); ov.querySelector('#df-s3-bucket').focus(); return null; }
      } else if (p === 'kafka') {
        out.bootstrap = ov.querySelector('#df-kafka-bootstrap').value.trim();
        if (!out.bootstrap) { OS.toast('无法保存连接', '请填写 Bootstrap 服务器', 'warn'); ov.querySelector('#df-kafka-bootstrap').focus(); return null; }
        out.security = ov.querySelector('#df-kafka-security').value;
        out.saslMechanism = ov.querySelector('#df-kafka-mechanism').value;
        var isSasl = out.security === 'SASL_PLAINTEXT' || out.security === 'SASL_SSL';
        out.user = isSasl ? ov.querySelector('#df-kafka-user').value.trim() : '';
        out.hasPassword = isSasl ? (!!ov.querySelector('#df-kafka-pass').value || !!c.hasPassword) : false;
      } else if (p === 'rocketmq') {
        out.nameserver = ov.querySelector('#df-rmq-ns').value.trim();
        if (!out.nameserver) { OS.toast('无法保存连接', '请填写 NameServer 地址', 'warn'); ov.querySelector('#df-rmq-ns').focus(); return null; }
        out.accessKey = ov.querySelector('#df-rmq-ak').value.trim();
        out.hasSecret = !!ov.querySelector('#df-rmq-sk').value || !!c.hasSecret;
      } else if (p === 'rabbitmq') {
        out.vhost = ov.querySelector('#df-rabbit-vhost').value.trim() || '/';
      }
      return out;
    }
    function testTarget() {
      var p = ov.querySelector('#df-type').value;
      if (p === 'sqlite' || p === 'duckdb') return (fileInput.dataset.picked || fileInput.value).trim();
      if (p === 'etcd') return ov.querySelector('#df-etcd-endpoints').value.trim();
      if (p === 's3') return ov.querySelector('#df-s3-endpoint').value.trim();
      if (p === 'kafka') return ov.querySelector('#df-kafka-bootstrap').value.trim();
      if (p === 'rocketmq') return ov.querySelector('#df-rmq-ns').value.trim();
      var h = ov.querySelector('#df-host').value.trim(), port = +ov.querySelector('#df-port').value || (dbDefaults(p).port || 0);
      return h ? h + ':' + port : '';
    }
    function save(connect) {
      var out = collect();
      if (!out) return;
      var list = dbData().list;
      var idx = list.findIndex(function (x) { return x.id === out.id; });
      if (idx >= 0) list[idx] = out; else list.push(out);
      delete OS.dbRuntime[out.id];
      OS.closeOverlays();
      OS.toast('已保存连接', out.name + ' · ' + dbAddr(out), 'success');
      var tab = OS.state.tabs.filter(function (t) { return t.id === 'db:' + out.id; })[0];
      if (tab) { tab.label = dbTabLabel(out); if (tab.payload) tab.payload.proto = out.type; }
      if (connect || tab) OS.dbOpenTab(out.id);
      else OS.render();
    }
    ov.querySelector('#df-save').addEventListener('click', function () { save(false); });
    ov.querySelector('#df-save-open').addEventListener('click', function () { save(true); });
    ov.querySelector('#df-test').addEventListener('click', function () {
      var target = testTarget();
      if (!target) { OS.toast('测试连接', '请先填写连接地址或选择文件', 'warn'); return; }
      var btn = ov.querySelector('#df-test');
      btn.disabled = true; btn.innerHTML = '<span class="spinner"></span>测试中…';
      setTimeout(function () {
        if (!ov.hasAttribute('data-open')) return;
        btn.disabled = false; btn.innerHTML = OS.icon('play', 'ico-sm') + '测试连接';
        if (/invalid|fail|unreachable/i.test(target)) OS.toast('连接失败', target + ' · 连接超时', 'danger');
        else OS.toast('连接成功', target + ' · 认证通过（演示）', 'success');
      }, 700);
    });
    setTimeout(function () { var n = ov.querySelector('#df-name'); if (n) { n.focus(); if (n.select) n.select(); } }, 0);
  };

  // ===== 左侧数据库连接分组树 =====
  function addGroup(parentId) {
    OS.showInputDialog('新建分组', '', function (v) {
      dbData().groups.push({ id: nextGroupId(), name: v, parentId: parentId || '' });
      if (parentId) DS.collapsed[parentId] = false;
      OS.toast('已新建分组', v, 'success');
      OS.render();
    }, { label: '分组名称', desc: false, okLabel: '创建' });
  }
  function renameGroup(gid) {
    var g = dbGroupById(gid);
    if (!g) return;
    OS.showInputDialog('重命名分组', g.name, function (v) { g.name = v; OS.render(); }, { label: '分组名称', desc: false, okLabel: '重命名' });
  }
  function deleteGroup(gid) {
    var g = dbGroupById(gid);
    if (!g) return;
    var ids = [];
    (function walk(id) { dbData().groups.forEach(function (x) { if (x.parentId === id) { ids.push(x.id); walk(x.id); } }); })(gid);
    var allIds = [gid].concat(ids);
    var cf = dbData().list.filter(function (c) { return allIds.indexOf(c.groupId) >= 0; }).length;
    OS.confirm('删除分组', '确定删除分组 <b>' + escHtml(g.name) + '</b> 吗？' + (cf ? '其中的 ' + cf + ' 个连接将移至「未分组」，连接配置不受影响。' : ''), function () {
      dbData().groups = dbData().groups.filter(function (x) { return allIds.indexOf(x.id) < 0; });
      dbData().list.forEach(function (c) { if (allIds.indexOf(c.groupId) >= 0) c.groupId = ''; });
      allIds.forEach(function (id) { delete DS.collapsed[id]; });
      OS.toast('已删除分组', g.name, 'warn');
      OS.render();
    }, '删除', true);
  }
  OS.dbDelete = function (id) {
    var c = dbConnById(id);
    if (!c) return;
    OS.confirm('删除连接', '确定删除数据库连接 <b>' + escHtml(c.name) + '</b>（' + escHtml(dbAddr(c)) + '）吗？此操作不可恢复。', function () {
      dbData().list = dbData().list.filter(function (x) { return x.id !== id; });
      delete OS.dbRuntime[id];
      var st = OS.state;
      st.tabs = st.tabs.filter(function (t) { return t.id !== 'db:' + id; });
      if (st.activeTab === 'db:' + id) st.activeTab = st.tabs[0] ? st.tabs[0].id : null;
      if (DS.selected === id) DS.selected = null;
      OS.toast('已删除连接', c.name, 'warn');
      OS.render();
    }, '删除', true);
  };
  OS.dbDuplicate = function (id) {
    var c = dbConnById(id);
    if (!c) return;
    var copy = JSON.parse(JSON.stringify(c));
    copy.id = nextConnId();
    copy.name = c.name + ' 副本';
    dbData().list.push(copy);
    OS.toast('已复制连接', copy.name, 'success');
    OS.render();
  };
  function treeMenu(x, y, kind, id) {
    if (kind === 'conn') {
      var c = dbConnById(id);
      if (!c) return;
      OS.showMenu(x, y, [
        { title: c.name },
        { label: '连接', icon: 'play', key: 'Enter', run: function () { OS.dbOpenTab(id); } },
        { label: '编辑连接…', icon: 'pencil', run: function () { OS.dbOpenDialog(id); } },
        { label: '复制连接', icon: 'copy', run: function () { OS.dbDuplicate(id); } },
        { label: '移至分组', icon: 'folder', children: [{ label: '未分组', run: function () { c.groupId = ''; OS.render(); } }].concat(dbData().groups.map(function (g) { return { label: dbGroupPath(g), run: function () { c.groupId = g.id; OS.render(); } }; })) },
        { sep: true },
        { label: '删除连接', icon: 'trash', run: function () { OS.dbDelete(id); } }
      ]);
    } else {
      var g = dbGroupById(id);
      if (!g) return;
      OS.showMenu(x, y, [
        { title: g.name },
        { label: '新建连接…', icon: 'plus', run: function () { OS.dbOpenDialog(null, { groupId: id }); } },
        { label: '新建子分组…', icon: 'folder-plus', run: function () { addGroup(id); } },
        { sep: true },
        { label: '重命名分组…', icon: 'pencil', run: function () { renameGroup(id); } },
        { label: '删除分组', icon: 'trash', run: function () { deleteGroup(id); } }
      ]);
    }
  }
  function visibleDbConns() {
    var q = (DS.q || '').trim().toLowerCase();
    if (!q) return dbData().list;
    return dbData().list.filter(function (c) {
      var g = dbGroupById(c.groupId);
      return [c.name, c.type, typeLabel(c.type), c.host, c.user, c.database, c.file, c.endpoints, c.bootstrap, c.nameserver, c.bucket, c.note, dbAddr(c), g && g.name]
        .filter(Boolean).join(' ').toLowerCase().indexOf(q) >= 0;
    });
  }
  function dbRowHtml(c, depth) {
    var st = dbStatus(c);
    var selected = DS.selected === c.id;
    var indent = OS.treeIndent ? OS.treeIndent(depth || 0) : (2 + (depth || 0) * 12);
    return '<button class="tree-row conn-node db-node' + (selected ? ' is-selected' : '') + '" role="treeitem" tabindex="0" data-db-open="' + escHtml(c.id) + '" style="padding-left:' + indent + 'px" title="' + escHtml(typeLabel(c.type) + ' · ' + dbAddr(c) + (c.note ? ' · ' + c.note : '')) + '">' +
      '<span class="tree-arrow is-leaf" aria-hidden="true">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
      '<span class="tree-ico conn-node-ico">' + OS.icon(typeIcon(c.type), 'ico-sm') + '</span>' +
      '<span class="conn-node-main"><span class="conn-node-name">' + escHtml(c.name) + '</span><span class="conn-node-sub">' + escHtml(dbAddr(c)) + '</span></span>' +
      '<span class="' + statusDotClass(st) + '" title="' + DB_STATUS_LABEL[st] + '"></span>' +
      '</button>';
  }
  function dbTreeHtml() {
    var shown = visibleDbConns();
    var q = (DS.q || '').trim();
    var map = {};
    dbData().groups.forEach(function (g) { map[g.id] = { g: g, items: [], children: [] }; });
    shown.forEach(function (c) { if (c.groupId && map[c.groupId]) map[c.groupId].items.push(c); });
    var roots = [];
    Object.keys(map).forEach(function (id) {
      var n = map[id];
      if (n.g.parentId && map[n.g.parentId]) map[n.g.parentId].children.push(n); else roots.push(n);
    });
    function renderNode(n, depth) {
      var collapsed = !!DS.collapsed[n.g.id] && !q;
      var tot = 0;
      (function cnt(x) { tot += x.items.length; x.children.forEach(cnt); })(n);
      if (q && !tot) return '';
      var items = n.items.map(function (c) { return dbRowHtml(c, depth + 1); }).join('');
      var kids = n.children.map(function (ch) { return renderNode(ch, depth + 1); }).join('');
      var indent = OS.treeIndent ? OS.treeIndent(depth) : (2 + depth * 12);
      return '<div class="conn-grp' + (collapsed ? ' is-collapsed' : '') + '">' +
        '<button class="tree-row tree-dir conn-grp-row' + (collapsed ? '' : ' is-open') + '" role="treeitem" aria-expanded="' + !collapsed + '" data-db-group-toggle="' + escHtml(n.g.id) + '" style="padding-left:' + indent + 'px">' +
        '<span class="tree-arrow' + (collapsed ? '' : ' is-open') + '">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
        '<span class="tree-ico">' + OS.folderIcon('normal') + '</span>' +
        '<span class="name conn-grp-name">' + escHtml(n.g.name) + '</span><span class="conn-grp-count">' + tot + '</span></button>' +
        (collapsed ? '' : '<div class="conn-grp-children">' + items + kids + '</div>') + '</div>';
    }
    var html = roots.map(function (r) { return renderNode(r, 0); }).join('');
    var ungrouped = shown.filter(function (c) { return !c.groupId || !dbGroupById(c.groupId); });
    if (ungrouped.length) {
      html += '<div class="conn-grp"><button class="tree-row tree-dir conn-grp-row is-static is-open" style="padding-left:' + (OS.treeIndent ? OS.treeIndent(0) : 2) + 'px"><span class="tree-arrow is-leaf"></span><span class="tree-ico">' + OS.folderIcon('normal') + '</span><span class="name conn-grp-name">未分组</span><span class="conn-grp-count">' + ungrouped.length + '</span></button><div class="conn-grp-children">' + ungrouped.map(function (c) { return dbRowHtml(c, 1); }).join('') + '</div></div>';
    }
    if (!html) html = '<div class="conn-empty">' + (q ? '没有匹配的连接' : '还没有数据库连接<br>点击上方 + 新建连接') + '</div>';
    return html;
  }
  function refreshDbTree() {
    var host = OS.$('#db-tree-host');
    if (!host) return;
    var wrap = host.parentNode;
    var sc = wrap ? wrap.scrollTop : 0;
    host.innerHTML = dbTreeHtml();
    bindDbTree(host);
    if (wrap) wrap.scrollTop = sc;
  }
  function bindDbTree(root) {
    OS.$$('[data-db-group-toggle]', root).forEach(function (row) {
      row.addEventListener('click', function () { DS.collapsed[row.dataset.dbGroupToggle] = !DS.collapsed[row.dataset.dbGroupToggle]; refreshDbTree(); });
      row.addEventListener('contextmenu', function (e) { e.preventDefault(); e.stopPropagation(); treeMenu(e.clientX, e.clientY, 'group', row.dataset.dbGroupToggle); });
    });
    OS.$$('[data-db-open]', root).forEach(function (row) {
      row.addEventListener('click', function (e) {
        e.stopPropagation();
        DS.selected = row.dataset.dbOpen;
        OS.$$('[data-db-open]', root).forEach(function (x) { x.classList.toggle('is-selected', x === row); });
      });
      row.addEventListener('dblclick', function (e) { e.preventDefault(); e.stopPropagation(); OS.dbOpenTab(row.dataset.dbOpen); });
      row.addEventListener('keydown', function (e) { if (e.key === 'Enter') { e.preventDefault(); OS.dbOpenTab(row.dataset.dbOpen); } });
      row.addEventListener('contextmenu', function (e) {
        e.preventDefault(); e.stopPropagation();
        DS.selected = row.dataset.dbOpen;
        OS.$$('[data-db-open]', root).forEach(function (x) { x.classList.toggle('is-selected', x === row); });
        treeMenu(e.clientX, e.clientY, 'conn', row.dataset.dbOpen);
      });
    });
  }
  OS.dbPanel = {
    title: '数据库',
    headActions: '<button class="icon-btn" data-db-head="new" title="新建连接" aria-label="新建连接">' + OS.icon('plus', 'ico-sm') + '</button>' +
      '<button class="icon-btn" data-db-head="new-group" title="新建分组" aria-label="新建分组">' + OS.icon('folder-plus', 'ico-sm') + '</button>' +
      '<button class="icon-btn" data-db-head="refresh" title="刷新" aria-label="刷新">' + OS.icon('refresh-cw', 'ico-sm') + '</button>',
    bind: function () {
      OS.$$('[data-db-head]').forEach(function (b) {
        b.addEventListener('click', function (e) {
          e.stopPropagation();
          var act = b.dataset.dbHead;
          if (act === 'new') OS.dbOpenDialog(null, {});
          else if (act === 'new-group') addGroup('');
          else if (act === 'refresh') { OS.toast('已刷新', '数据库连接目录已更新', 'info'); }
        });
      });
    },
    render: function (body) {
      body.innerHTML = '<div class="conn-search-wrap">' + OS.icon('search', 'ico-sm') + '<input id="db-search" placeholder="搜索连接 / 主机 / 类型 / 分组" value="' + escHtml(DS.q || '') + '" autocomplete="off" spellcheck="false"></div>' +
        '<div class="conn-panel-tree" id="db-tree-host">' + dbTreeHtml() + '</div>';
      var search = body.querySelector('#db-search');
      if (search) {
        search.addEventListener('input', function () { DS.q = search.value; refreshDbTree(); });
        search.addEventListener('keydown', function (e) { if (e.key === 'Escape') { search.value = ''; DS.q = ''; refreshDbTree(); } });
      }
      bindDbTree(body);
    }
  };

  // ===== 工作区公共 =====
  function dbStateHtml(opt) {
    var cls = 'db-state' + (opt.err ? ' is-err' : '');
    var ico = opt.spinner ? '<span class="spinner"></span>' : OS.icon(opt.icon || 'database', 'ico');
    return '<div class="' + cls + '">' + ico + (opt.title ? '<strong>' + escHtml(opt.title) + '</strong>' : '') + (opt.desc ? '<p>' + escHtml(opt.desc) + '</p>' : '') +
      (opt.retry ? '<button class="btn btn-sm" data-db-retry="1">重试</button>' : '') + '</div>';
  }
  function metaItem(label, value, title) {
    return '<div class="db-meta-item"' + (title ? ' title="' + escHtml(title) + '"' : '') + '><span>' + escHtml(label) + '</span><strong>' + escHtml(value) + '</strong></div>';
  }
  function bindRetry(wrap) {
    var retry = wrap.querySelector('[data-db-retry]');
    if (retry) retry.addEventListener('click', function () { OS.state.scenario.db = 'normal'; OS.render(); });
  }
  function bindSideResizer(wrap, r) {
    var rz = wrap.querySelector('#db-resizer');
    var side = wrap.querySelector('#db-side');
    if (!rz || !side) return;
    rz.addEventListener('mousedown', function (e) {
      e.preventDefault();
      var body = rz.parentNode;
      var rect = body.getBoundingClientRect();
      var left = rect.left;
      rz.classList.add('is-dragging');
      document.body.style.cursor = 'col-resize';
      document.body.style.userSelect = 'none';
      function move(ev) {
        var w = Math.max(180, Math.min(rect.width - 320, ev.clientX - left));
        r.sideWidth = w;
        side.style.width = w + 'px';
      }
      function up() {
        rz.classList.remove('is-dragging');
        document.body.style.cursor = '';
        document.body.style.userSelect = '';
        document.removeEventListener('mousemove', move);
        document.removeEventListener('mouseup', up);
      }
      document.addEventListener('mousemove', move);
      document.addEventListener('mouseup', up);
    });
    rz.addEventListener('dblclick', function (e) { e.preventDefault(); r.sideWidth = 268; side.style.width = '268px'; });
  }

  // ===== SQL 类工作区 =====
  // 左侧：数据库列表（单击选中，双击加载表并查看）；顶部操作栏：新增数据库 / 数据同步 / SQL 查询 / 事务 / 刷新；右侧：多标签页工作区（SQL 控制台 / 表数据 / 监控 / 用户管理 / 授权管理）
  function sqlTableDefs() { return (OS.data.db && OS.data.db.sql) || {}; }
  function sqlMeta(conn) {
    var meta = (OS.data.db && OS.data.db.sqlMeta && OS.data.db.sqlMeta[conn.type]) || {};
    return { metrics: meta.metrics || [], trend: meta.trend || [], sessions: meta.sessions || [], users: meta.users || [], grants: meta.grants || [] };
  }
  function sqlForTable(conn, tableName, schemaName) {
    var ref = schemaName && conn.type === 'postgres' ? schemaName + '.' + tableName : tableName;
    if (conn.type === 'oracle') return 'SELECT * FROM ' + ref + '\nWHERE ROWNUM <= 100;';
    return 'SELECT * FROM ' + ref + '\nLIMIT 100;';
  }
  function extractTable(sql) {
    var defs = sqlTableDefs();
    var m = /\bfrom\s+["`]?([a-zA-Z0-9_.]+)["`]?/i.exec(sql || '');
    if (m) {
      var n = m[1].split('.').pop();
      if (defs[n]) return n;
    }
    return null;
  }
  function sqlErrorText(conn) {
    var t = conn.type;
    if (t === 'postgres') return 'ERROR: syntax error at or near "FORM"\nLINE 2: FORM orders';
    if (t === 'oracle') return 'ORA-00933: SQL command not properly ended';
    if (t === 'sqlite') return 'SQLite error: near "FORM": syntax error';
    if (t === 'duckdb') return 'Parser Error: syntax error at or near "FORM"';
    if (t === 'doris') return 'ERROR 1105 (HY000): Syntax error near FORM orders';
    return 'ERROR 1064 (42000): You have an error in your SQL syntax near \'FORM orders\'';
  }
  function sqlActiveTab(r) { return (r.sqlTabs || []).filter(function (t) { return t.id === r.sqlActive; })[0] || (r.sqlTabs && r.sqlTabs[0]) || null; }
  function sqlDbIsLoaded(r, dbName) { return !!r.sqlLoaded[dbName]; }
  function sqlCanAdmin(conn) { return conn.type !== 'sqlite' && conn.type !== 'duckdb'; }
  function sqlTabTitle(conn, tab, dbName, schemaName, tableName) {
    if (tab.kind === 'monitor') return '监控';
    if (tab.kind === 'users') return '用户管理';
    if (tab.kind === 'grants') return '授权管理';
    if (tab.kind === 'sync') return '数据同步';
    if (tab.kind === 'table') return tableName || tab.table || '表数据';
    return 'SQL 控制台';
  }
  function newTabId(r) { var n = 1; (r.sqlTabs || []).forEach(function (t) { var m = /^dbt-(\d+)$/.exec(t.id); if (m && +m[1] >= n) n = +m[1] + 1; }); return 'dbt-' + n; }
  function findTableDataset(conn, tab) {
    var defs = sqlTableDefs();
    var dbName = tab.db || '', schemaName = tab.schema || '', tableName = tab.table || '';
    var base = defaultsTable(tableName);
    if (!base) return { cols: [], rows: [], table: tableName || '—', db: dbName, schema: schemaName };
    return base;
  }
  function defaultsTable(tableName) { return sqlTableDefs()[tableName] || null; }
  function tableDisplayHtml(conn, dataset, tableName) {
    return '<table class="grid-table"><thead><tr>' + dataset.cols.map(function (c) {
      return '<th title="' + escHtml(c.type + (c.pk ? ' · 主键' : '')) + '">' + escHtml(c.name) + '</th>';
    }).join('') + '</tr></thead><tbody>' + dataset.rows.map(function (row) {
      return '<tr>' + row.map(function (v) {
        return '<td' + (String(v) === 'NULL' ? ' class="null"' : '') + '>' + escHtml(v) + '</td>';
      }).join('') + '</tr>';
    }).join('') + '</tbody></table>';
  }
  // 数据库列表（左侧）
  function sqlDbNodeHtml(conn, db, r, depth) {
    var loaded = sqlDbIsLoaded(r, db.name);
    var collapsed = !!r.sqlCollapsed[db.name];
    var selected = r.sqlSel && r.sqlSel.indexOf('db:' + db.name) === 0;
    var indent = OS.treeIndent ? OS.treeIndent(depth) : (2 + depth * 12);
    var meta = loaded ? (sqlDbTables(conn, db.name).length + ' 张表') : (db.system ? '系统库' : '未加载');
    var html = '<button class="tree-row db-tree-row' + (selected ? ' is-selected' : '') + '" data-db-sqldb="' + escHtml(db.name) + '" style="padding-left:' + indent + 'px" title="' + escHtml(db.name + (loaded ? ' · 已加载' : ' · 双击加载表信息')) + '">' +
      '<span class="tree-arrow' + (loaded ? (collapsed ? '' : ' is-open') : ' is-leaf') + '"' + (loaded ? ' data-db-sqldb-toggle="1"' : '') + '>' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
      '<span class="tree-ico">' + OS.icon('database', 'ico-sm') + '</span>' +
      '<span class="name">' + escHtml(db.name) + '</span>' +
      '<span class="db-tree-meta">' + escHtml(meta) + '</span></button>';
    if (loaded && !collapsed) {
      html += sqlDbChildrenHtml(conn, db, r, depth + 1);
    }
    return html;
  }
  function sqlDbChildrenHtml(conn, db, r, depth) {
    if (db.schemas && db.schemas.length) {
      return db.schemas.map(function (s) {
        var skey = db.name + '/' + s.name;
        var sCol = !!r.sqlCollapsed[skey];
        var indent = OS.treeIndent ? OS.treeIndent(depth) : (2 + depth * 12);
        var h = '<div class="conn-grp' + (sCol ? ' is-collapsed' : '') + '">' +
          '<button class="tree-row tree-dir conn-grp-row' + (sCol ? '' : ' is-open') + '" data-db-sqschema="' + escHtml(db.name) + '/' + escHtml(s.name) + '" style="padding-left:' + indent + 'px">' +
          '<span class="tree-arrow' + (sCol ? '' : ' is-open') + '" data-db-sqschema-toggle="1">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
          '<span class="tree-ico">' + OS.folderIcon('normal') + '</span>' +
          '<span class="name conn-grp-name">' + escHtml(s.name) + '</span><span class="conn-grp-count">' + (s.tables || []).length + '</span></button>' +
          (sCol ? '' : '<div class="conn-grp-children">' + (s.tables || []).map(function (tb) { return sqlTableRowHtml(conn, db.name, s.name, tb, r, depth + 1); }).join('') + '</div>') + '</div>';
        return h;
      }).join('');
    }
    return (db.tables || []).map(function (tb) { return sqlTableRowHtml(conn, db.name, '', tb, r, depth); }).join('');
  }
  function sqlTableRowHtml(conn, dbName, schemaName, tableName, r, depth) {
    var path = dbName + (schemaName ? '/' + schemaName : '') + '/' + tableName;
    var colsOpen = !!r.sqlCols[path];
    var sel = r.sqlSel === path;
    var indent = OS.treeIndent ? OS.treeIndent(depth) : (2 + depth * 12);
    var def = sqlTableDefs()[tableName];
    var meta = sqlTableRowsOf(conn, dbName, schemaName, tableName) + ' 行';
    var html = '<button class="tree-row db-tree-row' + (sel ? ' is-selected' : '') + '" data-db-table-node="' + escHtml(path) + '" data-db-table-db="' + escHtml(dbName) + '" data-db-table-schema="' + escHtml(schemaName) + '" data-db-table-name="' + escHtml(tableName) + '" style="padding-left:' + indent + 'px" title="' + escHtml(tableName + ' · ' + meta + ' · 双击查看数据') + '">' +
      '<span class="tree-arrow' + (def ? (colsOpen ? ' is-open' : '') : ' is-leaf') + '"' + (def ? ' data-db-table-toggle="1"' : '') + '>' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
      '<span class="tree-ico">' + OS.icon('layout-dashboard', 'ico-sm') + '</span>' +
      '<span class="name">' + escHtml(tableName) + '</span><span class="db-tree-meta">' + escHtml(meta) + '</span></button>';
    if (def && colsOpen) {
      var cIndent = OS.treeIndent ? OS.treeIndent(depth + 1) : (2 + (depth + 1) * 12);
      html += def.cols.map(function (c) {
        return '<div class="tree-row db-tree-row db-col-row" style="padding-left:' + cIndent + 'px" title="' + escHtml(c.type + (c.pk ? ' · 主键' : '')) + '">' +
          '<span class="tree-arrow is-leaf"></span>' +
          '<span class="tree-ico">' + OS.icon('braces', 'ico-sm') + '</span>' +
          '<span class="name">' + escHtml(c.name) + '</span><span class="db-tree-meta">' + escHtml(c.type + (c.pk ? ' · PK' : '')) + '</span></div>';
      }).join('');
    }
    return html;
  }
  function sqlSideHtml(conn, r) {
    var dbs = sqlDbList(conn);
    var loadedCount = dbs.filter(function (d) { return sqlDbIsLoaded(r, d.name); }).length;
    return '<div class="db-side" id="db-side" style="width:' + (r.sideWidth || 230) + 'px">' +
      '<div class="db-side-toolbar"><span class="db-side-title">' + OS.icon('database', 'ico-sm') + '<span>数据库</span></span><span class="grow"></span>' +
        '<button class="icon-btn" data-db-sql-side-act="new-db" title="新增数据库" aria-label="新增数据库">' + OS.icon('plus', 'ico-sm') + '</button>' +
        '<button class="icon-btn" data-db-sql-side-act="sync" title="数据同步" aria-label="数据同步">' + OS.icon('replace', 'ico-sm') + '</button>' +
        '<button class="icon-btn" data-db-sql-side-act="collapse" title="折叠全部" aria-label="折叠全部">' + OS.icon('list-collapse', 'ico-sm') + '</button>' +
        '<button class="icon-btn" data-db-sql-side-act="refresh" title="刷新" aria-label="刷新">' + OS.icon('refresh-cw', 'ico-sm') + '</button></div>' +
      '<div class="db-side-tree" role="tree" aria-label="数据库列表">' + dbs.map(function (d) { return sqlDbNodeHtml(conn, d, r, 0); }).join('') + '</div>' +
      '<div class="db-side-foot"><span title="' + escHtml(dbEndpointText(conn)) + '">' + escHtml(dbEndpointText(conn)) + '</span><span class="db-side-foot-right">' + dbs.length + ' 个库</span></div>' +
      '</div>';
  }
  // 顶部操作栏
  function sqlOpsBarHtml(conn, r) {
    var sc = OS.state.scenario.db || 'normal';
    var active = sqlActiveTab(r);
    var txOn = r.sqlTxAuto ? !r.sqlTxActive : r.sqlTxActive;
    var txLabel = r.sqlTxAuto ? '事务：自动提交' : (r.sqlTxActive ? '事务中（未提交）' : '事务：手动提交');
    return '<div class="db-ops-bar">' +
      '<span class="db-ops-title">' + OS.icon(typeIcon(conn.type), 'ico-sm') + '<span>' + escHtml(typeLabel(conn.type)) + '</span><span class="db-ops-addr">' + escHtml(dbEndpointText(conn)) + '</span></span>' +
      '<span class="grow"></span>' +
      '<button class="db-op-btn" data-db-sql-act="query" title="打开 SQL 控制台并执行查询">' + OS.icon('search', 'ico-sm') + '<span>查询</span></button>' +
      '<button class="db-op-btn db-op-tx' + (txOn ? ' is-on' : '') + '" data-db-sql-act="tx" title="' + escHtml(txLabel) + '">' + OS.icon('refresh-cw', 'ico-sm') + '<span>' + escHtml(txLabel) + '</span></button>' +
      '<button class="db-op-btn" data-db-sql-act="refresh" title="刷新当前数据库对象">' + OS.icon('refresh-cw', 'ico-sm') + '<span>刷新</span></button>' +
      '</div>';
  }
  // 工作区内部标签栏
  function sqlTabsBarHtml(conn, r) {
    var tabs = r.sqlTabs || [];
    var active = r.sqlActive;
    var html = '<div class="db-inner-tabs" role="tablist" aria-label="数据库工作区标签">' +
      '<div class="db-inner-tabs-row">' + tabs.map(function (t) {
        var isAct = t.id === active;
        var ico = t.kind === 'console' ? 'square-terminal' : t.kind === 'table' ? 'layout-dashboard' : t.kind === 'monitor' ? 'file-chart-column' : t.kind === 'users' ? 'user' : t.kind === 'grants' ? 'lock' : t.kind === 'sync' ? 'replace' : 'file';
        return '<div class="db-itab' + (isAct ? ' is-active' : '') + (t.kind === 'console' ? ' is-console' : '') + '" role="tab" aria-selected="' + isAct + '" data-db-itab="' + escHtml(t.id) + '" title="' + escHtml(t.title || sqlTabTitle(conn, t, t.db, t.schema, t.table)) + '">' +
          OS.icon(ico, 'ico-sm') + '<span class="db-itab-title">' + escHtml(t.title || sqlTabTitle(conn, t, t.db, t.schema, t.table)) + '</span>' +
          (t.dirty ? '<span class="db-itab-dot" title="有未保存的更改"></span>' : '') +
          '<button class="db-itab-close" data-db-itab-close="' + escHtml(t.id) + '" title="关闭标签" aria-label="关闭标签">' + OS.icon('close', 'ico-sm') + '</button></div>';
      }).join('') + '</div>' +
      '<button class="icon-btn db-itab-add" data-db-itab-add="1" title="添加标签页：SQL 控制台 / 监控 / 用户管理 / 授权管理" aria-label="添加标签页">' + OS.icon('plus', 'ico-sm') + '</button>' +
      '</div>';
    return html;
  }
  // 标签内容：SQL 控制台
  function sqlConsoleHtml(conn, r, tab) {
    var sc = OS.state.scenario.db || 'normal';
    var loaded = tab.db && sqlDbIsLoaded(r, tab.db);
    var res = tab.result;
    var resultHtml = '', summary = '', resTable = '—';
    if (sc === 'loading') {
      summary = '正在执行…';
      resultHtml = dbStateHtml({ spinner: true, title: '正在执行查询…' });
    } else if (sc === 'error') {
      summary = '执行失败';
      resultHtml = '<div class="db-state is-err">' + OS.icon('triangle-alert', 'ico') + '<strong>SQL 执行失败</strong><p class="db-err-mono">' + escHtml(sqlErrorText(conn)) + '</p><button class="btn btn-sm" data-db-retry="1">重试</button></div>';
    } else if (sc === 'empty') {
      summary = '0 行 · 8 ms';
      resultHtml = dbStateHtml({ icon: 'database', title: '查询结果为空', desc: '没有符合条件的记录。' });
    } else if (res && res.kind === 'affected') {
      summary = res.rows + ' 行受影响 · ' + res.ms + ' ms';
      resTable = res.label || '执行结果';
      resultHtml = '<div class="db-state"><span class="db-affected-ok">' + OS.icon('circle-check', 'ico') + '</span><strong>' + escHtml(res.label || '语句执行成功') + '</strong><p>' + escHtml(res.rows) + ' 行受影响 · ' + res.ms + ' ms</p></div>';
    } else if (res) {
      summary = res.rows.length + ' 行 · ' + res.ms + ' ms';
      resTable = res.table || '—';
      resultHtml = tableDisplayHtml(conn, res, res.table);
    } else {
      summary = '尚未执行';
      resultHtml = '<div class="db-state db-result-hint">' + OS.icon('square-terminal', 'ico') + '<strong>编写 SQL 后执行查询</strong><p>Ctrl+Enter 执行当前语句；只读查询立即显示结果，写入语句确认后执行并计入事务。</p></div>';
    }
    var dbChip = tab.db ? ('<span class="db-chip db-chip-db">' + OS.icon('database', 'ico-sm') + '<code title="当前数据库">' + escHtml(tab.db) + (tab.schema ? ' / ' + escHtml(tab.schema) : '') + '</code><span class="db-chip-sub">' + (loaded ? (sqlDbTables(conn, tab.db, tab.schema || null).length + ' 张表') : '未加载表') + '</span></span>') : '<span class="db-chip db-chip-db"><code>未选择数据库</code></span>';
    return '<div class="db-console">' +
      '<div class="db-bar db-console-bar">' +
        '<span class="db-bar-title">' + OS.icon('square-terminal', 'ico-sm') + '<span>SQL 控制台</span></span>' +
        dbChip +
        '<span class="grow"></span>' +
        '<span class="db-bar-meta">Ctrl+Enter 执行</span>' +
        '<button class="btn btn-primary btn-sm" data-db-run="' + escHtml(tab.id) + '"' + (sc === 'loading' ? ' disabled' : '') + '>' + OS.icon('play', 'ico-sm') + '执行</button>' +
      '</div>' +
      '<div class="db-editor-wrap" style="height:' + (r.editorH || 150) + 'px">' +
        '<div class="db-sql-editor" contenteditable="true" spellcheck="false" data-db-sql-editor="' + escHtml(tab.id) + '" aria-label="SQL 编辑器">' + escHtml(tab.sql || '') + '</div>' +
      '</div>' +
      '<div class="db-hresizer" id="db-sql-resizer" role="separator" aria-orientation="horizontal" title="拖动调整 SQL 编辑区高度，双击恢复默认"></div>' +
      '<div class="db-result">' +
        '<div class="db-result-bar"><span>结果</span><span class="db-result-table">' + escHtml(resTable) + '</span><span class="grow"></span><span data-db-summary="' + escHtml(tab.id) + '">' + escHtml(summary) + '</span>' +
          '<button class="icon-btn db-result-copy" data-db-copy-result="' + escHtml(tab.id) + '" title="复制结果" aria-label="复制结果">' + OS.icon('copy', 'ico-sm') + '</button>' +
        '</div>' +
        '<div class="db-result-body" data-db-result="' + escHtml(tab.id) + '">' + resultHtml + '</div>' +
      '</div>' +
      '</div>';
  }
  // 标签内容：表数据
  function sqlTableTabHtml(conn, r, tab) {
    var sc = OS.state.scenario.db || 'normal';
    var ds = defaultsTable(tab.table);
    var cols = ds ? ds.cols : [];
    var rows = sc === 'empty' ? [] : (ds ? ds.rows : []);
    var body = '';
    if (sc === 'loading') body = dbStateHtml({ spinner: true, title: '正在读取表数据…' });
    else if (sc === 'error') body = '<div class="db-state is-err">' + OS.icon('triangle-alert', 'ico') + '<strong>读取表数据失败</strong><p class="db-err-mono">' + escHtml(sqlErrorText(conn)) + '</p><button class="btn btn-sm" data-db-retry="1">重试</button></div>';
    else if (sc === 'empty') body = dbStateHtml({ icon: 'layout-dashboard', title: '表中没有数据', desc: '该表当前没有记录。' });
    else body = '<table class="grid-table"><thead><tr>' + cols.map(function (c) { return '<th title="' + escHtml(c.type + (c.pk ? ' · 主键' : '')) + '">' + escHtml(c.name) + '</th>'; }).join('') + '</tr></thead><tbody>' +
      rows.map(function (row) { return '<tr>' + row.map(function (v) { return '<td' + (String(v) === 'NULL' ? ' class="null"' : '') + '>' + escHtml(v) + '</td>'; }).join('') + '</tr>'; }).join('') + '</tbody></table>';
    var where = tab.db + (tab.schema ? ' / ' + tab.schema : '') + (tab.table ? ' / ' + tab.table : '');
    return '<div class="db-table-tab">' +
      '<div class="db-bar">' +
        '<span class="db-bar-title">' + OS.icon('layout-dashboard', 'ico-sm') + '<span>' + escHtml(tab.table || '表数据') + '</span></span>' +
        '<span class="db-chip db-chip-db">' + OS.icon('database', 'ico-sm') + '<code>' + escHtml(where) + '</code></span>' +
        '<span class="grow"></span>' +
        '<span class="db-bar-meta">' + (sc === 'loading' ? '加载中…' : sc === 'empty' ? '0 行' : rows.length + ' 行') + '</span>' +
        '<button class="btn btn-sm" data-db-table-open-sql="' + escHtml(tab.id) + '">' + OS.icon('square-terminal', 'ico-sm') + '在控制台查询</button>' +
      '</div>' +
      '<div class="db-result-body db-table-body">' + body + '</div>' +
      '</div>';
  }
  // 标签内容：监控
  function sqlMonitorHtml(conn, r) {
    var sc = OS.state.scenario.db || 'normal';
    var meta = sqlMeta(conn);
    var metrics = meta.metrics || [];
    var trend = meta.trend || [];
    var sessions = meta.sessions || [];
    var body = '';
    if (sc === 'loading') body = dbStateHtml({ spinner: true, title: '正在收集监控数据…' });
    else if (sc === 'error') body = '<div class="db-state is-err">' + OS.icon('triangle-alert', 'ico') + '<strong>无法获取监控指标</strong><p class="db-err-mono">' + escHtml('采集失败：权限不足或状态视图不可访问（SHOW STATUS）') + '</p><button class="btn btn-sm" data-db-retry="1">重试</button></div>';
    else if (sc === 'empty') body = dbStateHtml({ icon: 'file-chart-column', title: '暂无监控数据', desc: '当前实例尚未产生采样点或监控已被关闭。' });
    else {
      var cards = metrics.map(function (m) {
        return '<div class="db-metric' + (m.tone === 'warn' ? ' is-warn' : '') + '">' +
          '<span class="db-metric-label">' + escHtml(m.label) + '</span>' +
          '<span class="db-metric-value">' + escHtml(m.value) + '</span>' +
          '<span class="db-metric-sub">' + escHtml(m.sub || '') + '</span></div>';
      }).join('');
      var max = Math.max.apply(null, trend.concat([1]));
      var min = Math.min.apply(null, trend.concat([0]));
      var range = (max - min) || 1;
      var bars = trend.map(function (v, i) {
        var h = Math.round(12 + ((v - min) / range) * 76);
        return '<span class="db-spark-bar' + (i === trend.length - 1 ? ' is-last' : '') + '" style="height:' + h + '%" title="' + escHtml(v + ' QPS') + '"></span>';
      }).join('');
      var sessRows = sessions.length ? sessions.map(function (s) {
        return '<tr><td>' + escHtml(s.id) + '</td><td>' + escHtml(s.user) + '</td><td class="db-ellipsis" title="' + escHtml(s.host) + '">' + escHtml(s.host) + '</td><td>' + escHtml(s.db) + '</td>' +
          '<td><span class="db-sess-state' + (/Wait|Sending|Running|ACTIVE|active/.test(s.state) ? ' is-busy' : '') + '">' + escHtml(s.state) + '</span></td>' +
          '<td>' + escHtml(s.time) + 's</td><td class="db-ellipsis" title="' + escHtml(s.sql || '') + '">' + escHtml(s.sql || '—') + '</td></tr>';
      }).join('') : '<tr><td colspan="7" class="db-empty-cell">当前没有活动会话</td></tr>';
      var sess = sessions.filter(function (s) { return /Wait|Sending|Running|ACTIVE|active/.test(s.state); }).length;
      body = '<div class="db-monitor">' +
        '<div class="db-monitor-head"><span class="db-monitor-title">实时指标</span><span class="db-monitor-sub">' + escHtml(dbEndpointText(conn)) + ' · 最近 5 分钟</span></div>' +
        '<div class="db-metric-grid">' + cards + '</div>' +
        '<div class="db-monitor-section"><div class="db-detail-label">QPS 趋势 · 12 个采样点</div>' +
          '<div class="db-spark">' + bars + '<span class="db-spark-max">' + escHtml(max + ' QPS') + '</span></div></div>' +
        '<div class="db-monitor-section"><div class="db-detail-label">活动会话（' + sessions.length + ' 个，运行中 ' + sess + '）</div>' +
          '<table class="grid-table db-sess-table"><thead><tr><th>ID</th><th>用户</th><th>来源</th><th>数据库</th><th>状态</th><th>耗时</th><th>SQL</th></tr></thead><tbody>' + sessRows + '</tbody></table></div>' +
        '</div>';
    }
    return '<div class="db-admin-tab">' +
      '<div class="db-bar"><span class="db-bar-title">' + OS.icon('file-chart-column', 'ico-sm') + '<span>监控</span></span>' +
        '<span class="db-chip">' + escHtml(typeLabel(conn.type)) + '</span><span class="db-chip">' + escHtml(dbEndpointText(conn)) + '</span>' +
        '<span class="grow"></span><button class="btn btn-sm" data-db-monitor-refresh="1">' + OS.icon('refresh-cw', 'ico-sm') + '刷新</button></div>' +
      '<div class="db-result-body db-admin-body">' + body + '</div>' +
      '</div>';
  }
  // 标签内容：用户管理
  function sqlUsersHtml(conn, r) {
    var sc = OS.state.scenario.db || 'normal';
    var users = sqlMeta(conn).users || [];
    var body = '';
    if (sc === 'loading') body = dbStateHtml({ spinner: true, title: '正在读取用户列表…' });
    else if (sc === 'error') body = '<div class="db-state is-err">' + OS.icon('triangle-alert', 'ico') + '<strong>读取用户失败</strong><p class="db-err-mono">' + escHtml('Access denied：当前账号无权查询用户列表') + '</p><button class="btn btn-sm" data-db-retry="1">重试</button></div>';
    else if (sc === 'empty' || !users.length) body = dbStateHtml({ icon: 'user', title: '没有用户', desc: '当前实例没有可展示的用户。' });
    else {
      body = '<div class="db-admin-panel"><div class="db-monitor-head"><span class="db-monitor-title">用户列表</span><span class="db-monitor-sub">共 ' + users.length + ' 个用户 · 单击行查看、右键管理</span></div>' +
        '<table class="grid-table db-user-table"><thead><tr><th>用户</th><th>主机</th><th>认证插件</th><th>状态</th><th>授权范围</th><th>创建日期</th><th class="db-col-act">操作</th></tr></thead><tbody>' +
        users.map(function (u, i) {
          var sel = r.sqlUsersSel === (u.user + '@' + u.host);
          return '<tr class="' + (sel ? 'is-selected' : '') + '" data-db-user="' + escHtml(u.user + '@' + u.host) + '">' +
            '<td><span class="db-user-ico">' + OS.icon('user', 'ico-sm') + '</span>' + escHtml(u.user) + '</td>' +
            '<td>' + escHtml(u.host) + '</td><td>' + escHtml(u.plugin) + '</td>' +
            '<td>' + (u.locked ? '<span class="db-tag-danger">已锁定</span>' : '<span class="db-tag-ok">正常</span>') + '</td>' +
            '<td>' + u.grants + ' 项授权</td><td>' + escHtml(u.created) + '</td>' +
            '<td class="db-col-act"><button class="icon-btn" data-db-user-reset="' + escHtml(u.user + '@' + u.host) + '" title="修改密码" aria-label="修改密码">' + OS.icon('file-key', 'ico-sm') + '</button>' +
            '<button class="icon-btn" data-db-user-lock="' + escHtml(u.user + '@' + u.host) + '" title="' + (u.locked ? '解锁用户' : '锁定用户') + '" aria-label="' + (u.locked ? '解锁用户' : '锁定用户') + '">' + OS.icon(u.locked ? 'lock-open' : 'lock', 'ico-sm') + '</button></td></tr>';
        }).join('') + '</tbody></table>' +
        '<div class="db-admin-hint">' + OS.icon('info', 'ico-sm') + '<span>用户密码以系统凭据加密保存，不在此处回显；创建与删除用户前会再次确认。</span></div></div>';
    }
    return '<div class="db-admin-tab">' +
      '<div class="db-bar"><span class="db-bar-title">' + OS.icon('user', 'ico-sm') + '<span>用户管理</span></span>' +
        '<span class="db-chip">' + escHtml(conn.user || 'admin') + '</span>' +
        '<span class="grow"></span>' +
        '<button class="btn btn-primary btn-sm" data-db-user-new="1"' + (sc === 'loading' || sc === 'error' ? ' disabled' : '') + '>' + OS.icon('plus', 'ico-sm') + '新建用户</button></div>' +
      '<div class="db-result-body db-admin-body">' + body + '</div></div>';
  }
  // 标签内容：授权管理
  function sqlGrantsHtml(conn, r) {
    var sc = OS.state.scenario.db || 'normal';
    var all = sqlMeta(conn).grants || [];
    var filter = r.sqlGrantUser || '';
    var grants = filter ? all.filter(function (g) { return g.user + '@' + g.host === filter; }) : all;
    var body = '';
    if (sc === 'loading') body = dbStateHtml({ spinner: true, title: '正在读取授权信息…' });
    else if (sc === 'error') body = '<div class="db-state is-err">' + OS.icon('triangle-alert', 'ico') + '<strong>读取授权失败</strong><p class="db-err-mono">' + escHtml('Access denied：当前账号无权查询授权信息') + '</p><button class="btn btn-sm" data-db-retry="1">重试</button></div>';
    else if (sc === 'empty' || !grants.length) body = dbStateHtml({ icon: 'lock', title: '没有授权记录', desc: filter ? '该用户暂无授权。' : '当前实例没有可展示的授权。' });
    else {
      body = '<div class="db-admin-panel"><div class="db-monitor-head"><span class="db-monitor-title">授权列表</span><span class="db-monitor-sub">' + (filter ? '已筛选：' + escHtml(filter) : '共 ' + all.length + ' 项授权') + '</span>' +
        (filter ? '<button class="btn btn-sm db-grant-clear" data-db-grant-clear="1">清除筛选</button>' : '') + '</div>' +
        '<table class="grid-table db-grant-table"><thead><tr><th>用户</th><th>主机</th><th>作用域</th><th>权限</th><th>可转授</th><th class="db-col-act">操作</th></tr></thead><tbody>' +
        grants.map(function (g, i) {
          var key = g.user + '@' + g.host + '|' + g.scope + '|' + i;
          return '<tr><td>' + escHtml(g.user) + '</td><td>' + escHtml(g.host) + '</td><td><code>' + escHtml(g.scope) + '</code></td>' +
            '<td class="db-grant-priv">' + escHtml(g.privileges) + '</td>' +
            '<td>' + (g.grantable ? '<span class="db-tag-warn">WITH GRANT OPTION</span>' : '—') + '</td>' +
            '<td class="db-col-act"><button class="icon-btn" data-db-grant-revoke="' + escHtml(key) + '" title="撤销授权" aria-label="撤销授权">' + OS.icon('trash', 'ico-sm') + '</button></td></tr>';
        }).join('') + '</tbody></table>' +
        '<div class="db-admin-hint">' + OS.icon('info', 'ico-sm') + '<span>授权撤销后立即生效；撤销 ALL PRIVILEGES 前会再次确认。</span></div></div>';
    }
    return '<div class="db-admin-tab">' +
      '<div class="db-bar"><span class="db-bar-title">' + OS.icon('lock', 'ico-sm') + '<span>授权管理</span></span>' +
        (filter ? '<span class="db-chip db-chip-filter">' + OS.icon('user', 'ico-sm') + '<span>' + escHtml(filter) + '</span></span>' : '') +
        '<span class="grow"></span>' +
        '<button class="btn btn-primary btn-sm" data-db-grant-add="1"' + (sc === 'loading' || sc === 'error' ? ' disabled' : '') + '>' + OS.icon('plus', 'ico-sm') + '新增授权</button></div>' +
      '<div class="db-result-body db-admin-body">' + body + '</div></div>';
  }
  // 标签内容：数据同步
  function sqlSyncHtml(conn, r, tab) {
    var dbs = sqlDbList(conn).filter(function (d) { return !d.system; });
    var sync = tab.sync || {};
    var src = sync.src || (dbs[0] ? dbs[0].name : '');
    var target = sync.target || (dbs[1] ? dbs[1].name : (dbs[0] ? dbs[0].name : ''));
    var srcTables = src ? sqlDbTables(conn, src) : [];
    var picked = sync.tables || [];
    var opts = dbs.map(function (d) { return '<option value="' + escHtml(d.name) + '"' + (d.name === src ? ' selected' : '') + '>' + escHtml(d.name) + '</option>'; }).join('');
    var opts2 = dbs.map(function (d) { return '<option value="' + escHtml(d.name) + '"' + (d.name === target ? ' selected' : '') + '>' + escHtml(d.name) + '</option>'; }).join('');
    var run = sync.run || null;
    var list = srcTables.length ? srcTables.map(function (tb) {
      var on = picked.indexOf(tb) >= 0;
      var def = sqlTableDefs()[tb];
      var cnt = def ? def.rows.length : 0;
      return '<label class="db-sync-row"><input type="checkbox" data-db-sync-table="' + escHtml(tb) + '"' + (on ? ' checked' : '') + '><span class="db-sync-name">' + OS.icon('layout-dashboard', 'ico-sm') + escHtml(tb) + '</span><span class="db-sync-meta">' + cnt + ' 行</span></label>';
    }).join('') : '<div class="db-empty-cell">源数据库没有表</div>';
    var log = '';
    if (run) {
      log = '<div class="db-sync-log"><div class="db-detail-label">同步结果</div>' +
        '<div class="db-sync-summary">' + OS.icon('circle-check', 'ico-sm') + '<span>已同步 ' + run.tables + ' 张表到 <code>' + escHtml(run.target) + '</code> · ' + run.rows + ' 行 · ' + escHtml(run.ms) + ' ms</span></div>' +
        run.detail.map(function (d) { return '<div class="db-sync-line"><span>' + escHtml(d.from) + '</span>' + OS.icon('arrow-right', 'ico-sm') + '<span>' + escHtml(d.to) + '</span><span class="db-sync-line-rows">' + d.rows + ' 行</span></div>'; }).join('') +
        '</div>';
    }
    return '<div class="db-sync-tab">' +
      '<div class="db-bar"><span class="db-bar-title">' + OS.icon('replace', 'ico-sm') + '<span>数据同步</span></span>' +
        '<span class="db-chip">' + escHtml(typeLabel(conn.type)) + '</span><span class="grow"></span></div>' +
      '<div class="db-result-body db-sync-body">' +
        '<div class="db-admin-panel">' +
          '<div class="db-sync-form">' +
            '<label class="conn-field"><span class="conn-field-label">源数据库</span><select class="input" id="db-sync-src">' + opts + '</select></label>' +
            '<span class="db-sync-arrow">' + OS.icon('arrow-right', 'ico') + '</span>' +
            '<label class="conn-field"><span class="conn-field-label">目标数据库</span><select class="input" id="db-sync-target">' + opts2 + '</select></label>' +
          '</div>' +
          '<div class="db-sync-tables"><div class="db-detail-label">选择要同步的表</div>' +
            '<div class="db-sync-list">' + list + '</div></div>' +
          '<div class="db-sync-foot">' +
            '<span class="db-sync-tip">' + OS.icon('info', 'ico-sm') + '<span>同步结构并追加写入目标库，已存在的同名表会先比对行数再写入。</span></span>' +
            '<button class="btn btn-primary" data-db-sync-run="1"' + (picked.length ? '' : ' disabled') + '>' + OS.icon('play', 'ico-sm') + '开始同步' + (picked.length ? '（' + picked.length + ' 张表）' : '') + '</button>' +
          '</div>' +
          log +
        '</div>' +
      '</div></div>';
  }
  function sqlTabBodyHtml(conn, r, tab) {
    if (tab.kind === 'console') return sqlConsoleHtml(conn, r, tab);
    if (tab.kind === 'table') return sqlTableTabHtml(conn, r, tab);
    if (tab.kind === 'monitor') return sqlMonitorHtml(conn, r);
    if (tab.kind === 'users') return sqlUsersHtml(conn, r);
    if (tab.kind === 'grants') return sqlGrantsHtml(conn, r);
    if (tab.kind === 'sync') return sqlSyncHtml(conn, r, tab);
    return dbStateHtml({ icon: 'file', title: '不支持的标签页' });
  }
  function sqlWorkHtml(conn, r) {
    var tab = sqlActiveTab(r);
    var inner = tab ? sqlTabBodyHtml(conn, r, tab) : dbStateHtml({ icon: 'square-terminal', title: '没有打开的标签页', desc: '点击右上角 + 添加 SQL 控制台、监控、用户管理或授权管理。' });
    return '<div class="db-work-body">' +
      sqlSideHtml(conn, r) +
      '<div class="db-resizer" id="db-resizer" role="separator" aria-orientation="vertical" title="拖动调整数据库列表宽度，双击恢复默认"></div>' +
      '<div class="db-main db-sql-main">' +
        sqlOpsBarHtml(conn, r) +
        sqlTabsBarHtml(conn, r) +
        '<div class="db-inner-body" id="db-inner-body">' + inner + '</div>' +
      '</div>' +
      '</div>';
  }
  // SQL 执行 / 结果
  function classifySql(conn, sql) {
    var s = String(sql || '').replace(/--.*$/gm, '').replace(/\/\*[\s\S]*?\*\//g, '').trim().replace(/;+\s*$/g, '').trim();
    if (!s) return 'empty';
    var first = (s.split(/\s+/)[0] || '').toUpperCase();
    if (first === 'SELECT' || first === 'SHOW' || first === 'DESC' || first === 'DESCRIBE' || first === 'EXPLAIN' || first === 'PRAGMA' || first === 'WITH') return 'select';
    if (first === 'INSERT') return 'insert';
    if (first === 'UPDATE') return 'update';
    if (first === 'DELETE') return 'delete';
    if (first === 'TRUNCATE') return 'truncate';
    if (first === 'DROP') return 'drop';
    if (first === 'ALTER') return 'alter';
    if (first === 'CREATE') return 'create';
    if (first === 'BEGIN' || first === 'START' || first === 'COMMIT' || first === 'ROLLBACK' || first === 'SAVEPOINT') return 'tx';
    return 'other';
  }
  function sqlTableShownName(table, schema) { return schema ? schema + '.' + table : table; }
  function findTableByRef(ref) {
    var defs = sqlTableDefs();
    var low = String(ref || '').toLowerCase();
    var keys = Object.keys(defs);
    for (var i = 0; i < keys.length; i++) if (keys[i].toLowerCase() === low) return keys[i];
    return null;
  }
  function makeSelectResult(sql, conn, tab) {
    var m = /\bfrom\s+["`]?([a-zA-Z0-9_.]+)["`]?/i.exec(sql || '');
    var ref = m ? m[1].split('.').pop() : '';
    var name = findTableByRef(ref);
    if (!name) {
      if (/^\s*select\s+1\s*;?\s*$/i.test(sql)) {
        return { kind: 'table', table: '(无表)', cols: [{ name: 'result', type: 'int', pk: false, nullable: false, def: '' }], rows: [['1']], ms: 6 };
      }
      return { kind: 'table', table: ref || '(结果)', cols: [{ name: 'result', type: 'text', pk: false, nullable: true, def: '' }], rows: [], ms: 6 };
    }
    var def = sqlTableDefs()[name];
    var rows = def.rows.slice();
    var where = /where\s+([a-z_][a-z0-9_]*)\s*(!=|<>|=)\s*'([^']*)'/i.exec(sql || '');
    if (where) {
      var colIdx = -1;
      for (var i = 0; i < def.cols.length; i++) if (def.cols[i].name.toLowerCase() === where[1].toLowerCase()) colIdx = i;
      if (colIdx >= 0) {
        var op = where[2], val = where[3];
        rows = rows.filter(function (row) { return op === '=' ? String(row[colIdx]) === val : String(row[colIdx]) !== val; });
      }
    }
    var sel = /\bselect\s+([\s\S]+?)\s+from\s+/i.exec(sql || '');
    var cols = def.cols, outRows = rows;
    if (sel && sel[1].trim() !== '*' && sel[1].indexOf('*') < 0) {
      var names = sel[1].split(',').map(function (x) { return x.trim().split(/\s+/)[0].replace(/[`"]/g, ''); });
      var idxs = names.map(function (n) { return def.cols.indexOf(def.cols.filter(function (c) { return c.name.toLowerCase() === n.toLowerCase(); })[0]); });
      if (idxs.every(function (i) { return i >= 0; })) {
        cols = idxs.map(function (i) { return def.cols[i]; });
        outRows = rows.map(function (r) { return idxs.map(function (i) { return r[i]; }); });
      }
    }
    var lim = /\blimit\s+(\d+)/i.exec(sql || '');
    if (lim) outRows = outRows.slice(0, +lim[1]);
    var ord = /\border\s+by\s+([a-z_][a-z0-9_]*)(\s+desc)?/i.exec(sql || '');
    if (ord) {
      var oi = def.cols.indexOf(def.cols.filter(function (c) { return c.name.toLowerCase() === ord[1].toLowerCase(); })[0]);
      if (oi >= 0) outRows = outRows.slice().sort(function (a, b) {
        var av = a[oi], bv = b[oi];
        var an = parseFloat(av), bn = parseFloat(bv);
        var cmp = !isNaN(an) && !isNaN(bn) ? an - bn : String(av).localeCompare(String(bv));
        return ord[2] ? -cmp : cmp;
      });
    }
    return { kind: 'table', table: sqlTableShownName(name, tab.schema), cols: cols, rows: outRows, ms: 12 };
  }
  function executeSql(conn, r, tabId, opts) {
    opts = opts || {};
    tabId = tabId || r.sqlActive;
    var tab = (r.sqlTabs || []).filter(function (t) { return t.id === tabId; })[0];
    if (!tab || tab.kind !== 'console') return;
    var ed = document.querySelector('[data-db-sql-editor="' + tabId + '"]');
    if (ed) tab.sql = ed.innerText.replace(/\u00a0/g, ' ').trim();
    var sql = (tab.sql || '').trim();
    if (!sql) { OS.toast('无法执行', '请先输入 SQL 语句', 'warn'); return; }
    if (r.sqlRunning) return;
    r.sqlRunning = true;
    var prevSc = OS.state.scenario.db || 'normal';
    OS.state.scenario.db = 'loading';
    OS.render();
    r._sqlTimer = setTimeout(function () {
      r._sqlTimer = null;
      r.sqlRunning = false;
      OS.state.scenario.db = (prevSc === 'loading' ? 'normal' : prevSc);
      var kind = classifySql(conn, sql);
      var sc = OS.state.scenario.db || 'normal';
      if (sc === 'error' || sc === 'empty') {
        tab.result = null;
      } else if (kind === 'select') {
        tab.result = makeSelectResult(sql, conn, tab);
      } else if (kind === 'tx') {
        var up = sql.toUpperCase().replace(/;+\s*$/g, '').trim();
        if (up === 'BEGIN' || up === 'START TRANSACTION') { r.sqlTxAuto = false; r.sqlTxActive = true; tab.result = { kind: 'affected', label: '事务已开启', rows: 0, ms: 4 }; }
        else if (up === 'COMMIT') { r.sqlTxActive = false; tab.result = { kind: 'affected', label: '事务已提交', rows: 0, ms: 6 }; }
        else if (up === 'ROLLBACK') { r.sqlTxActive = false; tab.result = { kind: 'affected', label: '事务已回滚', rows: 0, ms: 5 }; }
        else { tab.result = { kind: 'affected', label: '保存点已设置', rows: 0, ms: 3 }; }
      } else {
        var rowsAffected = kind === 'insert' ? 1 : kind === 'update' ? 2 : kind === 'delete' ? 1 : 0;
        var label = { insert: '插入成功', update: '更新成功', delete: '删除成功', create: '创建成功', drop: '删除成功', alter: '结构已修改', truncate: '表已清空', other: '语句执行成功' }[kind] || '语句执行成功';
        if (kind !== 'other') {
          if (!r.sqlTxAuto) r.sqlTxActive = true;
          if (kind === 'insert') { var ins = sqlInsertRow(sql, tab.table || extractTable(sql)); if (ins) rowsAffected = 1; }
        }
        tab.result = { kind: 'affected', label: label, rows: rowsAffected, ms: 9 };
      }
      tab.sqlHistory = (tab.sqlHistory || []).concat([sql]);
      tab.sqlHistIdx = tab.sqlHistory.length;
      tab.runAt = nowStamp();
      OS.render();
    }, 620);
  }
  function sqlInsertRow(sql, tableName) {
    var m = /insert\s+into\s+["`]?([a-zA-Z0-9_.]+)["`]?\s*\(([^)]+)\)\s*values\s*\(([^)]+)\)/i.exec(sql || '');
    if (!m) return false;
    var found = findTableByRef(m[1].split('.').pop());
    if (!found) return false;
    var def = sqlTableDefs()[found];
    var names = m[2].split(',').map(function (x) { return x.trim().replace(/[`"]/g, '').toLowerCase(); });
    var vals = m[3].split(',').map(function (x) { x = x.trim(); if (/^'.*'$/.test(x)) return x.slice(1, -1); if (/^null$/i.test(x)) return 'NULL'; return x; });
    var row = def.cols.map(function (c) {
      var k = names.indexOf(c.name.toLowerCase());
      if (k >= 0) return vals[k];
      if (c.pk) return String(1000 + def.rows.length + 1);
      return c.def ? c.def.replace(/^'|'$/g, '') : 'NULL';
    });
    def.rows.push(row);
    return true;
  }
  function sqlConfirmWrite(conn, r, tab, sql) {
    var kind = classifySql(conn, sql);
    if (kind === 'select' || kind === 'tx') { executeSql(conn, r, tab.id); return; }
    var label = { insert: '插入数据', update: '更新数据', delete: '删除数据', drop: '删除对象', truncate: '清空表', alter: '修改表结构', create: '创建对象', other: '执行语句' }[kind] || '执行语句';
    var snippet = sql.length > 120 ? sql.slice(0, 120) + '…' : sql;
    OS.confirm(label, '当前为' + (r.sqlTxAuto ? '自动提交' : '手动事务') + '模式，此语句将写回数据库：<br><code class="db-confirm-sql">' + escHtml(snippet) + '</code>', function () {
      executeSql(conn, r, tab.id);
    }, '执行', kind === 'drop' || kind === 'truncate' || kind === 'delete');
  }
  // SQL 工作区事件绑定
  function openOrCreateConsole(conn, r, opts) {
    opts = opts || {};
    var t = (r.sqlTabs || []).filter(function (x) { return x.kind === 'console' && x.db === opts.db && (x.schema || '') === (opts.schema || ''); })[0];
    if (!t) {
      var hasOther = (r.sqlTabs || []).some(function (x) { return x.kind === 'console'; });
      t = newSqlTab('console', hasOther && opts.db ? ('SQL 控制台 · ' + opts.db) : 'SQL 控制台', { db: opts.db, schema: opts.schema || '', sql: opts.sql || defaultSqlEditor(conn, r, opts.db) });
      t.id = newTabId(r);
      r.sqlTabs.push(t);
    } else if (opts.sql && !t.dirty) {
      t.sql = opts.sql;
    }
    r.sqlActive = t.id;
    return t;
  }
  function openTableTab(conn, r, dbName, schemaName, tableName) {
    var exists = (r.sqlTabs || []).filter(function (x) { return x.kind === 'table' && x.db === dbName && (x.schema || '') === (schemaName || '') && x.table === tableName; })[0];
    if (exists) { r.sqlActive = exists.id; OS.render(); return; }
    var t = newSqlTab('table', tableName, { db: dbName, schema: schemaName || '', table: tableName });
    t.id = newTabId(r);
    r.sqlTabs.push(t);
    r.sqlActive = t.id;
    OS.render();
  }
  function openPanelTab(conn, r, kind) {
    var exists = (r.sqlTabs || []).filter(function (x) { return x.kind === kind; })[0];
    if (exists) { r.sqlActive = exists.id; OS.render(); return; }
    var t = newSqlTab(kind, sqlTabTitle(conn, { kind: kind }, '', '', ''));
    t.id = newTabId(r);
    r.sqlTabs.push(t);
    r.sqlActive = t.id;
    OS.render();
  }
  function loadSqlDb(conn, r, dbName) {
    var db = findSqlDb(conn, dbName);
    if (!db || db.system) return;
    if (!r.sqlLoaded[dbName]) {
      r.sqlLoaded[dbName] = true;
      r.sqlCollapsed[dbName] = false;
      if (db.schemas && db.schemas.length) r.sqlCollapsed[dbName + '/' + (db.schemas[0] && db.schemas[0].name)] = false;
      OS.toast('已加载表信息', dbName + ' · ' + sqlDbTables(conn, dbName).length + ' 张表', 'success');
    }
    r.sqlCurrentDb = dbName;
    r.sqlCurrentSchema = sqlSchemaOf(conn, dbName);
    r.sqlSel = 'db:' + dbName;
    openOrCreateConsole(conn, r, { db: dbName, schema: r.sqlCurrentSchema });
    OS.render();
  }
  function sqlNewDbDialog(conn, r) {
    OS.showInputDialog('新增数据库', '', function (v) {
      var name = v.trim();
      if (!/^[a-zA-Z_][a-zA-Z0-9_$]*$/.test(name)) { OS.toast('名称不合法', '数据库名只能包含字母、数字、下划线，且以字母或下划线开头', 'warn'); return; }
      if (findSqlDb(conn, name)) { OS.toast('数据库已存在', name, 'warn'); return; }
      var list = OS.data.db.sqlDbs[conn.type];
      if (!list) { list = OS.data.db.sqlDbs[conn.type] = []; }
      var entry = { name: name, tables: [] };
      if (conn.type === 'postgres') entry.schemas = [{ name: 'public', tables: [] }];
      list.push(entry);
      r.sqlSel = 'db:' + name;
      r.sqlCollapsed[name] = true;
      OS.toast('已创建数据库', name, 'success');
      OS.render();
    }, { label: '数据库名称', desc: '将在 ' + dbEndpointText(conn) + ' 上创建新数据库：', okLabel: '创建' });
  }
  function openSyncTab(conn, r) {
    var t = (r.sqlTabs || []).filter(function (x) { return x.kind === 'sync'; })[0];
    if (!t) {
      var dbs = sqlDbList(conn).filter(function (d) { return !d.system; });
      var src = r.sqlCurrentDb || (dbs[0] && dbs[0].name) || '';
      var target = (dbs.filter(function (d) { return d.name !== src; })[0] || dbs[0] || {}).name || '';
      t = newSqlTab('sync', '数据同步', { db: src, sync: { src: src, target: target, tables: [] } });
      t.id = newTabId(r);
      r.sqlTabs.push(t);
    }
    r.sqlActive = t.id;
    OS.render();
  }
  function bindSqlItevent(wrap, conn, r) {
    // 数据库列表
    OS.$$('[data-db-sqldb]', wrap).forEach(function (row) {
      var name = row.dataset.dbSqldb;
      row.addEventListener('click', function (e) {
        e.stopPropagation();
        if (e.target.closest('[data-db-sqldb-toggle]')) {
          if (!sqlDbIsLoaded(r, name)) return;
          r.sqlCollapsed[name] = !r.sqlCollapsed[name];
          OS.render();
          return;
        }
        r.sqlSel = 'db:' + name;
        r.sqlCurrentDb = name;
        r.sqlCurrentSchema = sqlSchemaOf(conn, name);
        var treeHost = row.closest('.db-side-tree');
        if (treeHost) OS.$$('.is-selected', treeHost).forEach(function (x) { x.classList.remove('is-selected'); });
        row.classList.add('is-selected');
        // 选中数据库属于常规操作，不弹通知
      });
      row.addEventListener('dblclick', function (e) {
        e.preventDefault(); e.stopPropagation();
        loadSqlDb(conn, r, name);
      });
      row.addEventListener('contextmenu', function (e) {
        e.preventDefault(); e.stopPropagation();
        r.sqlSel = 'db:' + name;
        OS.$$('[data-db-sqldb]', wrap).forEach(function (x) { x.classList.toggle('is-selected', x === row); });
        var db = findSqlDb(conn, name) || { name: name };
        OS.showMenu(e.clientX, e.clientY, [
          { title: name },
          { label: '加载并打开控制台', icon: 'square-terminal', run: function () { loadSqlDb(conn, r, name); } },
          { label: '在控制台查询', icon: 'search', run: function () { openOrCreateConsole(conn, r, { db: name, schema: sqlSchemaOf(conn, name), sql: 'SELECT * FROM ' + (sqlDbTables(conn, name)[0] || '') + '\nLIMIT 100;' }); OS.render(); } },
          { label: '刷新表信息', icon: 'refresh-cw', run: function () { r.sqlLoaded[name] = true; r.sqlCollapsed[name] = false; OS.toast('已刷新', name, 'info'); OS.render(); } },
          { sep: true },
          { label: '删除数据库…', icon: 'trash', disabled: !!db.system, run: function () {
            if (db.system) return;
            OS.confirm('删除数据库', '确定删除数据库 <b>' + escHtml(name) + '</b> 吗？<br>其中的 ' + sqlDbTables(conn, name).length + ' 张表将一并删除，此操作不可恢复。', function () {
              var list = OS.data.db.sqlDbs[conn.type] || [];
              OS.data.db.sqlDbs[conn.type] = list.filter(function (d) { return d.name !== name; });
              delete r.sqlLoaded[name]; delete r.sqlCollapsed[name];
              r.sqlTabs = (r.sqlTabs || []).filter(function (t) { return t.db !== name; });
              if (!r.sqlTabs.length) { r.sqlTabs = []; var nt = newSqlTab('console', 'SQL 控制台', { db: '', sql: 'SELECT 1;' }); nt.id = newTabId(r); r.sqlTabs.push(nt); }
              if (!r.sqlTabs.some(function (t) { return t.id === r.sqlActive; })) r.sqlActive = r.sqlTabs[0] ? r.sqlTabs[0].id : null;
              if (r.sqlCurrentDb === name) { r.sqlCurrentDb = ''; r.sqlCurrentSchema = ''; }
              r.sqlSel = null;
              OS.toast('已删除数据库', name, 'warn');
              OS.render();
            }, '删除数据库', true);
          } }
        ]);
      });
    });
    OS.$$('[data-db-sqschema]', wrap).forEach(function (row) {
      var key = row.dataset.dbSqschema;
      row.addEventListener('click', function (e) {
        e.stopPropagation();
        r.sqlCollapsed[key] = !r.sqlCollapsed[key];
        OS.render();
      });
    });
    OS.$$('[data-db-table-node]', wrap).forEach(function (row) {
      var dbName = row.dataset.dbTableDb, schemaName = row.dataset.dbTableSchema, tableName = row.dataset.dbTableName, path = row.dataset.dbTableNode;
      row.addEventListener('click', function (e) {
        e.stopPropagation();
        r.sqlSel = path;
        OS.$$('[data-db-table-node]', wrap).forEach(function (x) { x.classList.toggle('is-selected', x === row); });
        if (e.target.closest('[data-db-table-toggle]')) {
          r.sqlCols[path] = !r.sqlCols[path];
          OS.render();
        }
      });
      row.addEventListener('dblclick', function (e) {
        e.preventDefault(); e.stopPropagation();
        if (!sqlDbIsLoaded(r, dbName)) r.sqlLoaded[dbName] = true;
        openTableTab(conn, r, dbName, schemaName, tableName);
      });
      row.addEventListener('contextmenu', function (e) {
        e.preventDefault(); e.stopPropagation();
        r.sqlSel = path;
        var ref = sqlForTable(conn, tableName, schemaName);
        OS.showMenu(e.clientX, e.clientY, [
          { title: tableName },
          { label: '查看数据', icon: 'layout-dashboard', run: function () { openTableTab(conn, r, dbName, schemaName, tableName); } },
          { label: '在新控制台查询', icon: 'square-terminal', run: function () {
            var t = newSqlTab('console', 'SQL 控制台 · ' + dbName, { db: dbName, schema: schemaName, sql: ref });
            t.id = newTabId(r); r.sqlTabs.push(t); r.sqlActive = t.id; OS.render();
          } },
          { label: '查看列', icon: 'braces', run: function () { r.sqlCols[path] = true; OS.render(); } },
          { label: '复制表名', icon: 'copy', run: function () { OS.copyText(schemaName ? schemaName + '.' + tableName : tableName); } }
        ]);
      });
    });
    OS.$$('[data-db-sql-side-act]', wrap).forEach(function (b) {
      b.addEventListener('click', function (e) {
        e.stopPropagation();
        var act = b.dataset.dbSqlSideAct;
        if (act === 'new-db') { sqlNewDbDialog(conn, r); return; }
        if (act === 'sync') { openSyncTab(conn, r); return; }
        if (act === 'refresh') {
          if (r.sqlCurrentDb) r.sqlLoaded[r.sqlCurrentDb] = true;
          OS.toast('已刷新', '数据库对象已更新', 'info');
          OS.render();
        } else if (act === 'collapse') {
          r.sqlCollapsed = {};
          sqlDbList(conn).forEach(function (d) { if (sqlDbIsLoaded(r, d.name)) r.sqlCollapsed[d.name] = true; });
          OS.render();
        }
      });
    });
    // 顶部操作栏
    OS.$$('[data-db-sql-act]', wrap).forEach(function (b) {
      b.addEventListener('click', function (e) {
        e.stopPropagation();
        var act = b.dataset.dbSqlAct;
        if (act === 'query') {
          var tab = sqlActiveTab(r);
          if (!tab || tab.kind !== 'console') {
            tab = openOrCreateConsole(conn, r, { db: r.sqlCurrentDb || defaultDbSelection(conn).db, schema: r.sqlCurrentSchema || defaultDbSelection(conn).schema });
            OS.render();
          }
          var tabId = tab.id;
          setTimeout(function () {
            var ed = document.querySelector('[data-db-sql-editor="' + tabId + '"]');
            if (ed) { ed.focus(); var sel = window.getSelection(); var rg = document.createRange(); rg.selectNodeContents(ed); sel.removeAllRanges(); sel.addRange(rg); }
          }, 0);
        } else if (act === 'tx') {
          if (r.sqlTxAuto) {
            if (r.sqlTxActive) { OS.toast('手动事务中', '请先提交或回滚当前事务，再切换提交模式', 'warn'); return; }
            r.sqlTxAuto = false; r.sqlTxActive = false;
            OS.toast('已切换为手动提交', '后续写操作在事务中执行，需提交生效', 'info');
          } else {
            if (r.sqlTxActive) {
              r.sqlTxAuto = true; r.sqlTxActive = false;
              OS.toast('已提交事务', '已恢复自动提交模式', 'success');
            } else {
              r.sqlTxAuto = true;
              OS.toast('已恢复自动提交', '后续写操作立即生效', 'info');
            }
          }
          OS.render();
        } else if (act === 'refresh') {
          if (r.sqlCurrentDb) r.sqlLoaded[r.sqlCurrentDb] = true;
          OS.toast('已刷新', r.sqlCurrentDb ? '数据库 ' + r.sqlCurrentDb + ' 对象已更新' : '数据库列表已更新', 'info');
          OS.render();
        }
      });
    });
    // 内部标签栏
    OS.$$('[data-db-itab]', wrap).forEach(function (el) {
      el.addEventListener('click', function (e) {
        if (e.target.closest('[data-db-itab-close]')) return;
        r.sqlActive = el.dataset.dbItab;
        OS.render();
      });
    });
    OS.$$('[data-db-itab-close]', wrap).forEach(function (b) {
      b.addEventListener('click', function (e) {
        e.stopPropagation();
        var id = b.dataset.dbItabClose;
        var t = (r.sqlTabs || []).filter(function (x) { return x.id === id; })[0];
        if (!t) return;
        function close() {
          r.sqlTabs = r.sqlTabs.filter(function (x) { return x.id !== id; });
          if (r.sqlActive === id) r.sqlActive = r.sqlTabs[0] ? r.sqlTabs[0].id : null;
          OS.render();
        }
        if (t.kind === 'console' && t.dirty && t.sql) {
          OS.confirm('关闭标签页', '「' + escHtml(t.title || 'SQL 控制台') + '」中有未保存的 SQL，关闭后将丢失。', function () {
            close(); OS.toast('已关闭标签页', t.title || 'SQL 控制台', 'warn');
          }, '关闭', true);
        } else close();
      });
    });
    OS.$$('[data-db-itab-add]', wrap).forEach(function (b) {
      b.addEventListener('click', function (e) {
        e.stopPropagation();
        var rr = b.getBoundingClientRect();
        var items = [];
        items.push({ title: '添加标签页' });
        items.push({ label: 'SQL 控制台', icon: 'square-terminal', run: function () {
          var t = newSqlTab('console', 'SQL 控制台 · ' + (r.sqlCurrentDb || defaultDbSelection(conn).db), { db: r.sqlCurrentDb || defaultDbSelection(conn).db, schema: r.sqlCurrentSchema || defaultDbSelection(conn).schema, sql: defaultSqlEditor(conn, r, r.sqlCurrentDb || defaultDbSelection(conn).db) });
          t.id = newTabId(r); r.sqlTabs.push(t); r.sqlActive = t.id; OS.render();
        } });
        items.push({ label: '监控', icon: 'file-chart-column', run: function () { openPanelTab(conn, r, 'monitor'); } });
        if (sqlCanAdmin(conn)) {
          items.push({ label: '用户管理', icon: 'user', run: function () { openPanelTab(conn, r, 'users'); } });
          items.push({ label: '授权管理', icon: 'lock', run: function () { openPanelTab(conn, r, 'grants'); } });
        }
        OS.showMenu(rr.left, rr.bottom + 4, items);
      });
    });
    // 控制台：编辑器与执行
    OS.$$('[data-db-sql-editor]', wrap).forEach(function (ed) {
      var id = ed.dataset.dbSqlEditor;
      ed.addEventListener('input', function () {
        var t = (r.sqlTabs || []).filter(function (x) { return x.id === id; })[0];
        if (!t) return;
        t.sql = ed.innerText.replace(/\u00a0/g, ' ');
        if (!t.dirty) {
          t.dirty = true;
          var tabEl = wrap.querySelector('[data-db-itab="' + id + '"]');
          if (tabEl && !tabEl.querySelector('.db-itab-dot')) {
            var dot = document.createElement('span'); dot.className = 'db-itab-dot'; dot.title = '有未保存的更改';
            tabEl.insertBefore(dot, tabEl.querySelector('.db-itab-close'));
          }
        }
      });
      ed.addEventListener('keydown', function (e) {
        if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
          e.preventDefault();
          var t = (r.sqlTabs || []).filter(function (x) { return x.id === id; })[0];
          if (!t) return;
          t.sql = ed.innerText.replace(/\u00a0/g, ' ').trim();
          sqlConfirmWrite(conn, r, t, t.sql);
          return;
        }
        if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
          if (ed.innerText.indexOf('\n') >= 0) return;
          var t2 = (r.sqlTabs || []).filter(function (x) { return x.id === id; })[0];
          if (!t2 || !t2.sqlHistory || !t2.sqlHistory.length) return;
          e.preventDefault();
          if (t2.sqlHistIdx == null) t2.sqlHistIdx = t2.sqlHistory.length;
          if (e.key === 'ArrowUp') t2.sqlHistIdx = Math.max(0, t2.sqlHistIdx - 1); else t2.sqlHistIdx = Math.min(t2.sqlHistory.length, t2.sqlHistIdx + 1);
          t2.sql = t2.sqlHistIdx >= t2.sqlHistory.length ? '' : t2.sqlHistory[t2.sqlHistIdx];
          ed.innerText = t2.sql;
        }
      });
    });
    OS.$$('[data-db-run]', wrap).forEach(function (b) {
      b.addEventListener('click', function () {
        var t = (r.sqlTabs || []).filter(function (x) { return x.id === b.dataset.dbRun; })[0];
        if (!t) return;
        var ed = wrap.querySelector('[data-db-sql-editor="' + t.id + '"]');
        if (ed) t.sql = ed.innerText.replace(/\u00a0/g, ' ').trim();
        sqlConfirmWrite(conn, r, t, (t.sql || '').trim());
      });
    });
    OS.$$('[data-db-copy-result]', wrap).forEach(function (b) {
      b.addEventListener('click', function () {
        var t = (r.sqlTabs || []).filter(function (x) { return x.id === b.dataset.dbCopyResult; })[0];
        if (!t || !t.result) { OS.toast('复制结果', '当前没有可复制的结果', 'warn'); return; }
        var text = '';
        if (t.result.kind === 'table') {
          text = [t.result.cols.map(function (c) { return c.name; }).join('\t')].concat(t.result.rows.map(function (row) { return row.join('\t'); })).join('\n');
        } else text = (t.result.label || '') + ' · ' + t.result.rows + ' 行受影响';
        OS.copyText(text);
      });
    });
    bindSqlResizer(wrap, r);
    bindSqlResultHResizer(wrap, r);
    // 表数据标签：在控制台查询
    OS.$$('[data-db-table-open-sql]', wrap).forEach(function (b) {
      b.addEventListener('click', function () {
        var t = (r.sqlTabs || []).filter(function (x) { return x.id === b.dataset.dbTableOpenSql; })[0];
        if (!t) return;
        var sql = sqlForTable(conn, t.table, t.schema);
        var c = openOrCreateConsole(conn, r, { db: t.db, schema: t.schema, sql: sql });
        c.sql = sql;
        OS.render();
      });
    });
    // 管理员面板事件
    OS.$$('[data-db-monitor-refresh]', wrap).forEach(function (b) {
      b.addEventListener('click', function () { OS.toast('已刷新', '监控数据已更新', 'info'); OS.render(); });
    });
    OS.$$('[data-db-user]', wrap).forEach(function (row) {
      row.addEventListener('click', function () {
        r.sqlUsersSel = row.dataset.dbUser;
        OS.$$('[data-db-user]', wrap).forEach(function (x) { x.classList.toggle('is-selected', x === row); });
      });
    });
    OS.$$('[data-db-user-lock]', wrap).forEach(function (b) {
      b.addEventListener('click', function (e) {
        e.stopPropagation();
        var key = b.dataset.dbUserLock;
        var users = OS.data.db.sqlMeta[conn.type].users || [];
        var u = users.filter(function (x) { return x.user + '@' + x.host === key; })[0];
        if (!u) return;
        if (!u.locked) {
          OS.confirm('锁定用户', '确定锁定用户 <b>' + escHtml(u.user + '@' + u.host) + '</b> 吗？锁定后该用户将无法建立新连接。', function () { u.locked = true; OS.toast('已锁定用户', u.user + '@' + u.host, 'warn'); OS.render(); }, '锁定', true);
        } else { u.locked = false; OS.toast('已解锁用户', u.user + '@' + u.host, 'success'); OS.render(); }
      });
    });
    OS.$$('[data-db-user-reset]', wrap).forEach(function (b) {
      b.addEventListener('click', function (e) {
        e.stopPropagation();
        var key = b.dataset.dbUserReset;
        OS.showInputDialog('修改密码', '', function (v) {
          if (v.length < 6) { OS.toast('密码过短', '至少 6 个字符', 'warn'); return; }
          OS.toast('密码已更新', key + ' · 仅以加密方式保存', 'success');
        }, { label: '新密码', desc: '为用户 ' + key + ' 设置新密码：', okLabel: '更新密码' });
      });
    });
    var newUserBtn = wrap.querySelector('[data-db-user-new]');
    if (newUserBtn) newUserBtn.addEventListener('click', function () {
      var html = '<div class="dialog dialog-sm db-mini-dialog" role="dialog" aria-modal="true">' +
        '<div class="dialog-head"><h2>新建用户</h2><button class="icon-btn" data-close="1" aria-label="关闭对话框">' + OS.icon('close', 'ico-sm') + '</button></div>' +
        '<div class="dialog-body conn-form">' +
          fld('用户名', '<input class="input" id="du-name" placeholder="如 report" autocomplete="off" spellcheck="false">') +
          fld('允许主机', '<input class="input" id="du-host" value="%" placeholder="% 或 10.0.1.%" autocomplete="off" spellcheck="false">') +
          fld('密码', '<input class="input" id="du-pass" type="password" placeholder="至少 6 个字符" autocomplete="new-password">') +
        '</div>' +
        '<div class="dialog-foot"><button class="btn btn-ghost" data-close="1">取消</button><button class="btn btn-primary" id="du-ok">创建</button></div></div>';
      var ov = OS.openOverlay('db-mini', html);
      ov.querySelector('#du-ok').addEventListener('click', function () {
        var nm = ov.querySelector('#du-name').value.trim(), hs = ov.querySelector('#du-host').value.trim() || '%', pw = ov.querySelector('#du-pass').value;
        if (!/^[a-zA-Z_][a-zA-Z0-9_]*$/.test(nm)) { OS.toast('无法创建用户', '用户名只能包含字母、数字、下划线', 'warn'); ov.querySelector('#du-name').focus(); return; }
        if (pw.length < 6) { OS.toast('无法创建用户', '密码至少 6 个字符', 'warn'); ov.querySelector('#du-pass').focus(); return; }
        var users = OS.data.db.sqlMeta[conn.type].users;
        if (users.some(function (u) { return u.user === nm && u.host === hs; })) { OS.toast('用户已存在', nm + '@' + hs, 'warn'); return; }
        users.push({ user: nm, host: hs, plugin: conn.type === 'oracle' ? '口令认证' : 'caching_sha2_password', locked: false, grants: 0, created: '2026-12-30' });
        OS.closeOverlays();
        OS.toast('已创建用户', nm + '@' + hs, 'success');
        OS.render();
      });
      setTimeout(function () { var n = ov.querySelector('#du-name'); if (n) n.focus(); }, 0);
    });
    OS.$$('[data-db-grant-clear]', wrap).forEach(function (b) {
      b.addEventListener('click', function () { r.sqlGrantUser = ''; OS.render(); });
    });
    OS.$$('[data-db-grant-revoke]', wrap).forEach(function (b) {
      b.addEventListener('click', function () {
        var key = b.dataset.dbGrantRevoke;
        var parts = key.split('|');
        var ukey = parts[0], scope = parts[1], idx = +parts[2];
        var meta = OS.data.db.sqlMeta[conn.type];
        var g = meta.grants[idx];
        if (!g) return;
        var all = meta.grants[idx];
        function done() {
          OS.data.db.sqlMeta[conn.type].grants = meta.grants.filter(function (x, i) { return !(i === idx && x.user + '@' + x.host === ukey && x.scope === scope); });
          OS.toast('已撤销授权', ukey + ' · ' + scope, 'warn');
          OS.render();
        }
        if (/ALL PRIVILEGES/i.test(all.privileges)) {
          OS.confirm('撤销授权', '确定撤销 <b>' + escHtml(ukey) + '</b> 在 <code>' + escHtml(scope) + '</code> 上的 <b>ALL PRIVILEGES</b> 吗？此操作立即生效。', done, '撤销授权', true);
        } else done();
      });
    });
    var addGrantBtn = wrap.querySelector('[data-db-grant-add]');
    if (addGrantBtn) addGrantBtn.addEventListener('click', function () {
      var meta = OS.data.db.sqlMeta[conn.type];
      var uopts = (meta.users || []).map(function (u) { return '<option value="' + escHtml(u.user + '@' + u.host) + '">' + escHtml(u.user + '@' + u.host) + '</option>'; }).join('');
      var allScopes = [];
      sqlDbList(conn).forEach(function (d) {
        if (d.system) return;
        if (d.schemas) d.schemas.forEach(function (s) { allScopes.push(d.name + '.' + s.name); });
        else allScopes.push(conn.type === 'oracle' ? d.name : d.name + '.*');
      });
      var scopts = allScopes.map(function (s) { return '<option value="' + escHtml(s) + '">' + escHtml(s) + '</option>'; }).join('');
      var privList = ['SELECT', 'INSERT', 'UPDATE', 'DELETE', 'CREATE', 'DROP', 'ALTER', 'INDEX', 'ALL PRIVILEGES'];
      var prChecks = privList.map(function (p) { return '<label class="conn-check"><input type="checkbox" data-dg-priv value="' + p + '"' + (p === 'SELECT' ? ' checked' : '') + '><span>' + p + '</span></label>'; }).join('');
      var html = '<div class="dialog conn-dialog db-grant-dialog" role="dialog" aria-modal="true">' +
        '<div class="dialog-head"><h2>新增授权</h2><button class="icon-btn" data-close="1" aria-label="关闭对话框">' + OS.icon('close', 'ico-sm') + '</button></div>' +
        '<div class="dialog-body conn-form">' +
          '<div class="conn-form-grid conn-form-grid-2">' +
            fld('用户', '<select class="input" id="dg-user">' + uopts + '</select>') +
            fld('作用域', '<select class="input" id="dg-scope">' + scopts + '</select>') +
          '</div>' +
          '<div class="conn-form-grid"><div class="conn-field"><span class="conn-field-label">权限</span><div class="conn-check-row db-grant-priv-grid">' + prChecks + '</div></div></div>' +
          '<div class="conn-check-row"><label class="conn-check"><input type="checkbox" id="dg-grant" ><span>允许该用户转授这些权限（WITH GRANT OPTION）</span></label></div>' +
        '</div>' +
        '<div class="dialog-foot"><button class="btn btn-ghost" data-close="1">取消</button><button class="btn btn-primary" id="dg-ok">授权</button></div></div>';
      var ov = OS.openOverlay('db-mini', html);
      ov.querySelector('#dg-ok').addEventListener('click', function () {
        var ukey = ov.querySelector('#dg-user').value;
        var scope = ov.querySelector('#dg-scope').value;
        var privs = OS.$$('[data-dg-priv]', ov).filter(function (c) { return c.checked; }).map(function (c) { return c.value; });
        if (!privs.length) { OS.toast('无法授权', '至少选择一项权限', 'warn'); return; }
        var parts = ukey.split('@');
        meta.grants.push({ user: parts[0], host: parts[1], scope: scope, privileges: privs.join(', '), grantable: ov.querySelector('#dg-grant').checked });
        var u = (meta.users || []).filter(function (x) { return x.user + '@' + x.host === ukey; })[0];
        if (u) u.grants = (u.grants || 0) + 1;
        OS.closeOverlays();
        OS.toast('已新增授权', ukey + ' · ' + scope + ' · ' + privs.join(', '), 'success');
        OS.render();
      });
    });
    // 数据同步交互
    var syncTabFor = function () { var t = (r.sqlTabs || []).filter(function (x) { return x.kind === 'sync'; })[0]; return t; };
    var syncSrc = wrap.querySelector('#db-sync-src');
    if (syncSrc) syncSrc.addEventListener('change', function () {
      var t = syncTabFor(); if (!t) return;
      t.sync.src = syncSrc.value; t.sync.tables = []; t.sync.run = null; OS.render();
    });
    var syncTarget = wrap.querySelector('#db-sync-target');
    if (syncTarget) syncTarget.addEventListener('change', function () {
      var t = syncTabFor(); if (!t) return;
      t.sync.target = syncTarget.value; OS.render();
    });
    OS.$$('[data-db-sync-table]', wrap).forEach(function (c) {
      c.addEventListener('change', function () {
        var t = syncTabFor(); if (!t) return;
        var tb = c.dataset.dbSyncTable;
        t.sync.tables = t.sync.tables || [];
        var i = t.sync.tables.indexOf(tb);
        if (c.checked && i < 0) t.sync.tables.push(tb);
        if (!c.checked && i >= 0) t.sync.tables.splice(i, 1);
        OS.render();
      });
    });
    var syncRun = wrap.querySelector('[data-db-sync-run]');
    if (syncRun) syncRun.addEventListener('click', function () {
      var t = syncTabFor(); if (!t) return;
      var s = t.sync;
      if (!s.tables || !s.tables.length) { OS.toast('无法同步', '请选择要同步的表', 'warn'); return; }
      if (s.src === s.target) { OS.toast('无法同步', '源数据库与目标数据库不能相同', 'warn'); return; }
      var targetDb = findSqlDb(conn, s.target);
      if (!targetDb) return;
      var total = 0;
      var detail = s.tables.map(function (tb) {
        var def = sqlTableDefs()[tb];
        var n = def ? def.rows.length : 0;
        total += n;
        if (targetDb.schemas) {
          var sch = targetDb.schemas[0] || (targetDb.schemas[0] = { name: 'public', tables: [] });
          if (sch.tables.indexOf(tb) < 0) sch.tables.push(tb);
          return { from: s.src + '.' + tb, to: s.target + '.' + sch.name + '.' + tb, rows: n };
        }
        if (!targetDb.tables) targetDb.tables = [];
        if (targetDb.tables.indexOf(tb) < 0) targetDb.tables.push(tb);
        return { from: s.src + '.' + tb, to: s.target + '.' + tb, rows: n };
      });
      s.run = { target: s.target, tables: s.tables.length, rows: total, ms: 120 + total * 18, detail: detail };
      r.sqlLoaded[s.target] = true;
      OS.toast('同步完成', '已同步 ' + s.tables.length + ' 张表到 ' + s.target, 'success');
      OS.render();
    });
  }
  function bindSqlResizer(wrap, r) {
    var rz = wrap.querySelector('#db-resizer');
    var side = wrap.querySelector('#db-side');
    if (!rz || !side) return;
    rz.addEventListener('mousedown', function (e) {
      e.preventDefault();
      var body = rz.parentNode;
      var rect = body.getBoundingClientRect();
      rz.classList.add('is-dragging');
      document.body.style.cursor = 'col-resize';
      document.body.style.userSelect = 'none';
      function move(ev) {
        var w = Math.max(160, Math.min(rect.width - 360, ev.clientX - rect.left));
        r.sideWidth = w;
        side.style.width = w + 'px';
      }
      function up() {
        rz.classList.remove('is-dragging');
        document.body.style.cursor = '';
        document.body.style.userSelect = '';
        document.removeEventListener('mousemove', move);
        document.removeEventListener('mouseup', up);
      }
      document.addEventListener('mousemove', move);
      document.addEventListener('mouseup', up);
    });
    rz.addEventListener('dblclick', function (e) { e.preventDefault(); r.sideWidth = 230; side.style.width = '230px'; });
  }
  function bindSqlResultHResizer(wrap, r) {
    var hz = wrap.querySelector('#db-sql-resizer');
    var edWrap = wrap.querySelector('.db-editor-wrap');
    if (!hz || !edWrap) return;
    hz.addEventListener('mousedown', function (e) {
      e.preventDefault();
      var main = hz.parentNode;
      var rect = main.getBoundingClientRect();
      var top = edWrap.getBoundingClientRect().top;
      hz.classList.add('is-dragging');
      document.body.style.cursor = 'row-resize';
      document.body.style.userSelect = 'none';
      function move(ev) {
        var h = Math.max(72, Math.min(rect.bottom - top - 120, ev.clientY - top));
        r.editorH = h;
        edWrap.style.height = h + 'px';
      }
      function up() {
        hz.classList.remove('is-dragging');
        document.body.style.cursor = '';
        document.body.style.userSelect = '';
        document.removeEventListener('mousemove', move);
        document.removeEventListener('mouseup', up);
      }
      document.addEventListener('mousemove', move);
      document.addEventListener('mouseup', up);
    });
    hz.addEventListener('dblclick', function (e) { e.preventDefault(); r.editorH = 150; edWrap.style.height = '150px'; });
  }
  function bindSqlWork(conn, r, wrap) {
    bindRetry(wrap);
    bindSqlItevent(wrap, conn, r);
  }

  // ===== Redis：DB / 键树 + 键详情 =====
  function redisKeyDetailHtml(k) {
    var body = '';
    if (k.type === 'string') {
      body = '<div class="db-detail-section"><div class="db-detail-label">值</div><pre class="db-code-box">' + escHtml(k.value) + '</pre></div>';
    } else if (k.type === 'hash') {
      body = '<div class="db-detail-section"><div class="db-detail-label">字段</div><table class="grid-table db-detail-table"><thead><tr><th>Field</th><th>Value</th></tr></thead><tbody>' +
        (k.fields || []).map(function (x) { return '<tr><td>' + escHtml(x[0]) + '</td><td>' + escHtml(x[1]) + '</td></tr>'; }).join('') + '</tbody></table></div>';
    } else if (k.type === 'list') {
      body = '<div class="db-detail-section"><div class="db-detail-label">元素</div><table class="grid-table db-detail-table"><thead><tr><th>Index</th><th>Value</th></tr></thead><tbody>' +
        (k.items || []).map(function (x, i) { return '<tr><td>' + i + '</td><td>' + escHtml(x) + '</td></tr>'; }).join('') + '</tbody></table></div>';
    } else if (k.type === 'set') {
      body = '<div class="db-detail-section"><div class="db-detail-label">成员</div><table class="grid-table db-detail-table"><thead><tr><th>Member</th></tr></thead><tbody>' +
        (k.members || []).map(function (x) { return '<tr><td>' + escHtml(x) + '</td></tr>'; }).join('') + '</tbody></table></div>';
    } else if (k.type === 'zset') {
      body = '<div class="db-detail-section"><div class="db-detail-label">成员与分数</div><table class="grid-table db-detail-table"><thead><tr><th>Member</th><th>Score</th></tr></thead><tbody>' +
        (k.members || []).map(function (x) { return '<tr><td>' + escHtml(x[0]) + '</td><td>' + escHtml(x[1]) + '</td></tr>'; }).join('') + '</tbody></table></div>';
    }
    return '<div class="db-detail"><div class="db-detail-body">' + body + '</div></div>';
  }
  function redisTreeHtml(r, sc, dbs) {
    return dbs.map(function (db) {
      var collapsed = !!r.redisCollapsed['db' + db.index];
      var visible = sc === 'empty' ? [] : (db.keys || []);
      var indent0 = OS.treeIndent ? OS.treeIndent(0) : 2;
      var indent1 = OS.treeIndent ? OS.treeIndent(1) : 14;
      var dbSel = r.redisDb === db.index && !r.redisKey;
      var html = '<div class="conn-grp' + (collapsed ? ' is-collapsed' : '') + '">' +
        '<button class="tree-row tree-dir conn-grp-row' + (collapsed ? '' : ' is-open') + (dbSel ? ' is-selected' : '') + '" data-db-redis-db="' + db.index + '" style="padding-left:' + indent0 + 'px">' +
        '<span class="tree-arrow' + (collapsed ? '' : ' is-open') + '" data-db-redis-toggle="1">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
        '<span class="tree-ico">' + OS.icon('database', 'ico-sm') + '</span>' +
        '<span class="name conn-grp-name">DB ' + db.index + '</span><span class="conn-grp-count">' + visible.length + '</span></button>' +
        (collapsed ? '' : '<div class="conn-grp-children">' + visible.map(function (k) {
          var sel = r.redisDb === db.index && r.redisKey === k.key;
          return '<button class="tree-row db-tree-row' + (sel ? ' is-selected' : '') + '" data-db-redis-key="' + escHtml(k.key) + '" data-db-redis-dbindex="' + db.index + '" style="padding-left:' + indent1 + 'px" title="' + escHtml(k.key + ' · ' + k.type) + '">' +
            '<span class="tree-arrow is-leaf">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
            '<span class="tree-ico">' + OS.icon('file-key', 'ico-sm') + '</span>' +
            '<span class="name">' + escHtml(k.key) + '</span><span class="db-tree-meta">' + escHtml(k.type) + '</span></button>';
        }).join('') + '</div>') + '</div>';
      return html;
    }).join('');
  }
  function redisWorkHtml(conn, r) {
    var sc = OS.state.scenario.db || 'normal';
    var dbs = redisDbs();
    if (!dbs.some(function (d) { return d.index === r.redisDb; })) r.redisDb = dbs.length ? dbs[0].index : (conn.dbIndex != null ? conn.dbIndex : 0);
    var currentDb = dbs.filter(function (d) { return d.index === r.redisDb; })[0] || { index: r.redisDb, keys: [] };
    var keys = sc === 'empty' ? [] : (currentDb.keys || []);
    if (r.redisKey && !keys.some(function (k) { return k.key === r.redisKey; })) r.redisKey = null;
    if (sc === 'empty') r.redisKey = null;
    var selKey = keys.filter(function (k) { return k.key === r.redisKey; })[0] || null;
    var sideWidth = r.sideWidth || 268;
    var side = '<div class="db-side" id="db-side" style="width:' + sideWidth + 'px">' +
      '<div class="db-side-toolbar"><span class="db-side-title">' + OS.icon('file-key', 'ico-sm') + '<span>键</span></span><span class="grow"></span>' +
        '<button class="icon-btn" data-db-side-act="collapse" title="折叠全部 DB" aria-label="折叠全部 DB">' + OS.icon('list-collapse', 'ico-sm') + '</button>' +
        '<button class="icon-btn" data-db-side-act="refresh" title="刷新" aria-label="刷新">' + OS.icon('refresh-cw', 'ico-sm') + '</button></div>' +
      '<div class="db-side-tree" role="tree" aria-label="Redis 键">' + redisTreeHtml(r, sc, dbs) + '</div>' +
      '<div class="db-side-foot"><span>DB ' + r.redisDb + ' · ' + keys.length + ' 个键</span><span class="db-side-foot-right">' + dbs.length + ' 个 DB</span></div>' +
      '</div>';
    var right = '';
    if (selKey && sc !== 'loading' && sc !== 'error') {
      var ttlText = selKey.ttl < 0 ? '永久' : 'TTL ' + selKey.ttl + ' 秒';
      right = '<div class="db-bar">' +
          '<span class="db-bar-title">' + OS.icon('file-key', 'ico-sm') + '<span class="db-bar-key">' + escHtml(selKey.key) + '</span></span>' +
          '<span class="db-chip">' + escHtml(selKey.type) + '</span>' +
          '<span class="db-chip">' + escHtml(ttlText) + '</span>' +
          '<span class="db-chip">' + fmtBytes(selKey.bytes) + '</span>' +
          '<span class="grow"></span>' +
          '<button class="icon-btn" data-db-copy-key="1" title="复制键名" aria-label="复制键名">' + OS.icon('copy', 'ico-sm') + '</button>' +
          '<button class="icon-btn" data-db-redis-del="1" title="删除键" aria-label="删除键">' + OS.icon('trash', 'ico-sm') + '</button>' +
        '</div>' + redisKeyDetailHtml(selKey);
    } else if (sc === 'loading') {
      right = '<div class="db-bar"><span class="db-bar-title">' + OS.icon('file-key', 'ico-sm') + '<span>键详情</span></span></div>' + dbStateHtml({ spinner: true, title: '正在读取键…' });
    } else if (sc === 'error') {
      right = '<div class="db-bar"><span class="db-bar-title">' + OS.icon('file-key', 'ico-sm') + '<span>键详情</span></span></div>' +
        dbStateHtml({ err: true, icon: 'triangle-alert', title: '读取失败', desc: 'ERR connection reset by peer', retry: true });
    } else if (sc === 'empty') {
      right = '<div class="db-bar"><span class="db-bar-title">' + OS.icon('file-key', 'ico-sm') + '<span>键详情</span></span></div>' +
        dbStateHtml({ icon: 'file-key', title: '当前 DB 没有键', desc: '切换到其它 DB 或写入新键后在这里查看。' });
    } else {
      right = '<div class="db-bar"><span class="db-bar-title">' + OS.icon('file-key', 'ico-sm') + '<span>键详情</span></span></div>' +
        dbStateHtml({ icon: 'file-key', title: '选择左侧键查看详情', desc: '支持 string / hash / list / set / zset 的只读查看与删除。' });
    }
    return '<div class="db-work-body">' + side +
      '<div class="db-resizer" id="db-resizer" role="separator" aria-orientation="vertical" title="拖动调整键树宽度，双击恢复默认"></div>' +
      '<div class="db-main">' + right + '</div></div>';
  }
  function bindRedisWork(conn, r, wrap) {
    bindRetry(wrap);
    OS.$$('[data-db-redis-db]', wrap).forEach(function (row) {
      row.addEventListener('click', function (e) {
        e.stopPropagation();
        var idx = +row.dataset.dbRedisDb;
        if (e.target.closest('[data-db-redis-toggle]')) {
          r.redisCollapsed['db' + idx] = !r.redisCollapsed['db' + idx];
          OS.render();
          return;
        }
        r.redisDb = idx;
        r.redisKey = null;
        OS.render();
      });
    });
    OS.$$('[data-db-redis-key]', wrap).forEach(function (row) {
      row.addEventListener('click', function (e) {
        e.stopPropagation();
        r.redisDb = +row.dataset.dbRedisDbindex;
        r.redisKey = row.dataset.dbRedisKey;
        OS.render();
      });
    });
    var copyKey = wrap.querySelector('[data-db-copy-key]');
    if (copyKey) copyKey.addEventListener('click', function () { if (r.redisKey) OS.copyText(r.redisKey); });
    var delKey = wrap.querySelector('[data-db-redis-del]');
    if (delKey) delKey.addEventListener('click', function () {
      if (!r.redisKey) return;
      var dbIdx = r.redisDb, keyName = r.redisKey;
      OS.confirm('删除键', '确定从 DB ' + dbIdx + ' 删除键 <b>' + escHtml(keyName) + '</b> 吗？此操作不可恢复。', function () {
        var db = redisDbs().filter(function (d) { return d.index === dbIdx; })[0];
        if (db) db.keys = (db.keys || []).filter(function (k) { return k.key !== keyName; });
        r.redisKey = null;
        OS.toast('已删除键', keyName, 'warn');
        OS.render();
      }, '删除', true);
    });
    OS.$$('[data-db-side-act]', wrap).forEach(function (b) {
      b.addEventListener('click', function (e) {
        e.stopPropagation();
        var act = b.dataset.dbSideAct;
        if (act === 'refresh') { OS.toast('已刷新', 'Redis 键列表已更新', 'info'); OS.render(); }
        else if (act === 'collapse') {
          redisDbs().forEach(function (d) { r.redisCollapsed['db' + d.index] = true; });
          r.redisCollapsed['db' + r.redisDb] = false;
          OS.render();
        }
      });
    });
  }

  // ===== ETCD：前缀树 + 值编辑 =====
  function buildEtcdTree(keys) {
    var root = { children: [] };
    keys.forEach(function (k) {
      var parts = String(k.key || '').split('/').filter(Boolean);
      var cur = root;
      parts.forEach(function (p, i) {
        var last = i === parts.length - 1;
        var found = cur.children.filter(function (c) { return c.name === p; })[0];
        if (!found) {
          if (last) found = { name: p, type: 'key', key: k.key, data: k };
          else found = { name: p, type: 'dir', path: parts.slice(0, i + 1).join('/'), children: [] };
          cur.children.push(found);
        }
        if (!last) cur = found;
      });
    });
    return root.children;
  }
  function etcdCountKeys(node) {
    if (node.type === 'key') return 1;
    return (node.children || []).reduce(function (a, c) { return a + etcdCountKeys(c); }, 0);
  }
  function etcdTreeHtml(r, keys) {
    var nodes = buildEtcdTree(keys);
    function renderNode(n, depth) {
      var indent = OS.treeIndent ? OS.treeIndent(depth) : (2 + depth * 12);
      if (n.type === 'dir') {
        var collapsed = !!r.etcdCollapsed[n.path];
        return '<div class="conn-grp' + (collapsed ? ' is-collapsed' : '') + '">' +
          '<button class="tree-row tree-dir conn-grp-row' + (collapsed ? '' : ' is-open') + '" data-db-etcd-dir="' + escHtml(n.path) + '" style="padding-left:' + indent + 'px">' +
          '<span class="tree-arrow' + (collapsed ? '' : ' is-open') + '">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
          '<span class="tree-ico">' + OS.folderIcon('normal') + '</span>' +
          '<span class="name conn-grp-name">' + escHtml(n.name) + '</span><span class="conn-grp-count">' + etcdCountKeys(n) + '</span></button>' +
          (collapsed ? '' : '<div class="conn-grp-children">' + (n.children || []).map(function (c) { return renderNode(c, depth + 1); }).join('') + '</div>') + '</div>';
      }
      var sel = r.etcdKey === n.key;
      return '<button class="tree-row db-tree-row' + (sel ? ' is-selected' : '') + '" data-db-etcd-key="' + escHtml(n.key) + '" style="padding-left:' + indent + 'px" title="' + escHtml(n.key) + '">' +
        '<span class="tree-arrow is-leaf">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
        '<span class="tree-ico">' + OS.icon('file-key', 'ico-sm') + '</span>' +
        '<span class="name">' + escHtml(n.name) + '</span></button>';
    }
    return nodes.map(function (n) { return renderNode(n, 0); }).join('');
  }
  function etcdWorkHtml(conn, r) {
    var sc = OS.state.scenario.db || 'normal';
    var all = etcdKeys();
    var visible = sc === 'empty' ? [] : all;
    if (r.etcdKey && !visible.some(function (k) { return k.key === r.etcdKey; })) r.etcdKey = null;
    if (sc === 'empty') r.etcdKey = null;
    var sel = visible.filter(function (k) { return k.key === r.etcdKey; })[0] || null;
    var sideWidth = r.sideWidth || 268;
    var side = '<div class="db-side" id="db-side" style="width:' + sideWidth + 'px">' +
      '<div class="db-side-toolbar"><span class="db-side-title">' + OS.icon('file-key', 'ico-sm') + '<span>键</span></span><span class="grow"></span>' +
        '<button class="icon-btn" data-db-side-act="collapse" title="折叠全部" aria-label="折叠全部">' + OS.icon('list-collapse', 'ico-sm') + '</button>' +
        '<button class="icon-btn" data-db-side-act="refresh" title="刷新" aria-label="刷新">' + OS.icon('refresh-cw', 'ico-sm') + '</button></div>' +
      '<div class="db-side-tree" role="tree" aria-label="ETCD 键">' + etcdTreeHtml(r, visible) + '</div>' +
      '<div class="db-side-foot"><span>' + visible.length + ' 个键</span><span class="db-side-foot-right" title="' + escHtml(conn.endpoints || '') + '">' + escHtml(hostOnly(conn.endpoints) || 'etcd') + '</span></div>' +
      '</div>';
    var right = '';
    if (sel) {
      var revText = 'Rev ' + sel.modRev, verText = 'v' + sel.version;
      var leaseText = sel.lease ? (sel.lease + (sel.leaseTtl ? ' · ' + sel.leaseTtl + 's' : '')) : '无租约';
      right = '<div class="db-bar">' +
        '<span class="db-bar-title">' + OS.icon('file-key', 'ico-sm') + '<span class="db-bar-key" title="' + escHtml(sel.key) + '">' + escHtml(sel.key) + '</span></span>' +
        '<span class="db-chip">' + escHtml(revText) + '</span><span class="db-chip">' + escHtml(verText) + '</span><span class="db-chip" title="租约">' + escHtml(leaseText) + '</span>' +
        '<span class="grow"></span>' +
        '<button class="btn btn-ghost btn-sm" data-db-etcd-del="1">' + OS.icon('trash', 'ico-sm') + '删除</button>' +
        '<button class="btn btn-primary btn-sm" data-db-etcd-save="1">保存</button>' +
        '</div>';
      var draft = r.etcdDraft[sel.key] != null ? r.etcdDraft[sel.key] : sel.value;
      right += '<div class="db-kv-body">' +
        '<div class="db-meta-grid">' +
          metaItem('创建版本', '#' + sel.createRev) +
          metaItem('修改版本', '#' + sel.modRev) +
          metaItem('版本号', 'v' + sel.version) +
          metaItem('租约', sel.lease ? (sel.lease + (sel.leaseTtl != null ? ' · ' + sel.leaseTtl + 's' : '')) : '无') +
        '</div>' +
        '<div class="db-detail-section"><div class="db-detail-label">值</div>' +
          '<textarea class="db-textarea" id="db-etcd-value" spellcheck="false">' + escHtml(draft) + '</textarea></div>' +
        '</div>';
    } else if (sc === 'loading') {
      right = '<div class="db-bar"><span class="db-bar-title">' + OS.icon('file-key', 'ico-sm') + '<span>键值详情</span></span></div>' + dbStateHtml({ spinner: true, title: '正在读取键…' });
    } else if (sc === 'error') {
      right = '<div class="db-bar"><span class="db-bar-title">' + OS.icon('file-key', 'ico-sm') + '<span>键值详情</span></span></div>' +
        dbStateHtml({ err: true, icon: 'triangle-alert', title: '读取失败', desc: 'context deadline exceeded', retry: true });
    } else if (sc === 'empty') {
      right = '<div class="db-bar"><span class="db-bar-title">' + OS.icon('file-key', 'ico-sm') + '<span>键值详情</span></span></div>' +
        dbStateHtml({ icon: 'file-key', title: '没有键', desc: '当前 ETCD 中还没有键，创建后在这里查看与编辑值。' });
    } else {
      right = '<div class="db-bar"><span class="db-bar-title">' + OS.icon('file-key', 'ico-sm') + '<span>键值详情</span></span></div>' +
        dbStateHtml({ icon: 'file-key', title: '选择左侧键查看值', desc: '支持查看版本、租约信息并编辑键值。' });
    }
    return '<div class="db-work-body">' + side +
      '<div class="db-resizer" id="db-resizer" role="separator" aria-orientation="vertical" title="拖动调整键树宽度，双击恢复默认"></div>' +
      '<div class="db-main">' + right + '</div></div>';
  }
  function bindEtcdWork(conn, r, wrap) {
    bindRetry(wrap);
    OS.$$('[data-db-etcd-dir]', wrap).forEach(function (row) {
      row.addEventListener('click', function (e) {
        e.stopPropagation();
        var p = row.dataset.dbEtcdDir;
        r.etcdCollapsed[p] = !r.etcdCollapsed[p];
        OS.render();
      });
    });
    OS.$$('[data-db-etcd-key]', wrap).forEach(function (row) {
      row.addEventListener('click', function (e) {
        e.stopPropagation();
        r.etcdKey = row.dataset.dbEtcdKey;
        OS.render();
      });
    });
    var ta = wrap.querySelector('#db-etcd-value');
    if (ta) {
      ta.addEventListener('input', function () { if (r.etcdKey) r.etcdDraft[r.etcdKey] = ta.value; });
    }
    var save = wrap.querySelector('[data-db-etcd-save]');
    if (save) save.addEventListener('click', function () {
      if (!r.etcdKey) return;
      var key = r.etcdKey;
      var val = ta ? ta.value : (r.etcdDraft[key] != null ? r.etcdDraft[key] : '');
      var item = etcdKeys().filter(function (k) { return k.key === key; })[0];
      if (!item) return;
      item.value = val;
      item.modRev = (item.modRev || 0) + 1;
      item.version = (item.version || 1) + 1;
      item.bytes = val.length;
      delete r.etcdDraft[key];
      OS.toast('已保存', key, 'success');
      OS.render();
    });
    var del = wrap.querySelector('[data-db-etcd-del]');
    if (del) del.addEventListener('click', function () {
      if (!r.etcdKey) return;
      var key = r.etcdKey;
      OS.confirm('删除键', '确定删除键 <b>' + escHtml(key) + '</b> 吗？此操作不可恢复。', function () {
        var list = OS.data.db.etcd.keys;
        OS.data.db.etcd.keys = list.filter(function (k) { return k.key !== key; });
        delete r.etcdDraft[key];
        r.etcdKey = null;
        OS.toast('已删除键', key, 'warn');
        OS.render();
      }, '删除', true);
    });
    OS.$$('[data-db-side-act]', wrap).forEach(function (b) {
      b.addEventListener('click', function (e) {
        e.stopPropagation();
        var act = b.dataset.dbSideAct;
        if (act === 'refresh') { OS.toast('已刷新', 'ETCD 键列表已更新', 'info'); OS.render(); }
        else if (act === 'collapse') {
          var keys = etcdKeys();
          (function walk(nodes) { nodes.forEach(function (n) { if (n.type === 'dir') { r.etcdCollapsed[n.path] = true; walk(n.children); } }); })(buildEtcdTree(keys));
          OS.render();
        }
      });
    });
  }

  // ===== S3：存储桶 / 前缀 / 对象树 + 桶概览 / 对象详情 =====
  function buildS3Tree(objects) {
    var root = { children: [] };
    (objects || []).forEach(function (obj) {
      var parts = String(obj.key || '').split('/');
      var cur = root;
      parts.forEach(function (p, i) {
        var last = i === parts.length - 1;
        var found = cur.children.filter(function (c) { return c.name === p && c.type === (last ? 'object' : 'prefix'); })[0];
        if (!found) {
          if (last) found = { name: p, type: 'object', key: obj.key, data: obj };
          else found = { name: p, type: 'prefix', path: parts.slice(0, i + 1).join('/'), children: [] };
          cur.children.push(found);
        }
        if (!last) cur = found;
      });
    });
    return root.children;
  }
  function s3CountObjects(node) {
    if (node.type === 'object') return 1;
    return (node.children || []).reduce(function (a, c) { return a + s3CountObjects(c); }, 0);
  }
  function s3TreeHtml(bucketsView, r) {
    function renderPrefix(n, bucketName, depth) {
      var indent = OS.treeIndent ? OS.treeIndent(depth) : (2 + depth * 12);
      if (n.type === 'prefix') {
        var collapseKey = 'prefix:' + bucketName + '/' + n.path;
        var collapsed = !!r.s3Collapsed[collapseKey];
        return '<div class="conn-grp' + (collapsed ? ' is-collapsed' : '') + '">' +
          '<button class="tree-row tree-dir conn-grp-row' + (collapsed ? '' : ' is-open') + '" data-db-s3-prefix="' + escHtml(bucketName + '/' + n.path) + '" style="padding-left:' + indent + 'px">' +
          '<span class="tree-arrow' + (collapsed ? '' : ' is-open') + '">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
          '<span class="tree-ico">' + OS.folderIcon('normal') + '</span>' +
          '<span class="name conn-grp-name">' + escHtml(n.name) + '</span><span class="conn-grp-count">' + s3CountObjects(n) + '</span></button>' +
          (collapsed ? '' : '<div class="conn-grp-children">' + (n.children || []).map(function (c) { return renderPrefix(c, bucketName, depth + 1); }).join('') + '</div>') + '</div>';
      }
      var sel = r.s3Bucket === bucketName && r.s3Object === n.key;
      return '<button class="tree-row db-tree-row' + (sel ? ' is-selected' : '') + '" data-db-s3-obj="' + escHtml(n.key) + '" data-db-s3-bucket="' + escHtml(bucketName) + '" style="padding-left:' + indent + 'px" title="' + escHtml(n.key) + '">' +
        '<span class="tree-arrow is-leaf">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
        '<span class="tree-ico">' + OS.fileIcon(n.name) + '</span>' +
        '<span class="name">' + escHtml(n.name) + '</span><span class="db-tree-meta">' + fmtBytes(n.data.bytes) + '</span></button>';
    }
    return bucketsView.map(function (b) {
      var collapseKey = 'bucket:' + b.name;
      var collapsed = !!r.s3Collapsed[collapseKey];
      var indent0 = OS.treeIndent ? OS.treeIndent(0) : 2;
      var sel = r.s3Bucket === b.name && !r.s3Object;
      var nodes = buildS3Tree(b.objects || []);
      return '<div class="conn-grp' + (collapsed ? ' is-collapsed' : '') + '">' +
        '<button class="tree-row tree-dir conn-grp-row' + (collapsed ? '' : ' is-open') + (sel ? ' is-selected' : '') + '" data-db-s3-bucket="' + escHtml(b.name) + '" style="padding-left:' + indent0 + 'px" title="' + escHtml(b.name + ' · ' + b.region) + '">' +
        '<span class="tree-arrow' + (collapsed ? '' : ' is-open') + '" data-db-s3-btoggle="1">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
        '<span class="tree-ico">' + OS.folderIcon('normal') + '</span>' +
        '<span class="name conn-grp-name">' + escHtml(b.name) + '</span><span class="conn-grp-count">' + (b.objects || []).length + '</span></button>' +
        (collapsed ? '' : '<div class="conn-grp-children">' + nodes.map(function (n) { return renderPrefix(n, b.name, 1); }).join('') + '</div>') + '</div>';
    }).join('');
  }
  function s3WorkHtml(conn, r) {
    var sc = OS.state.scenario.db || 'normal';
    var rawBuckets = s3Buckets();
    var bucketsView = rawBuckets.map(function (b) {
      return { name: b.name, region: b.region, objects: sc === 'empty' ? [] : (b.objects || []), raw: b };
    });
    if (!r.s3Bucket || !bucketsView.some(function (b) { return b.name === r.s3Bucket; })) r.s3Bucket = bucketsView[0] ? bucketsView[0].name : null;
    var bucket = bucketsView.filter(function (b) { return b.name === r.s3Bucket; })[0] || null;
    if (r.s3Object) {
      var inBucket = bucket && (bucket.objects || []).some(function (o) { return o.key === r.s3Object; });
      if (!inBucket) r.s3Object = null;
    }
    if (sc === 'empty') r.s3Object = null;
    var obj = bucket && r.s3Object ? (bucket.objects || []).filter(function (o) { return o.key === r.s3Object; })[0] || null : null;
    var visibleCount = bucketsView.reduce(function (a, b) { return a + (b.objects || []).length; }, 0);
    var sideWidth = r.sideWidth || 268;
    var side = '<div class="db-side" id="db-side" style="width:' + sideWidth + 'px">' +
      '<div class="db-side-toolbar"><span class="db-side-title">' + OS.icon('inbox', 'ico-sm') + '<span>存储桶</span></span><span class="grow"></span>' +
        '<button class="icon-btn" data-db-side-act="collapse" title="折叠全部" aria-label="折叠全部">' + OS.icon('list-collapse', 'ico-sm') + '</button>' +
        '<button class="icon-btn" data-db-side-act="refresh" title="刷新" aria-label="刷新">' + OS.icon('refresh-cw', 'ico-sm') + '</button></div>' +
      '<div class="db-side-tree" role="tree" aria-label="S3 存储桶">' + (bucketsView.length ? s3TreeHtml(bucketsView, r) : '') + '</div>' +
      '<div class="db-side-foot"><span>' + bucketsView.length + ' 个存储桶</span><span class="db-side-foot-right">' + visibleCount + ' 个对象</span></div>' +
      '</div>';
    var right = '';
    if (sc === 'loading') {
      right = '<div class="db-bar"><span class="db-bar-title">' + OS.icon('inbox', 'ico-sm') + '<span>对象存储</span></span></div>' + dbStateHtml({ spinner: true, title: '正在读取对象列表…' });
    } else if (sc === 'error') {
      right = '<div class="db-bar"><span class="db-bar-title">' + OS.icon('inbox', 'ico-sm') + '<span>对象存储</span></span></div>' + dbStateHtml({ err: true, icon: 'triangle-alert', title: '读取失败', desc: 'AccessDenied：无权访问该存储桶或网络不可达。', retry: true });
    } else if (!bucket) {
      right = '<div class="db-bar"><span class="db-bar-title">' + OS.icon('inbox', 'ico-sm') + '<span>对象存储</span></span></div>' + dbStateHtml({ icon: 'inbox', title: '没有存储桶', desc: '在左侧连接配置中添加存储桶后查看对象。' });
    } else if (obj) {
      var preview = obj.preview != null
        ? '<pre class="db-code-box">' + escHtml(obj.preview) + '</pre>'
        : '<div class="db-binary-box">' + OS.icon('file', 'ico-sm') + '<span>二进制对象，不支持文本预览，请下载后查看。</span></div>';
      right = '<div class="db-bar">' +
        '<span class="db-bar-title">' + OS.fileIcon(obj.key.split('/').pop()) + '<span class="db-bar-key" title="' + escHtml(obj.key) + '">' + escHtml(obj.key) + '</span></span>' +
        '<span class="db-chip">' + fmtBytes(obj.bytes) + '</span>' + '<span class="db-chip">' + escHtml(obj.type) + '</span>' + '<span class="db-chip">' + escHtml(obj.storage) + '</span>' +
        '<span class="grow"></span>' +
        '<button class="icon-btn" data-db-s3-copy="1" title="复制 URI" aria-label="复制 URI">' + OS.icon('copy', 'ico-sm') + '</button>' +
        '<button class="icon-btn" data-db-s3-del="1" title="删除对象" aria-label="删除对象">' + OS.icon('trash', 'ico-sm') + '</button>' +
        '<button class="btn btn-sm" data-db-s3-download="1">' + OS.icon('download', 'ico-sm') + '下载</button>' +
        '</div>' +
        '<div class="db-object-body">' +
        '<div class="db-meta-grid">' +
          metaItem('对象键', obj.key, obj.key) +
          metaItem('大小', fmtBytes(obj.bytes)) +
          metaItem('类型', obj.type) +
          metaItem('最后修改', obj.updated) +
          metaItem('存储类', obj.storage) +
          metaItem('ETag', obj.etag) +
        '</div>' +
        '<div class="db-detail-section"><div class="db-detail-label">预览</div>' + preview + '</div>' +
        '</div>';
    } else {
      var totalBytes = (bucket.objects || []).reduce(function (a, o) { return a + (o.bytes || 0); }, 0);
      var bucketBar = '<div class="db-bar">' +
        '<span class="db-bar-title">' + OS.icon('inbox', 'ico-sm') + '<span class="db-bar-key">' + escHtml(bucket.name) + '</span></span>' +
        '<span class="db-chip">' + escHtml(bucket.region || '—') + '</span>' +
        '<span class="db-chip">' + (bucket.objects || []).length + ' 个对象</span>' +
        '<span class="db-chip">' + fmtBytes(totalBytes) + '</span>' +
        '<span class="grow"></span>' +
        '<button class="btn btn-sm" data-db-s3-refresh="1">' + OS.icon('refresh-cw', 'ico-sm') + '刷新</button>' +
        '</div>';
      if (sc === 'empty') {
        right = bucketBar + dbStateHtml({ icon: 'inbox', title: '存储桶为空', desc: '当前存储桶中没有对象。' });
      } else {
        right = bucketBar + '<div class="db-object-body">' +
          '<div class="db-meta-grid">' +
            metaItem('存储桶', bucket.name) +
            metaItem('区域', bucket.region || '—') +
            metaItem('对象数', String((bucket.objects || []).length)) +
            metaItem('总大小', fmtBytes(totalBytes)) +
          '</div>' +
          '<div class="db-detail-section"><div class="db-detail-label">对象清单</div>' +
            '<table class="grid-table db-detail-table"><thead><tr><th>Key</th><th>类型</th><th>大小</th><th>最后修改</th><th>存储类</th></tr></thead><tbody>' +
            (bucket.objects || []).map(function (o) {
              return '<tr data-db-s3-row="' + escHtml(o.key) + '"><td>' + escHtml(o.key) + '</td><td>' + escHtml(o.type) + '</td><td>' + fmtBytes(o.bytes) + '</td><td>' + escHtml(o.updated) + '</td><td>' + escHtml(o.storage) + '</td></tr>';
            }).join('') + '</tbody></table></div>' +
          '</div>';
      }
    }
    return '<div class="db-work-body">' + side +
      '<div class="db-resizer" id="db-resizer" role="separator" aria-orientation="vertical" title="拖动调整存储桶树宽度，双击恢复默认"></div>' +
      '<div class="db-main">' + right + '</div></div>';
  }
  function s3DeleteObject(bucketName, key) {
    var raw = s3Buckets().filter(function (b) { return b.name === bucketName; })[0];
    if (!raw) return;
    OS.confirm('删除对象', '确定删除对象 <b>' + escHtml(bucketName + '/' + key) + '</b> 吗？此操作不可恢复。', function () {
      raw.objects = (raw.objects || []).filter(function (o) { return o.key !== key; });
      var rr = Object.keys(OS.dbRuntime).map(function (k) { return OS.dbRuntime[k]; }).filter(function (x) { return x.s3Object === key; });
      rr.forEach(function (x) { x.s3Object = null; });
      OS.toast('已删除对象', key, 'warn');
      OS.render();
    }, '删除', true);
  }
  function bindS3Work(conn, r, wrap) {
    bindRetry(wrap);
    OS.$$('[data-db-s3-bucket]', wrap).forEach(function (row) {
      if (row.dataset.dbS3Obj) return;
      row.addEventListener('click', function (e) {
        e.stopPropagation();
        var name = row.dataset.dbS3Bucket;
        if (e.target.closest('[data-db-s3-btoggle]')) {
          r.s3Collapsed['bucket:' + name] = !r.s3Collapsed['bucket:' + name];
          OS.render();
          return;
        }
        r.s3Bucket = name;
        r.s3Object = null;
        OS.render();
      });
    });
    OS.$$('[data-db-s3-prefix]', wrap).forEach(function (row) {
      row.addEventListener('click', function (e) {
        e.stopPropagation();
        r.s3Collapsed['prefix:' + row.dataset.dbS3Prefix] = !r.s3Collapsed['prefix:' + row.dataset.dbS3Prefix];
        OS.render();
      });
    });
    OS.$$('[data-db-s3-obj]', wrap).forEach(function (row) {
      row.addEventListener('click', function (e) {
        e.stopPropagation();
        r.s3Bucket = row.dataset.dbS3Bucket;
        r.s3Object = row.dataset.dbS3Obj;
        OS.render();
      });
      row.addEventListener('contextmenu', function (e) {
        e.preventDefault(); e.stopPropagation();
        var bucketName = row.dataset.dbS3Bucket, key = row.dataset.dbS3Obj;
        OS.showMenu(e.clientX, e.clientY, [
          { title: key },
          { label: '查看详情', icon: 'file', run: function () { r.s3Bucket = bucketName; r.s3Object = key; OS.render(); } },
          { label: '复制 URI', icon: 'copy', run: function () { OS.copyText('s3://' + bucketName + '/' + key); } },
          { sep: true },
          { label: '删除对象', icon: 'trash', run: function () { s3DeleteObject(bucketName, key); } }
        ]);
      });
    });
    OS.$$('[data-db-s3-row]', wrap).forEach(function (row) {
      row.style.cursor = 'pointer';
      row.addEventListener('click', function () { r.s3Object = row.dataset.dbS3Row; OS.render(); });
    });
    var copyBtn = wrap.querySelector('[data-db-s3-copy]');
    if (copyBtn) copyBtn.addEventListener('click', function () { if (r.s3Object) OS.copyText('s3://' + r.s3Bucket + '/' + r.s3Object); });
    var dlBtn = wrap.querySelector('[data-db-s3-download]');
    if (dlBtn) dlBtn.addEventListener('click', function () { if (r.s3Object) OS.toast('开始下载', r.s3Object + '（演示）', 'info'); });
    var delBtn = wrap.querySelector('[data-db-s3-del]');
    if (delBtn) delBtn.addEventListener('click', function () { if (r.s3Object) s3DeleteObject(r.s3Bucket, r.s3Object); });
    var refreshBtn = wrap.querySelector('[data-db-s3-refresh]');
    if (refreshBtn) refreshBtn.addEventListener('click', function () { OS.toast('已刷新', '存储桶对象列表已更新', 'info'); OS.render(); });
    OS.$$('[data-db-side-act]', wrap).forEach(function (b) {
      b.addEventListener('click', function (e) {
        e.stopPropagation();
        var act = b.dataset.dbSideAct;
        if (act === 'refresh') { OS.toast('已刷新', 'S3 存储桶列表已更新', 'info'); OS.render(); }
        else if (act === 'collapse') {
          s3Buckets().forEach(function (bk) {
            r.s3Collapsed['bucket:' + bk.name] = true;
            (function walk(nodes, base) { nodes.forEach(function (n) { if (n.type === 'prefix') { r.s3Collapsed['prefix:' + bk.name + '/' + base + n.path] = true; walk(n.children, base); } }); })(buildS3Tree(bk.objects || []), '');
          });
          OS.render();
        }
      });
    });
  }

  // ===== 消息队列工作区（Kafka / RocketMQ / RabbitMQ）：主题/队列 + 消息列表 + 消息详情 =====
  function mqTargetLabel(type) { return type === 'rabbitmq' ? '队列' : '主题'; }
  function mqMsgTableHtml(type, msgs, r) {
    var cols;
    if (type === 'kafka') cols = ['分区', '偏移量', 'Key', '事件类型', '时间'];
    else if (type === 'rocketmq') cols = ['队列', '偏移量', 'Tag', 'Keys', '时间'];
    else cols = ['Exchange', 'Routing Key', '重投', '时间'];
    var body = msgs.map(function (m) {
      var cells;
      if (type === 'kafka') cells = [m.partition, m.offset, m.key || '', (m.headers && m.headers['event-type']) || '', m.time];
      else if (type === 'rocketmq') cells = [m.queue, m.offset, m.tag || '', m.keys || '', m.time];
      else cells = [m.exchange || '', m.routingKey || '', m.redelivered ? '是' : '否', m.time];
      return '<tr class="' + (m.id === r.msgId ? 'is-selected' : '') + '" data-db-msg="' + escHtml(m.id) + '">' +
        cells.map(function (c) { return '<td>' + escHtml(c) + '</td>'; }).join('') + '</tr>';
    }).join('');
    return '<table class="grid-table db-msg-table"><thead><tr>' + cols.map(function (c) { return '<th>' + c + '</th>'; }).join('') + '</tr></thead><tbody>' + body + '</tbody></table>';
  }
  function mqMsgDetailHtml(type, msgs, msgId) {
    var m = msgs.filter(function (x) { return x.id === msgId; })[0];
    if (!m) return dbStateHtml({ icon: 'inbox', title: '选择消息查看详情', desc: '点击上方列表中的一条消息查看元数据与消息体。' });
    var chips = [];
    if (type === 'kafka') {
      chips = ['分区 ' + m.partition, '偏移量 ' + m.offset, 'Key ' + (m.key || '—'), '时间 ' + m.time];
    } else if (type === 'rocketmq') {
      chips = ['MsgID ' + m.id, '队列 ' + m.queue, '偏移量 ' + m.offset, 'Tag ' + (m.tag || '—'), 'Keys ' + (m.keys || '—'), '时间 ' + m.time];
    } else {
      chips = ['Exchange ' + (m.exchange || '—'), 'Routing Key ' + (m.routingKey || '—'), 'Redelivered ' + (m.redelivered ? 'true' : 'false'), '时间 ' + m.time];
    }
    if (m.headers) Object.keys(m.headers).forEach(function (k) { chips.push(k + ': ' + m.headers[k]); });
    return '<div class="db-msg-detail-inner">' +
      '<div class="db-msg-meta">' + chips.map(function (c) { return '<span class="db-chip">' + escHtml(c) + '</span>'; }).join('') + '</div>' +
      '<div class="db-detail-section"><div class="db-detail-label">消息体</div><pre class="db-json-box">' + escHtml(m.payload) + '</pre></div>' +
      '</div>';
  }
  function mqWorkHtml(conn, r) {
    var type = conn.type;
    var sc = OS.state.scenario.db || 'normal';
    var targets = mqTargets(type);
    if (!r.mqTarget || !targets.some(function (t) { return t.name === r.mqTarget; })) {
      r.mqTarget = targets[0] ? targets[0].name : null;
      r.msgId = null;
    }
    var target = targets.filter(function (t) { return t.name === r.mqTarget; })[0] || null;
    var visibleMsgs = target ? (sc === 'empty' ? [] : (target.messages || [])) : [];
    if (sc === 'empty') r.msgId = null;
    if (r.msgId && !visibleMsgs.some(function (m) { return m.id === r.msgId; })) r.msgId = null;
    if (!r.msgId && visibleMsgs.length) r.msgId = visibleMsgs[0].id;
    var sideTitle = mqTargetLabel(type);
    var sideWidth = r.sideWidth || 268;
    var tree = targets.map(function (t) {
      var cnt = sc === 'empty' ? 0 : (t.messages || []).length;
      var sel = t.name === r.mqTarget;
      var meta = type === 'rabbitmq' ? ('ready ' + (sc === 'empty' ? 0 : t.ready)) : (cnt + ' 条');
      return '<button class="tree-row db-tree-row db-mq-target' + (sel ? ' is-selected' : '') + '" data-db-mq-target="' + escHtml(t.name) + '" style="padding-left:' + (OS.treeIndent ? OS.treeIndent(0) : 2) + 'px" title="' + escHtml(t.name) + '">' +
        '<span class="tree-arrow is-leaf">' + OS.icon('chevron-right', 'ico-sm') + '</span>' +
        '<span class="tree-ico">' + OS.icon('inbox', 'ico-sm') + '</span>' +
        '<span class="name">' + escHtml(t.name) + '</span><span class="db-tree-meta">' + escHtml(meta) + '</span></button>';
    }).join('');
    var side = '<div class="db-side" id="db-side" style="width:' + sideWidth + 'px">' +
      '<div class="db-side-toolbar"><span class="db-side-title">' + OS.icon('inbox', 'ico-sm') + '<span>' + sideTitle + '</span></span><span class="grow"></span>' +
        '<button class="icon-btn" data-db-side-act="refresh" title="刷新" aria-label="刷新">' + OS.icon('refresh-cw', 'ico-sm') + '</button></div>' +
      '<div class="db-side-tree" role="tree" aria-label="消息队列">' + tree + '</div>' +
      '<div class="db-side-foot"><span>' + targets.length + ' 个' + sideTitle + '</span><span class="db-side-foot-right" title="' + escHtml(dbEndpointText(conn)) + '">' + escHtml(dbHostish(conn)) + '</span></div>' +
      '</div>';
    var chips = '';
    if (target) {
      if (type === 'kafka') {
        var groups = target.groups || [];
        chips = '<span class="db-chip">' + (target.partitions || 0) + ' 分区</span><span class="db-chip" title="' + escHtml(groups.join('、')) + '">' + groups.length + ' 个消费组</span>';
      } else if (type === 'rocketmq') {
        var groups2 = target.groups || [];
        chips = '<span class="db-chip">' + (target.queues || 0) + ' 个队列</span><span class="db-chip" title="' + escHtml(groups2.join('、')) + '">' + groups2.length + ' 个消费组</span>';
      } else {
        chips = '<span class="db-chip">ready ' + (sc === 'empty' ? 0 : (target.ready || 0)) + '</span><span class="db-chip">unacked ' + (target.unacked || 0) + '</span><span class="db-chip">' + (target.consumers || 0) + ' 个消费者</span><span class="db-chip">vhost ' + escHtml((mqStore('rabbitmq').vhost) || '/') + '</span>';
      }
    }
    var bar = '<div class="db-bar">' +
      '<span class="db-bar-title">' + OS.icon('inbox', 'ico-sm') + '<span class="db-bar-key">' + escHtml(r.mqTarget || sideTitle) + '</span></span>' + chips +
      '<span class="grow"></span>' +
      '<button class="btn btn-primary btn-sm" data-db-mq-send="1"' + (sc === 'loading' || !target ? ' disabled' : '') + '>' + OS.icon('plus', 'ico-sm') + '发送消息</button>' +
      '</div>';
    var body = '';
    if (sc === 'loading') body = dbStateHtml({ spinner: true, title: '正在拉取消息…' });
    else if (sc === 'error') body = dbStateHtml({ err: true, icon: 'triangle-alert', title: '拉取失败', desc: 'Broker 不可用：Connection refused', retry: true });
    else if (!target) body = dbStateHtml({ icon: 'inbox', title: '没有' + sideTitle, desc: '在左侧连接配置中添加' + sideTitle + '后查看消息。' });
    else if (sc === 'empty') body = dbStateHtml({ icon: 'inbox', title: '暂无消息', desc: '该' + sideTitle + '中还没有消息，或消息已被清理。' });
    else if (!visibleMsgs.length) body = dbStateHtml({ icon: 'inbox', title: '暂无消息', desc: '该' + sideTitle + '中还没有消息。' });
    else {
      body = '<div class="db-mq-body">' +
        '<div class="db-mq-list-wrap" style="flex:0 0 ' + (r.mqListPct || 55) + '%">' + mqMsgTableHtml(type, visibleMsgs, r) + '</div>' +
        '<div class="db-hresizer" id="db-mq-resizer" role="separator" aria-orientation="horizontal" title="拖动调整消息列表高度，双击恢复默认"></div>' +
        '<div class="db-mq-detail">' + mqMsgDetailHtml(type, visibleMsgs, r.msgId) + '</div>' +
        '</div>';
    }
    return '<div class="db-work-body">' + side +
      '<div class="db-resizer" id="db-resizer" role="separator" aria-orientation="vertical" title="拖动调整' + sideTitle + '宽度，双击恢复默认"></div>' +
      '<div class="db-main">' + bar + body + '</div></div>';
  }
  function mqSendDialog(conn, r, targetName) {
    var type = conn.type;
    var targets = mqTargets(type);
    if (!targets.length) return;
    var opts = targets.map(function (t) { return '<option value="' + escHtml(t.name) + '"' + (t.name === targetName ? ' selected' : '') + '>' + escHtml(t.name) + '</option>'; }).join('');
    var targetLabel = mqTargetLabel(type);
    var keyLabel = type === 'kafka' ? 'Key' : type === 'rocketmq' ? 'Tag / Keys' : 'Routing Key';
    var keyPh = type === 'kafka' ? '如 1005（可选）' : type === 'rocketmq' ? '如 PAID（可选）' : '如 order.paid（可选）';
    var html = '<div class="dialog conn-dialog db-send-dialog" role="dialog" aria-modal="true">' +
      '<div class="dialog-head"><h2>发送消息</h2><button class="icon-btn" data-close="1" aria-label="关闭对话框">' + OS.icon('close', 'ico-sm') + '</button></div>' +
      '<div class="dialog-body conn-form">' +
        '<div class="conn-form-grid conn-form-grid-2">' +
          fld(targetLabel, '<select class="input" id="dms-target">' + opts + '</select>') +
          fld(keyLabel, '<input class="input" id="dms-key" placeholder="' + escHtml(keyPh) + '" autocomplete="off" spellcheck="false">') +
        '</div>' +
        fld('消息体（JSON）', '<textarea class="input db-send-payload" id="dms-payload" rows="7" spellcheck="false">{\n  "orderNo": "NO20250101005",\n  "status": "CREATED",\n  "amount": 66.00\n}</textarea>') +
      '</div>' +
      '<div class="dialog-foot conn-dialog-foot"><span class="grow"></span><button class="btn btn-ghost" data-close="1">取消</button><button class="btn btn-primary" id="dms-send">' + OS.icon('play', 'ico-sm') + '发送</button></div>' +
      '</div>';
    var ov = OS.openOverlay('db-send', html);
    ov.querySelector('#dms-send').addEventListener('click', function () {
      var tName = ov.querySelector('#dms-target').value;
      var key = ov.querySelector('#dms-key').value.trim();
      var payloadEl = ov.querySelector('#dms-payload');
      var payload = payloadEl.value.trim();
      if (!payload) { OS.toast('无法发送', '请填写消息体', 'warn'); payloadEl.focus(); return; }
      var t = mqTargets(type).filter(function (x) { return x.name === tName; })[0];
      if (!t) return;
      if (!t.messages) t.messages = [];
      var now = '2026-12-30 09:14:22';
      var msg;
      var maxOff = t.messages.reduce(function (a, m) { return Math.max(a, m.offset || 0); }, 0);
      if (type === 'kafka') {
        msg = { id: 'k' + Date.now(), partition: t.messages.length % Math.max(1, t.partitions || 1), offset: maxOff + 1, key: key || '1005', time: now, headers: { 'event-type': 'MANUAL_SEND' }, payload: payload };
      } else if (type === 'rocketmq') {
        var hex = Math.random().toString(16).slice(2, 18).toUpperCase();
        msg = { id: '7F000001' + hex, queue: 'Queue ' + (t.messages.length % Math.max(1, t.queues || 1)), offset: maxOff + 1, tag: key || 'MANUAL', keys: '1005', time: now, payload: payload };
      } else {
        var ex = ((mqStore('rabbitmq').exchanges) || [])[0] || '';
        msg = { id: 'r' + Date.now(), exchange: ex, routingKey: key || 'order.created', redelivered: false, time: now, headers: {}, payload: payload };
        t.ready = (t.ready || 0) + 1;
      }
      t.messages.unshift(msg);
      r.mqTarget = tName;
      r.msgId = msg.id;
      OS.state.scenario.db = 'normal';
      OS.closeOverlays();
      OS.toast('已发送消息', tName, 'success');
      OS.render();
    });
  }
  function bindMqWork(conn, r, wrap) {
    bindRetry(wrap);
    OS.$$('[data-db-mq-target]', wrap).forEach(function (row) {
      row.addEventListener('click', function (e) {
        e.stopPropagation();
        r.mqTarget = row.dataset.dbMqTarget;
        r.msgId = null;
        OS.render();
      });
    });
    OS.$$('[data-db-msg]', wrap).forEach(function (row) {
      row.addEventListener('click', function () {
        r.msgId = row.dataset.dbMsg;
        OS.render();
      });
    });
    var hz = wrap.querySelector('#db-mq-resizer');
    if (hz) {
      hz.addEventListener('mousedown', function (e) {
        e.preventDefault();
        var bodyEl = hz.parentNode;
        var bodyRect = bodyEl.getBoundingClientRect();
        var listWrap = bodyEl.querySelector('.db-mq-list-wrap');
        hz.classList.add('is-dragging');
        document.body.style.cursor = 'row-resize';
        document.body.style.userSelect = 'none';
        function move(ev) {
          var pct = Math.max(20, Math.min(80, (ev.clientY - bodyRect.top) / bodyRect.height * 100));
          r.mqListPct = pct;
          if (listWrap) listWrap.style.flexBasis = pct + '%';
        }
        function up() {
          hz.classList.remove('is-dragging');
          document.body.style.cursor = '';
          document.body.style.userSelect = '';
          document.removeEventListener('mousemove', move);
          document.removeEventListener('mouseup', up);
        }
        document.addEventListener('mousemove', move);
        document.addEventListener('mouseup', up);
      });
      hz.addEventListener('dblclick', function (e) {
        e.preventDefault();
        r.mqListPct = 55;
        var lw = wrap.querySelector('.db-mq-list-wrap');
        if (lw) lw.style.flexBasis = '55%';
      });
    }
    var send = wrap.querySelector('[data-db-mq-send]');
    if (send) send.addEventListener('click', function () { mqSendDialog(conn, r, r.mqTarget); });
    OS.$$('[data-db-side-act]', wrap).forEach(function (b) {
      b.addEventListener('click', function (e) {
        e.stopPropagation();
        if (b.dataset.dbSideAct === 'refresh') { OS.toast('已刷新', mqTargetLabel(conn.type) + '列表已更新', 'info'); OS.render(); }
      });
    });
  }

  // ===== 数据库视图入口 =====
  function bindDbWork(conn, r, wrap) {
    var kind = kindOf(conn.type);
    if (kind === 'sql' || kind === 'sql-file') { bindSqlWork(conn, r, wrap); return; }
    bindSideResizer(wrap, r);
    if (conn.type === 'redis') bindRedisWork(conn, r, wrap);
    else if (conn.type === 'etcd') bindEtcdWork(conn, r, wrap);
    else if (conn.type === 's3') bindS3Work(conn, r, wrap);
    else if (kind === 'mq') bindMqWork(conn, r, wrap);
  }
  OS.views.db = {
    render: function (host, tab) {
      var connId = tab.payload && (tab.payload.connId || tab.payload.conn) || null;
      var conn = dbConnById(connId);
      var wrap = document.createElement('div');
      wrap.className = 'view db-workspace';
      wrap.dataset.view = 'db';
      wrap.setAttribute('data-active', '');
      if (!conn) {
        wrap.innerHTML = '<div class="db-state">' + OS.icon('database', 'ico') + '<strong>连接不存在</strong><p>该数据库连接可能已被删除。</p></div>';
        host.appendChild(wrap);
        return;
      }
      var r = getRuntime(conn);
      if (!r.state || r.state === 'idle') startDbConnection(conn);
      if (tab.label !== dbTabLabel(conn)) tab.label = dbTabLabel(conn);
      if (tab.payload && tab.payload.proto !== conn.type) tab.payload.proto = conn.type;
      var st = r.state;
      var html = '';
      if (st === 'connecting' || st === 'idle') {
        html = '<div class="conn-state-msg"><span class="spinner"></span><span>正在连接 ' + escHtml(typeLabel(conn.type) + ' · ' + dbAddr(conn)) + '…</span></div>';
      } else if (st === 'failed') {
        html = '<div class="conn-state-msg is-err">' + OS.icon('triangle-alert', 'ico-sm') + '<span>连接失败：' + escHtml(r.error || '无法连接到服务器') + '</span><button class="btn btn-sm" data-db-reconnect="1">重新连接</button></div>';
      } else {
        var kind = kindOf(conn.type);
        if (kind === 'sql' || kind === 'sql-file') html = sqlWorkHtml(conn, r);
        else if (conn.type === 'redis') html = redisWorkHtml(conn, r);
        else if (conn.type === 'etcd') html = etcdWorkHtml(conn, r);
        else if (conn.type === 's3') html = s3WorkHtml(conn, r);
        else if (kind === 'mq') html = mqWorkHtml(conn, r);
        else html = dbStateHtml({ icon: 'database', title: '不支持的连接类型' });
      }
      wrap.innerHTML = html;
      host.appendChild(wrap);
      if (st === 'failed') {
        var rec = wrap.querySelector('[data-db-reconnect]');
        if (rec) rec.addEventListener('click', function () { OS.dbReconnect(conn.id); });
      } else if (st === 'connected') {
        bindDbWork(conn, r, wrap);
        OS.$$('[data-db-result]', wrap).forEach(function (el) { el.scrollTop = 0; });
      }
    }
  };
})();
