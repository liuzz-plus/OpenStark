// 演示数据：全部为虚构示例
window.OS = window.OS || {};

OS.data = {
  workspace: 'order-service',
  workspacePath: 'C:\\work\\order-service',
  files: [
    { path: 'src/main/java/com/acme/order/OrderService.java', name: 'OrderService.java', icon: 'file', status: 'M' },
    { path: 'src/main/java/com/acme/order/OrderController.java', name: 'OrderController.java', icon: 'file', status: '' },
    { path: 'src/main/java/com/acme/order/OrderRepository.java', name: 'OrderRepository.java', icon: 'file', status: '' },
    { path: 'src/main/java/com/acme/order/OrderStatus.java', name: 'OrderStatus.java', icon: 'file', status: '' },
    { path: 'src/main/resources/application.yml', name: 'application.yml', icon: 'file', status: 'M' },
    { path: 'src/test/java/com/acme/order/OrderServiceTest.java', name: 'OrderServiceTest.java', icon: 'file', status: 'U' },
    { path: '.github/workflows/ci.yml', name: 'ci.yml', icon: 'file', status: '' },
    { path: '.gitignore', name: '.gitignore', icon: 'file', status: '' },
    { path: 'target/maven-archiver/pom.properties', name: 'pom.properties', icon: 'file', status: '' },
    { path: 'pom.xml', name: 'pom.xml', icon: 'file', status: 'M' },
    { path: 'README.md', name: 'README.md', icon: 'file', status: '' },
    { path: 'web/index.html', name: 'index.html', icon: 'file', status: 'U' },
    { path: 'docs/arch.png', name: 'arch.png', icon: 'file', status: '' }
  ],
  code: {
    'OrderService.java': {
      path: 'src/main/java/com/acme/order/OrderService.java',
      lang: 'Java',
      lines: [
        'package com.acme.order;',
        '',
        'import org.springframework.stereotype.Service;',
        'import org.springframework.transaction.annotation.Transactional;',
        'import java.time.Duration;',
        'import java.util.List;',
        '',
        '@Service',
        'public class OrderService {',
        '',
        '    private final OrderRepository repository;',
        '    private final PaymentClient paymentClient;',
        '    private Duration timeout = Duration.ofSeconds(30);',
        '',
        '    public OrderService(OrderRepository repository,',
        '            PaymentClient paymentClient) {',
        '        this.repository = repository;',
        '        this.paymentClient = paymentClient;',
        '    }',
        '',
        '    @Transactional',
        '    public Order createOrder(CreateOrderCommand cmd) {',
        '        Order order = Order.of(cmd);',
        '        if (repository.existsByNo(order.getNo())) {',
        '            throw new DuplicateOrderException(order.getNo());',
        '        }',
        '',
        '        // 调用支付前先落库，失败由定时任务补偿',
        '        repository.save(order);',
        '        paymentClient.prepare(order);',
        '        return order;',
        '    }',
        '',
        '    public void closeExpired() {',
        '        List<Order> expired = repository.findExpired();',
        '        expired.forEach(o -> o.markClosed());',
        '    }',
        '}'
      ],
      problems: [
        { line: 34, col: 0, sev: 'warn', msg: '方法 closeExpired() 缺少事务注解' },
        { line: 30, col: 8, sev: 'err', msg: '未处理 PaymentClient.prepare() 的受检异常，可能导致支付准备状态与本地订单不一致' }
      ]
    },
    'OrderController.java': {
      path: 'src/main/java/com/acme/order/OrderController.java',
      lang: 'Java',
      lines: [
        'package com.acme.order;',
        '',
        'import org.springframework.web.bind.annotation.*;',
        '',
        '@RestController',
        '@RequestMapping("/api/orders")',
        'public class OrderController {',
        '',
        '    private final OrderService service;',
        '',
        '    public OrderController(OrderService service) {',
        '        this.service = service;',
        '    }',
        '',
        '    @PostMapping',
        '    public Order create(@RequestBody CreateOrderCommand cmd) {',
        '        return service.createOrder(cmd);',
        '    }',
        '}'
      ],
      problems: [
        { line: 16, col: 30, sev: 'warn', msg: '请求体 CreateOrderCommand 未校验：缺少 @Valid 注解' }
      ]
    },
    'pom.xml': {
      path: 'pom.xml',
      lang: 'XML',
      lines: [
        '<project xmlns="http://maven.apache.org/POM/4.0.0">',
        '  <modelVersion>4.0.0</modelVersion>',
        '  <groupId>com.acme</groupId>',
        '  <artifactId>order-service</artifactId>',
        '  <version>1.4.0</version>',
        '  <properties>',
        '    <java.version>17</java.version>',
        '  </properties>',
        '  <dependencies>',
        '    <dependency>',
        '      <groupId>org.springframework.boot</groupId>',
        '      <artifactId>spring-boot-starter-web</artifactId>',
        '    </dependency>',
        '  </dependencies>',
        '</project>'
      ],
      problems: []
    },
    'index.html': {
      path: 'web/index.html',
      lang: 'HTML',
      lines: [
        '<!doctype html>',
        '<html lang="zh-CN">',
        '<head>',
        '  <meta charset="utf-8">',
        '  <meta name="viewport" content="width=device-width, initial-scale=1">',
        '  <title>订单管理 · order-service</title>',
        '  <link rel="stylesheet" href="app.css">',
        '</head>',
        '<body>',
        '  <header class="topbar">',
        '    <h1>订单管理</h1>',
        '    <span class="env">feature/order-timeout</span>',
        '  </header>',
        '  <main>',
        '    <table class="orders">',
        '      <thead>',
        '        <tr><th>订单号</th><th>状态</th><th>金额</th></tr>',
        '      </thead>',
        '      <tbody id="order-rows"></tbody>',
        '    </table>',
        '  </main>',
        '  <script src="app.js"></script>',
        '</body>',
        '</html>'
      ],
      problems: []
    },
    'OrderRepository.java': {
      path: 'src/main/java/com/acme/order/OrderRepository.java',
      lang: 'Java',
      lines: [
        'package com.acme.order;',
        '',
        'import org.springframework.data.jpa.repository.JpaRepository;',
        'import java.util.List;',
        '',
        'public interface OrderRepository extends JpaRepository<Order, Long> {',
        '',
        '    boolean existsByNo(String no);',
        '',
        '    List<Order> findExpired();',
        '}'
      ],
      problems: []
    },
    'OrderStatus.java': {
      path: 'src/main/java/com/acme/order/OrderStatus.java',
      lang: 'Java',
      lines: [
        'package com.acme.order;',
        '',
        'public enum OrderStatus {',
        '    CREATED,',
        '    PREPARED,',
        '    PAID,',
        '    CLOSED',
        '}'
      ],
      problems: []
    },
    'OrderServiceTest.java': {
      path: 'src/test/java/com/acme/order/OrderServiceTest.java',
      lang: 'Java',
      lines: [
        'package com.acme.order;',
        '',
        'import org.junit.jupiter.api.Test;',
        '',
        'class OrderServiceTest {',
        '',
        '    @Test',
        '    void closeExpired() {',
        '        // TODO',
        '    }',
        '}'
      ],
      problems: [
        { line: 9, col: 8, sev: 'info', msg: '测试方法 closeExpired() 为空实现（TODO）' }
      ]
    },
    'application.yml': {
      path: 'src/main/resources/application.yml',
      lang: 'YAML',
      lines: [
        'spring:',
        '  application:',
        '    name: order-service',
        'server:',
        '  port: 8080',
        'order:',
        '  timeout: 30'
      ],
      problems: [
        { line: 7, col: 2, sev: 'warn', msg: '配置项 order.timeout 未被代码读取（代码中为硬编码 Duration.ofSeconds(30)）' }
      ]
    },
    'ci.yml': {
      path: '.github/workflows/ci.yml',
      lang: 'YAML',
      lines: [
        'name: build',
        'on: [push, pull_request]',
        'jobs:',
        '  build:',
        '    runs-on: ubuntu-latest',
        '    steps:',
        '      - uses: actions/checkout@v4',
        '      - run: mvn -B test'
      ],
      problems: []
    },
    'README.md': {
      path: 'README.md',
      lang: 'Markdown',
      lines: [
        '# order-service',
        '',
        '订单服务：订单创建、支付准备与超时关闭。',
        '',
        '## 启动',
        '',
        '```bash',
        'mvn spring-boot:run',
        '```',
        '',
        '全局搜索沿 `order.timeout` 配置读取超时时间。'
      ],
      problems: []
    }
  },
  searchHits: [
    { file: 'OrderService.java', dir: 'src/main/java/com/acme/order', line: 13, text: 'private Duration timeout = Duration.ofSeconds(30);' },
    { file: 'OrderController.java', dir: 'src/main/java/com/acme/order', line: 12, text: '    // timeout 统一由配置 order.timeout 控制' },
    { file: 'README.md', dir: '', line: 10, text: '全局搜索沿 `order.timeout` 配置读取超时时间。' },
    { file: 'pom.xml', dir: '', line: 20, text: '    <timeout>30</timeout>' }
  ],
  git: {
    branch: 'feature/order-timeout',
    tags: ['v1.4.0'],
    ahead: 2,
    behind: 1,
    branches: ['main', 'chore/gitignore', 'feature/order-timeout', 'fix/payment-retry', 'release/1.4'],
    remoteBranches: ['origin/main', 'origin/feature/order-timeout', 'origin/fix/payment-retry', 'origin/release/1.4', 'origin/chore/gitignore'],
    remoteTags: ['v1.4.0', 'v1.3.2', 'v1.2.0'],
    stashes: [
      {
        id: 'stash@{0}',
        message: 'WIP on feature/order-timeout: 调整超时配置',
        branch: 'feature/order-timeout',
        base: 'a72e536',
        who: '刘泽志',
        when: '3 小时前',
        date: '2026/12/28 15:20',
        files: [
          { file: 'src/main/java/com/acme/order/OrderService.java', name: 'OrderService.java', status: 'M' },
          { file: 'src/main/resources/application.yml', name: 'application.yml', status: 'M' }
        ],
        diffs: {
          'src/main/java/com/acme/order/OrderService.java': [
            { type: 'hunk', text: '@@ -10,6 +10,7 @@ public class OrderService {' },
            { type: 'ctx', l: 10, r: 10, text: '    private final OrderRepository repository;' },
            { type: 'ctx', l: 11, r: 11, text: '    private final PaymentClient paymentClient;' },
            { type: 'del', l: 12, r: null, text: '    private Duration timeout = Duration.ofSeconds(90);' },
            { type: 'add', l: null, r: 12, text: '    private Duration timeout = Duration.ofSeconds(60);' },
            { type: 'ctx', l: 13, r: 13, text: '' },
            { type: 'add', l: null, r: 14, text: '    private final RetryPolicy retryPolicy;' },
            { type: 'ctx', l: 14, r: 15, text: '    public OrderService(OrderRepository repository,' }
          ],
          'src/main/resources/application.yml': [
            { type: 'hunk', text: '@@ -4,4 +4,5 @@' },
            { type: 'ctx', l: 4, r: 4, text: 'server:' },
            { type: 'ctx', l: 5, r: 5, text: '  port: 8080' },
            { type: 'ctx', l: 6, r: 6, text: 'order:' },
            { type: 'del', l: 7, r: null, text: '  timeout: 90' },
            { type: 'add', l: null, r: 7, text: '  timeout: 60' },
            { type: 'add', l: null, r: 8, text: '  scan-cron: "*/5 * * * *"' }
          ]
        }
      },
      {
        id: 'stash@{1}',
        message: 'WIP on fix/payment-retry: 重试次数上限调整',
        branch: 'fix/payment-retry',
        base: '9c41d6a',
        who: '刘泽志',
        when: '昨天',
        date: '2026/12/27 14:05',
        files: [
          { file: 'src/main/java/com/acme/order/PaymentClient.java', name: 'PaymentClient.java', status: 'M' }
        ],
        diffs: {
          'src/main/java/com/acme/order/PaymentClient.java': [
            { type: 'hunk', text: '@@ -8,5 +8,6 @@ public class PaymentClient {' },
            { type: 'ctx', l: 8, r: 8, text: '    private final int maxRetries = 3;' },
            { type: 'del', l: 9, r: null, text: '    private final Duration retryDelay = Duration.ofSeconds(1);' },
            { type: 'add', l: null, r: 9, text: '    private final Duration retryDelay = Duration.ofMillis(500);' },
            { type: 'add', l: null, r: 10, text: '    private final RetryPolicy retryPolicy;' },
            { type: 'ctx', l: 10, r: 11, text: '' },
            { type: 'ctx', l: 11, r: 12, text: '    public void prepareWithRetry(Order order) {' }
          ]
        }
      },
      {
        id: 'stash@{2}',
        message: 'WIP on main: 查询接口与页面头部改动',
        branch: 'main',
        base: '84f00ca',
        who: '刘泽志',
        when: '4 天前',
        date: '2026/12/25 10:30',
        files: [
          { file: 'src/main/java/com/acme/order/OrderController.java', name: 'OrderController.java', status: 'M' },
          { file: 'web/index.html', name: 'index.html', status: 'U' }
        ],
        diffs: {
          'src/main/java/com/acme/order/OrderController.java': [
            { type: 'hunk', text: '@@ -12,4 +12,10 @@ public class OrderController {' },
            { type: 'ctx', l: 12, r: 12, text: '    @PostMapping' },
            { type: 'ctx', l: 13, r: 13, text: '    public Order create(@RequestBody CreateOrderCommand cmd) {' },
            { type: 'ctx', l: 14, r: 14, text: '        return service.createOrder(cmd);' },
            { type: 'ctx', l: 15, r: 15, text: '    }' },
            { type: 'add', l: null, r: 16, text: '' },
            { type: 'add', l: null, r: 17, text: '    @GetMapping("/{no}")' },
            { type: 'add', l: null, r: 18, text: '    public Order get(@PathVariable String no) {' },
            { type: 'add', l: null, r: 19, text: '        return service.findByNo(no);' },
            { type: 'add', l: null, r: 20, text: '    }' }
          ],
          'web/index.html': [
            { type: 'hunk', text: '@@ -10,6 +10,8 @@' },
            { type: 'ctx', l: 10, r: 10, text: '  <header class="topbar">' },
            { type: 'ctx', l: 11, r: 11, text: '    <h1>订单管理</h1>' },
            { type: 'del', l: 12, r: null, text: '    <span class="env">main</span>' },
            { type: 'add', l: null, r: 12, text: '    <span class="env">feature/order-timeout</span>' },
            { type: 'add', l: null, r: 13, text: '    <span class="build">#128</span>' },
            { type: 'ctx', l: 13, r: 14, text: '  </header>' }
          ]
        }
      }
    ],
    changes: [
      { file: 'src/main/java/com/acme/order/OrderService.java', name: 'OrderService.java', status: 'M', dir: 'src/main/java/com/acme/order' },
      { file: 'src/main/resources/application.yml', name: 'application.yml', status: 'M', dir: 'src/main/resources' },
      { file: 'pom.xml', name: 'pom.xml', status: 'M', dir: '' },
      { file: 'src/test/java/com/acme/order/OrderServiceTest.java', name: 'OrderServiceTest.java', status: 'U', dir: 'src/test/java/com/acme/order' },
      { file: 'web/index.html', name: 'index.html', status: 'U', dir: 'web' }
    ],
    diff: [
      { type: 'hunk', text: '@@ -10,8 +10,9 @@ public class OrderService {' },
      { type: 'ctx', l: 10, r: 10, text: '    private final OrderRepository repository;' },
      { type: 'ctx', l: 11, r: 11, text: '    private final PaymentClient paymentClient;' },
      { type: 'del', l: 12, r: null, text: '    private Duration timeout = Duration.ofSeconds(60);' },
      { type: 'add', l: null, r: 12, text: '    private Duration timeout = Duration.ofSeconds(30);' },
      { type: 'ctx', l: 13, r: 13, text: '' },
      { type: 'mod', l: 14, r: 14, text: '    public OrderService(OrderRepository repository,' },
      { type: 'ctx', l: 15, r: 15, text: '            PaymentClient paymentClient) {' },
      { type: 'ctx', l: 16, r: 16, text: '        this.repository = repository;' },
      { type: 'ctx', l: 17, r: 17, text: '        this.paymentClient = paymentClient;' },
      { type: 'ctx', l: 18, r: 18, text: '    }' },
      { type: 'hunk', text: '@@ -30,6 +31,9 @@ public class OrderService {' },
      { type: 'ctx', l: 30, r: 31, text: '    public void closeExpired() {' },
      { type: 'ctx', l: 31, r: 32, text: '        List<Order> expired = repository.findExpired();' },
      { type: 'add', l: null, r: 33, text: '        if (expired.isEmpty()) return;' },
      { type: 'ctx', l: 32, r: 34, text: '        expired.forEach(o -> o.markClosed());' },
      { type: 'ctx', l: 33, r: 35, text: '    }' }
    ],
    diffs: {
      'src/main/resources/application.yml': [
        { type: 'hunk', text: '@@ -4,4 +4,5 @@' },
        { type: 'ctx', l: 4, r: 4, text: 'server:' },
        { type: 'ctx', l: 5, r: 5, text: '  port: 8080' },
        { type: 'ctx', l: 6, r: 6, text: 'order:' },
        { type: 'del', l: 7, r: null, text: '  timeout: 60' },
        { type: 'add', l: null, r: 7, text: '  timeout: 30' },
        { type: 'add', l: null, r: 8, text: '  scan-cron: "*/5 * * * *"' }
      ],
      'pom.xml': [
        { type: 'hunk', text: '@@ -6,10 +6,11 @@' },
        { type: 'ctx', l: 7, r: 7, text: '  <artifactId>order-service</artifactId>' },
        { type: 'ctx', l: 8, r: 8, text: '  <version>0.1.0</version>' },
        { type: 'ctx', l: 9, r: 9, text: '  <name>order-service</name>' },
        { type: 'del', l: 10, r: null, text: '  <description>订单服务</description>' },
        { type: 'add', l: null, r: 10, text: '  <description>订单服务 订单创建、支付准备与超时关闭</description>' },
        { type: 'ctx', l: 11, r: 11, text: '' },
        { type: 'ctx', l: 12, r: 12, text: '  <properties>' },
        { type: 'add', l: null, r: 13, text: '    <java.version>17</java.version>' },
        { type: 'ctx', l: 13, r: 14, text: '    <spring-boot.version>3.3.0</spring-boot.version>' },
        { type: 'ctx', l: 14, r: 15, text: '  </properties>' }
      ],
      'src/test/java/com/acme/order/OrderServiceTest.java': [
        { type: 'hunk', text: '@@ -0,0 +1,11 @@' },
        { type: 'add', l: null, r: 1, text: 'package com.acme.order;' },
        { type: 'add', l: null, r: 2, text: '' },
        { type: 'add', l: null, r: 3, text: 'import org.junit.jupiter.api.Test;' },
        { type: 'add', l: null, r: 4, text: '' },
        { type: 'add', l: null, r: 5, text: 'class OrderServiceTest {' },
        { type: 'add', l: null, r: 6, text: '' },
        { type: 'add', l: null, r: 7, text: '    @Test' },
        { type: 'add', l: null, r: 8, text: '    void closeExpired() {' },
        { type: 'add', l: null, r: 9, text: '        // TODO' },
        { type: 'add', l: null, r: 10, text: '    }' },
        { type: 'add', l: null, r: 11, text: '}' }
      ],
      'web/index.html': [
        { type: 'hunk', text: '@@ -1,4 +1,8 @@' },
        { type: 'ctx', l: 1, r: 1, text: '<!doctype html>' },
        { type: 'add', l: null, r: 2, text: '<html lang="zh-CN">' },
        { type: 'add', l: null, r: 3, text: '<body><h1>订单管理</h1></body>' }
      ]
    },
    conflict: [
      { type: 'hunk', text: '@@ -12,5 +12,6 @@ 解决冲突：订单超时关闭方案' },
      { type: 'ctx', l: 12, r: 12, text: '    private Duration timeout =' },
      { type: 'conflict', l: 13, r: 13, ours: '        Duration.ofSeconds(30);', theirs: '        Duration.ofSeconds(60);' },
      { type: 'ctx', l: 14, r: 14, text: '' },
      { type: 'ctx', l: 15, r: 15, text: '    // 定时任务每 5 分钟扫描一次' }
    ],
    log: [
      { hash: 'a72e536', subject: 'feat: 订单超时关闭改为可配置', who: '刘泽志', email: 'lzzwuhanwork@outlook.com', when: '2 小时前', date: '2026/12/28 17:55', branch: 'feature/order-timeout', tag: '', merge: false, lane: 0, lanePos: 0, parent: '84f00ca', parents: ['84f00ca'], files: ['src/main/java/com/acme/order/OrderService.java', 'src/main/resources/application.yml'] },
      { hash: '84f00ca', subject: 'fix: 支付准备失败重试', who: '刘泽志', email: 'lzzwuhanwork@outlook.com', when: '昨天', date: '2026/12/27 16:38', branch: 'main', tag: '', merge: false, lane: 0, lanePos: 0, parent: '9c41d6a', parents: ['9c41d6a'], files: ['src/main/java/com/acme/order/PaymentClient.java'] },
      { hash: '1072d5e', subject: 'Merge branch fix/payment-retry', who: '刘泽志', email: 'lzzwuhanwork@outlook.com', when: '昨天', date: '2026/12/27 09:21', branch: 'main', tag: '', merge: true, lane: 1, lanePos: 1, parent: '84f00ca', parents: ['84f00ca', '9c41d6a'], files: ['src/main/java/com/acme/order/OrderService.java'] },
      { hash: 'b2c9f03', subject: 'fix: 修正超时任务并发竞态', who: '刘泽志', email: 'lzzwuhanwork@outlook.com', when: '昨天', date: '2026/12/27 08:01', branch: 'fix/search-find-bar', tag: '', merge: false, lane: 1, lanePos: 0, parent: '784ea27', parents: ['784ea27'], files: ['src/main/java/com/acme/order/OrderService.java', 'src/main/java/com/acme/order/OrderStatus.java'] },
      { hash: '784ea27', subject: 'chore: 升级 Spring Boot 3.3', who: '刘泽志', email: 'lzzwuhanwork@outlook.com', when: '3 天前', date: '2026/12/26 22:49', branch: '', tag: 'v1.4.0', merge: false, lane: 0, lanePos: 0, parent: 'f22b801', parents: ['f22b801'], files: ['pom.xml', 'src/main/resources/application.yml'] },
      { hash: 'f22b801', subject: 'docs: 补充订单状态流转', who: '刘泽志', email: 'lzzwuhanwork@outlook.com', when: '4 天前', date: '2026/12/25 18:30', branch: '', tag: '', merge: false, lane: 0, lanePos: 0, parent: '9c41d6a', parents: ['9c41d6a'], files: ['docs/order-state.md'] },
      { hash: '9c41d6a', subject: 'refactor: 拆分 PaymentClient 重试策略', who: '刘泽志', email: 'lzzwuhanwork@outlook.com', when: '5 天前', date: '2026/12/24 14:12', branch: 'fix/payment-retry', tag: '', merge: false, lane: 0, lanePos: 0, parent: '1f8a2b4', parents: ['1f8a2b4'], files: ['src/main/java/com/acme/order/PaymentClient.java'] },
      { hash: '1f8a2b4', subject: 'test: 补充订单关闭单元测试', who: '刘泽志', email: 'lzzwuhanwork@outlook.com', when: '6 天前', date: '2026/12/23 10:05', branch: 'feature/order-timeout', tag: '', merge: false, lane: 0, lanePos: 0, parent: '', parents: [], files: ['src/test/java/com/acme/order/OrderServiceTest.java'] }
    ],
    commitDiffs: {
      'a72e536': {
        'src/main/java/com/acme/order/OrderService.java': [
          { type: 'hunk', text: '@@ -10,7 +10,8 @@ public class OrderService {' },
          { type: 'ctx', l: 10, r: 10, text: '    private final OrderRepository repository;' },
          { type: 'del', l: 11, r: null, text: '    private Duration timeout = Duration.ofSeconds(60);' },
          { type: 'add', l: null, r: 11, text: '    private Duration timeout = Duration.ofSeconds(30);' },
          { type: 'ctx', l: 12, r: 12, text: '' },
          { type: 'ctx', l: 13, r: 13, text: '    public OrderService(OrderRepository repository,' },
          { type: 'ctx', l: 14, r: 14, text: '            PaymentClient paymentClient) {' }
        ],
        'src/main/resources/application.yml': [
          { type: 'hunk', text: '@@ -5,3 +5,4 @@' },
          { type: 'ctx', l: 5, r: 5, text: 'server:' },
          { type: 'del', l: 6, r: null, text: '  port: 8081' },
          { type: 'add', l: null, r: 6, text: '  port: 8080' },
          { type: 'ctx', l: 7, r: 7, text: 'order:' }
        ]
      },
      '84f00ca': {
        'src/main/java/com/acme/order/PaymentClient.java': [
          { type: 'hunk', text: '@@ -18,6 +18,12 @@ public class PaymentClient {' },
          { type: 'ctx', l: 18, r: 18, text: '    public void prepare(Order order) {' },
          { type: 'add', l: null, r: 19, text: '        int attempts = 0;' },
          { type: 'add', l: null, r: 20, text: '        while (attempts < maxRetries) {' },
          { type: 'ctx', l: 19, r: 21, text: '            doPrepare(order);' },
          { type: 'add', l: null, r: 22, text: '            attempts++;' },
          { type: 'add', l: null, r: 23, text: '        }' },
          { type: 'ctx', l: 20, r: 24, text: '    }' }
        ]
      },
      '1072d5e': {
        'src/main/java/com/acme/order/OrderService.java': [
          { type: 'hunk', text: '@@ -24,5 +24,5 @@' },
          { type: 'ctx', l: 24, r: 24, text: '    public Order createOrder(CreateOrderCommand cmd) {' },
          { type: 'del', l: 25, r: null, text: '        paymentClient.prepare(order);' },
          { type: 'add', l: null, r: 25, text: '        paymentClient.prepareWithRetry(order);' },
          { type: 'ctx', l: 26, r: 26, text: '        return order;' }
        ]
      },
      'b2c9f03': {
        'src/main/java/com/acme/order/OrderService.java': [
          { type: 'hunk', text: '@@ -30,4 +30,6 @@' },
          { type: 'ctx', l: 30, r: 30, text: '    public void closeExpired() {' },
          { type: 'add', l: null, r: 31, text: '        synchronized (this) {' },
          { type: 'ctx', l: 31, r: 32, text: '            List<Order> expired = repository.findExpired();' },
          { type: 'add', l: null, r: 33, text: '            expired.forEach(o -> o.markClosed());' },
          { type: 'add', l: null, r: 34, text: '        }' }
        ],
        'src/main/java/com/acme/order/OrderStatus.java': [
          { type: 'hunk', text: '@@ -1,6 +1,7 @@ public enum OrderStatus {' },
          { type: 'ctx', l: 1, r: 1, text: 'public enum OrderStatus {' },
          { type: 'ctx', l: 2, r: 2, text: '    CREATED,' },
          { type: 'ctx', l: 3, r: 3, text: '    PREPARED,' },
          { type: 'ctx', l: 4, r: 4, text: '    PAID,' },
          { type: 'add', l: null, r: 5, text: '    EXPIRED,' },
          { type: 'ctx', l: 5, r: 6, text: '    CLOSED' }
        ]
      },
      '784ea27': {
        'pom.xml': [
          { type: 'hunk', text: '@@ -1,6 +1,6 @@' },
          { type: 'ctx', l: 1, r: 1, text: '<project xmlns="http://maven.apache.org/POM/4.0.0">' },
          { type: 'ctx', l: 2, r: 2, text: '  <modelVersion>4.0.0</modelVersion>' },
          { type: 'del', l: 3, r: null, text: '  <version>3.2.0</version>' },
          { type: 'add', l: null, r: 3, text: '  <version>3.3.0</version>' }
        ],
        'src/main/resources/application.yml': [
          { type: 'hunk', text: '@@ -1,3 +1,4 @@' },
          { type: 'ctx', l: 1, r: 1, text: 'spring:' },
          { type: 'ctx', l: 2, r: 2, text: '  application:' },
          { type: 'add', l: null, r: 3, text: '    banner-mode: off' },
          { type: 'ctx', l: 3, r: 4, text: '    name: order-service' }
        ]
      },
      'f22b801': {
        'docs/order-state.md': [
          { type: 'hunk', text: '@@ -0,0 +1,5 @@' },
          { type: 'add', l: null, r: 1, text: '# 订单状态流转' },
          { type: 'add', l: null, r: 2, text: '' },
          { type: 'add', l: null, r: 3, text: 'CREATED → PREPARED → PAID' },
          { type: 'add', l: null, r: 4, text: 'CREATED → CLOSED' }
        ]
      },
      '9c41d6a': {
        'src/main/java/com/acme/order/PaymentClient.java': [
          { type: 'hunk', text: '@@ -8,6 +8,10 @@ public class PaymentClient {' },
          { type: 'ctx', l: 8, r: 8, text: '    private final int maxRetries = 3;' },
          { type: 'add', l: null, r: 9, text: '    private final RetryPolicy retryPolicy;' },
          { type: 'ctx', l: 9, r: 10, text: '' },
          { type: 'ctx', l: 10, r: 11, text: '    public void prepareWithRetry(Order order) {' },
          { type: 'add', l: null, r: 12, text: '        retryPolicy.execute(() -> doPrepare(order));' },
          { type: 'ctx', l: 11, r: 13, text: '    }' }
        ]
      },
      '1f8a2b4': {
        'src/test/java/com/acme/order/OrderServiceTest.java': [
          { type: 'hunk', text: '@@ -0,0 +1,7 @@' },
          { type: 'add', l: null, r: 1, text: 'package com.acme.order;' },
          { type: 'add', l: null, r: 2, text: '' },
          { type: 'add', l: null, r: 3, text: 'class OrderServiceTest {' },
          { type: 'add', l: null, r: 4, text: '    void closeExpired() {' },
          { type: 'add', l: null, r: 5, text: '        // TODO' },
          { type: 'add', l: null, r: 6, text: '    }' },
          { type: 'add', l: null, r: 7, text: '}' }
        ]
      }
    },
    logBranches: [
      { name: 'main', type: 'local', current: false, pinned: true, head: '84f00ca', tracks: 'origin/main' },
      { name: 'chore/gitignore', type: 'local', current: false, pinned: false, head: 'a72e536', folder: 'chore' },
      { name: 'chore', type: 'folder', expanded: true },
      { name: 'feature/order-timeout', type: 'local', current: true, pinned: false, head: 'a72e536', folder: 'feature' },
      { name: 'fix/payment-retry', type: 'local', current: false, pinned: false, head: '9c41d6a', folder: 'fix' },
      { name: 'fix/search-find-bar', type: 'local', current: false, pinned: false, head: 'b2c9f03', folder: 'fix' },
      { name: 'release/1.4', type: 'local', current: false, pinned: false, head: '784ea27', folder: 'release', tag: 'v1.4.0' }
    ],
    logRemotes: [
      { name: 'origin', type: 'folder', expanded: true },
      { name: 'origin/main', type: 'remote', current: false, pinned: true, head: '84f00ca', folder: 'origin' },
      { name: 'origin/feature/order-timeout', type: 'remote', current: false, pinned: false, head: 'a72e536', folder: 'origin' },
      { name: 'origin/release/1.4', type: 'remote', current: false, pinned: false, head: '784ea27', folder: 'origin' }
    ],
    logTags: ['v1.4.0', 'v1.3.2', 'v1.2.0'],
    logUsers: ['刘泽志']
  },
  kbs: [
    { id: 'personal', name: '个人知识库', folders: ['草稿'] }
  ],
  notes: [
    { id: 'order-timeout', title: '订单超时关闭方案', ext: 'md', path: '架构设计/订单超时关闭方案', tags: ['java', 'spring'], excerpt: '未支付订单在 30 分钟后应自动关闭…', updated: '今天' },
    { id: 'tx', title: 'Spring 事务传播行为', ext: 'md', path: 'Spring/事务/Spring 事务传播行为', tags: ['spring', '数据库'], excerpt: 'REQUIRED / REQUIRES_NEW 的差异与取舍…', updated: '昨天' },
    { id: 'isolation', title: '事务隔离级别', ext: 'md', path: 'Spring/事务/事务隔离级别', tags: ['spring', '数据库'], excerpt: '读未提交 / 读已提交 / 可重复读 / 串行化…', updated: '2 天前' },
    { id: 'index', title: '知识库索引', ext: 'md', path: '知识库索引', tags: ['索引'], excerpt: '所有主题与专题入口…', updated: '3 天前' },
    { id: 'release', title: 'v1.4.0 发布说明', ext: 'html', path: '草稿/v1.4.0 发布说明', tags: ['release'], excerpt: '订单超时关闭改为可配置，升级 Spring Boot 3.3…', updated: '1 小时前' },
    { id: 'scratch', title: '随手记', ext: 'txt', path: '草稿/随手记', tags: [], excerpt: '纯文本记录…', updated: '2 小时前' }
  ],
  attachments: [
    {
      id: 'att-state', noteId: 'order-timeout', name: 'state-diagram.png', ext: 'png', size: '18 KB', kind: 'image',
      svg: '<svg viewBox="0 0 520 260" xmlns="http://www.w3.org/2000/svg"><rect width="520" height="260" rx="12" fill="#f3f6fc"/><g font-family="system-ui, sans-serif" font-size="13" text-anchor="middle"><rect x="40" y="36" width="150" height="46" rx="10" fill="#fde7e5" stroke="#d9534f"/><text x="115" y="64" fill="#b42318">CREATED</text><rect x="185" y="108" width="150" height="46" rx="10" fill="#e7f4ea" stroke="#1a7f37"/><text x="260" y="136" fill="#176c31">PREPARED</text><rect x="330" y="36" width="150" height="46" rx="10" fill="#e8effc" stroke="#002fa7"/><text x="405" y="64" fill="#002fa7">PAID</text><rect x="185" y="186" width="150" height="46" rx="10" fill="#eef1f6" stroke="#7a879c"/><text x="260" y="214" fill="#465061">CLOSED</text></g><g stroke="#7a879c" stroke-width="1.6" fill="none"><path d="M160 82 L215 108"/><path d="M290 108 L360 82"/><path d="M115 82 L225 186"/><path d="M260 154 V186"/></g></svg>'
    },
    { id: 'att-api', noteId: 'order-timeout', name: 'api-spec.pdf', ext: 'pdf', size: '420 KB', kind: 'pdf', pages: 2 },
    { id: 'att-audio', noteId: 'order-timeout', name: 'design-review.m4a', ext: 'm4a', size: '2.4 MB', kind: 'audio', duration: '02:14' },
    { id: 'att-src', noteId: 'order-timeout', name: 'OrderService.java', ext: 'java', size: '6 KB', kind: 'file' },
    { id: 'att-doc', noteId: 'tx', name: '事务传播行为.docx', ext: 'docx', size: '86 KB', kind: 'word' },
    { id: 'att-xls', noteId: 'isolation', name: '隔离级别对比.xlsx', ext: 'xlsx', size: '12 KB', kind: 'excel' },
    { id: 'att-ppt', noteId: 'index', name: '知识库介绍.pptx', ext: 'pptx', size: '1.2 MB', kind: 'ppt' }
  ],
  noteBody: {
    'order-timeout': {
      title: '订单超时关闭方案',
      tags: ['java', 'spring'],
      source: [
        '# 订单超时关闭方案',
        '',
        '未支付订单在 30 分钟后应自动关闭，关闭前调用 [[Spring 事务传播行为]] 中的补偿逻辑。',
        '',
        '## 背景',
        '',
        '订单创建后进入 `CREATED` 状态，用户在下单后 30 分钟内完成支付；超时未支付的订单由定时任务统一关闭，避免库存长期占用。',
        '',
        '## 方案',
        '',
        '1. 创建订单时写入 `expire_at` 字段',
        '2. 定时任务每 5 分钟扫描一次，分批关闭',
        '3. 关单失败记录告警指标',
        '',
        '## 公式',
        '',
        '超时阈值 $T = 30 × 60$ 秒，即 $T = 1800$。',
        '',
        '## 状态流转',
        '',
        '![[state-diagram.png]]',
        '',
        '```mermaid',
        'stateDiagram-v2',
        '  CREATED --> PREPARED',
        '  PREPARED --> PAID',
        '  CREATED --> CLOSED',
        '```',
        '',
        '## 参数表',
        '',
        '| 参数 | 默认值 | 说明 |',
        '| --- | --- | --- |',
        '| expire.minutes | 30 | 超时时间 |',
        '| scan.cron | */5 * * * * | 扫描周期 |',
        '',
        '## 附件',
        '',
        '![[api-spec.pdf]]',
        '',
        '![[design-review.m4a]]',
        '',
        '![[OrderService.java]]',
        '',
        '相关接口见 [http://localhost:8080/api/orders](http://localhost:8080/api/orders)。'
      ].join('\n'),
      backlinks: [{ id: 'tx', title: 'Spring 事务传播行为' }]
    },
    'tx': {
      title: 'Spring 事务传播行为',
      tags: ['spring', '数据库'],
      source: [
        '# Spring 事务传播行为',
        '',
        '默认传播行为 `REQUIRED`：存在事务则加入，不存在则新建。',
        '',
        '> 关单补偿使用 `REQUIRES_NEW`，避免外层回滚导致补偿丢失。',
        '',
        '反向链接：[[订单超时关闭方案]]',
        '',
        '## 附件',
        '',
        '![[事务传播行为.docx]]'
      ].join('\n'),
      backlinks: [{ id: 'order-timeout', title: '订单超时关闭方案' }]
    },
    'index': {
      title: '知识库索引',
      tags: ['索引'],
      source: [
        '# 知识库索引',
        '',
        '暂无关联笔记。',
        '',
        '![[知识库介绍.pptx]]'
      ].join('\n'),
      backlinks: []
    },
    'isolation': {
      title: '事务隔离级别',
      tags: ['spring', '数据库'],
      source: [
        '# 事务隔离级别',
        '',
        '标准 SQL 定义四种隔离级别，用于平衡并发性能与一致性。',
        '',
        '1. `READ UNCOMMITTED`：可能读到未提交数据（脏读）',
        '2. `READ COMMITTED`：避免脏读，仍可能不可重复读',
        '3. `REPEATABLE READ`：避免不可重复读，可能幻读',
        '4. `SERIALIZABLE`：完全串行化',
        '',
        '![[隔离级别对比.xlsx]]'
      ].join('\n'),
      backlinks: []
    },
    'release': {
      title: 'v1.4.0 发布说明',
      tags: ['release'],
      source: [
        '<!doctype html>',
        '<html lang="zh-CN">',
        '<head>',
        '  <meta charset="utf-8">',
        '  <title>v1.4.0 发布说明</title>',
        '  <style>body{font-family:system-ui,"Microsoft YaHei",sans-serif;padding:24px 28px;color:#1f2937;line-height:1.7}h1{font-size:22px;margin:0 0 12px}li{margin:4px 0}code{background:#eef1f6;padding:1px 5px;border-radius:3px}</style>',
        '</head>',
        '<body>',
        '  <h1>v1.4.0 发布说明</h1>',
        '  <p>本次更新重点：订单超时关闭改为可配置。</p>',
        '  <ul>',
        '    <li>新增 <code>order.timeout</code> 配置项</li>',
        '    <li>升级 Spring Boot 至 3.3</li>',
        '    <li>补充订单关闭单元测试</li>',
        '  </ul>',
        '</body>',
        '</html>'
      ].join('\n'),
      backlinks: []
    },
    'scratch': {
      title: '随手记',
      tags: [],
      source: [
        '随手记',
        '=====',
        '',
        '- 明天评审前补全超时关闭的状态图',
        '- 和支付同事确认重试策略上限',
        '- 整理知识库附件目录规范',
        '',
        '（纯文本文件：可编辑，也可切换预览查看渲染效果。）'
      ].join('\n'),
      backlinks: []
    }
  },

  db: {
    groups: [
      { id: 'dg-prod', name: '生产环境', parentId: '' },
      { id: 'dg-prod-order', name: '订单服务', parentId: 'dg-prod' },
      { id: 'dg-prod-data', name: '数据分析', parentId: 'dg-prod' },
      { id: 'dg-stage', name: '测试环境', parentId: '' },
      { id: 'dg-local', name: '本地与开发', parentId: '' }
    ],
    list: [
      { id: 'db-prod-mysql', groupId: 'dg-prod-order', name: 'order-mysql', type: 'mysql', host: '10.0.1.31', port: 3306, user: 'order', database: 'order_db', charset: 'utf8mb4', ssl: 'prefer', hasPassword: true, timeout: 10, note: '订单主库' },
      { id: 'db-prod-pg', groupId: 'dg-prod-order', name: 'order-pg', type: 'postgres', host: '10.0.1.32', port: 5432, user: 'order', database: 'order_db', schema: 'public', ssl: 'prefer', hasPassword: true, timeout: 10, note: '报表与归档库' },
      { id: 'db-prod-oracle', groupId: 'dg-prod-order', name: 'erp-oracle', type: 'oracle', host: '10.0.1.35', port: 1521, user: 'order', connectType: 'service', serviceName: 'ORCL', sid: '', schema: 'ORDER', role: 'normal', hasPassword: true, timeout: 10, note: 'ERP 核心库' },
      { id: 'db-prod-redis', groupId: 'dg-prod-order', name: 'order-cache', type: 'redis', host: '10.0.1.41', port: 6379, auth: 'password', user: '', hasPassword: true, dbIndex: 0, tls: false, timeout: 5, note: '订单缓存与分布式锁' },
      { id: 'db-prod-etcd', groupId: 'dg-prod-order', name: 'order-etcd', type: 'etcd', endpoints: 'http://10.0.1.81:2379', auth: 'none', user: '', hasPassword: false, tls: false, timeout: 5, note: '配置中心与实例注册' },
      { id: 'db-prod-rocketmq', groupId: 'dg-prod-order', name: 'order-rocketmq', type: 'rocketmq', nameserver: '10.0.1.51:9876', accessKey: '', hasSecret: false, timeout: 10, note: '订单事件消息队列' },
      { id: 'db-prod-rabbit', groupId: 'dg-prod-order', name: 'notify-rabbit', type: 'rabbitmq', host: '10.0.1.71', port: 5672, vhost: '/order', user: 'mq', hasPassword: true, timeout: 10, note: '通知队列' },
      { id: 'db-prod-kafka', groupId: 'dg-prod-data', name: 'events-kafka', type: 'kafka', bootstrap: '10.0.1.61:9092,10.0.1.62:9092', security: 'SASL_PLAINTEXT', saslMechanism: 'PLAIN', user: 'event', hasPassword: true, timeout: 10, note: '埋点事件流' },
      { id: 'db-prod-doris', groupId: 'dg-prod-data', name: 'dw-doris', type: 'doris', host: '10.0.2.11', port: 9030, user: 'doris', database: 'dw', charset: 'utf8mb4', hasPassword: true, timeout: 10, note: '实时数仓' },
      { id: 'db-prod-s3', groupId: 'dg-prod-data', name: 'assets-s3', type: 's3', endpoint: 'https://s3.internal.example.com', region: 'cn-north-1', bucket: 'acme-assets', accessKey: 'AKIAOSDEMO2026', hasSecret: true, pathStyle: false, timeout: 10, note: '静态资源与订单导出' },
      { id: 'db-local-sqlite', groupId: 'dg-local', name: 'local-order-sqlite', type: 'sqlite', file: 'C:\\work\\order-service\\data\\order.db', readonly: false, timeout: 10, note: '本地订单库' },
      { id: 'db-local-duckdb', groupId: 'dg-local', name: 'local-analytics-duckdb', type: 'duckdb', file: 'C:\\work\\order-service\\data\\analytics.duckdb', readonly: false, timeout: 10, note: '本地分析库' },
      { id: 'db-stage-oracle', groupId: 'dg-stage', name: 'legacy-oracle', type: 'oracle', host: '10.0.8.91', port: 1521, user: 'legacy', connectType: 'service', serviceName: 'ERPST', sid: '', schema: 'LEGACY', role: 'normal', hasPassword: true, timeout: 10, note: '已下线（演示连接失败）', offline: true }
    ],
    sql: {
      orders: {
        cols: [
          { name: 'id', type: 'bigint', pk: true, nullable: false, def: 'auto_increment' },
          { name: 'order_no', type: 'varchar(32)', pk: false, nullable: false, def: '' },
          { name: 'status', type: 'varchar(16)', pk: false, nullable: false, def: "'CREATED'" },
          { name: 'amount', type: 'decimal(10,2)', pk: false, nullable: false, def: '0.00' },
          { name: 'expire_at', type: 'datetime', pk: false, nullable: true, def: 'NULL' }
        ],
        rows: [
          ['1001', 'NO20250101001', 'PAID', '128.00', '2025-01-01 12:30:00'],
          ['1002', 'NO20250101002', 'CREATED', '59.90', '2025-01-01 12:45:00'],
          ['1003', 'NO20250101003', 'CLOSED', '320.00', '2025-01-01 11:00:00'],
          ['1004', 'NO20250101004', 'PREPARED', '19.90', '2025-01-01 13:10:00']
        ]
      },
      order_items: {
        cols: [
          { name: 'id', type: 'bigint', pk: true, nullable: false, def: 'auto_increment' },
          { name: 'order_id', type: 'bigint', pk: false, nullable: false, def: '' },
          { name: 'sku', type: 'varchar(32)', pk: false, nullable: false, def: '' },
          { name: 'quantity', type: 'int', pk: false, nullable: false, def: '1' },
          { name: 'price', type: 'decimal(10,2)', pk: false, nullable: false, def: '0.00' }
        ],
        rows: [
          ['1', '1001', 'sku-100', '2', '64.00'],
          ['2', '1001', 'sku-205', '1', '64.00'],
          ['3', '1002', 'sku-100', '1', '59.90'],
          ['4', '1003', 'sku-310', '3', '320.00']
        ]
      },
      payments: {
        cols: [
          { name: 'id', type: 'bigint', pk: true, nullable: false, def: 'auto_increment' },
          { name: 'order_id', type: 'bigint', pk: false, nullable: false, def: '' },
          { name: 'channel', type: 'varchar(16)', pk: false, nullable: false, def: '' },
          { name: 'amount', type: 'decimal(10,2)', pk: false, nullable: false, def: '0.00' },
          { name: 'paid_at', type: 'datetime', pk: false, nullable: true, def: 'NULL' },
          { name: 'status', type: 'varchar(16)', pk: false, nullable: false, def: "'PENDING'" }
        ],
        rows: [
          ['5001', '1001', 'alipay', '128.00', '2026-12-30 09:12:31', 'SUCCESS'],
          ['5002', '1002', 'wechat', '59.90', 'NULL', 'PENDING'],
          ['5003', '1003', 'alipay', '320.00', '2026-12-30 09:11:52', 'REFUNDED'],
          ['5004', '1004', 'wechat', '19.90', 'NULL', 'PENDING']
        ]
      },
      outbox: {
        cols: [
          { name: 'id', type: 'bigint', pk: true, nullable: false, def: 'auto_increment' },
          { name: 'event_type', type: 'varchar(32)', pk: false, nullable: false, def: '' },
          { name: 'payload', type: 'json', pk: false, nullable: true, def: 'NULL' },
          { name: 'created_at', type: 'datetime', pk: false, nullable: false, def: '' },
          { name: 'published', type: 'tinyint', pk: false, nullable: false, def: '0' }
        ],
        rows: [
          ['9001', 'ORDER_PAID', '{"orderNo":"NO20250101001","amount":128.00}', '2026-12-30 09:12:31', '1'],
          ['9002', 'ORDER_CREATED', '{"orderNo":"NO20250101002","amount":59.90}', '2026-12-30 09:12:18', '1'],
          ['9003', 'ORDER_CLOSED', '{"orderNo":"NO20250101003","amount":320.00}', '2026-12-30 09:11:52', '0'],
          ['9004', 'ORDER_PREPARED', '{"orderNo":"NO20250101004","amount":19.90}', '2026-12-30 09:13:05', '0']
        ]
      },
      order_daily: {
        cols: [
          { name: 'dt', type: 'date', pk: true, nullable: false, def: '' },
          { name: 'order_count', type: 'bigint', pk: false, nullable: false, def: '0' },
          { name: 'gmv', type: 'decimal(16,2)', pk: false, nullable: false, def: '0.00' },
          { name: 'refund_amount', type: 'decimal(16,2)', pk: false, nullable: false, def: '0.00' }
        ],
        rows: [
          ['2026-12-27', '1284', '186420.50', '2380.00'],
          ['2026-12-28', '1312', '198330.00', '1860.50'],
          ['2026-12-29', '1426', '215880.80', '3210.00'],
          ['2026-12-30', '486', '72410.20', '0.00']
        ]
      },
      event_log: {
        cols: [
          { name: 'event_id', type: 'varchar(24)', pk: true, nullable: false, def: '' },
          { name: 'user_id', type: 'varchar(24)', pk: false, nullable: false, def: '' },
          { name: 'event', type: 'varchar(32)', pk: false, nullable: false, def: '' },
          { name: 'ts', type: 'timestamp', pk: false, nullable: false, def: '' }
        ],
        rows: [
          ['e-8821', 'u-4021', 'page_view', '2026-12-30 09:10:02'],
          ['e-8822', 'u-4021', 'add_to_cart', '2026-12-30 09:10:18'],
          ['e-8823', 'u-4110', 'checkout', '2026-12-30 09:11:45'],
          ['e-8824', 'u-4110', 'pay_success', '2026-12-30 09:12:31']
        ]
      },
      orders_2025: {
        cols: [
          { name: 'id', type: 'bigint', pk: true, nullable: false, def: 'auto_increment' },
          { name: 'order_no', type: 'varchar(32)', pk: false, nullable: false, def: '' },
          { name: 'status', type: 'varchar(16)', pk: false, nullable: false, def: "'CREATED'" },
          { name: 'amount', type: 'decimal(10,2)', pk: false, nullable: false, def: '0.00' },
          { name: 'expire_at', type: 'datetime', pk: false, nullable: true, def: 'NULL' }
        ],
        rows: [
          ['0901', 'NO20250101090', 'PAID', '248.00', '2025-01-01 10:00:00'],
          ['0902', 'NO20250101091', 'CLOSED', '96.00', '2025-01-01 10:15:00'],
          ['0903', 'NO20250101092', 'PAID', '512.00', '2025-01-01 10:30:00']
        ]
      }
    },
    sqlDbs: {
      mysql: [
        { name: 'order_db', tables: ['orders', 'order_items', 'payments', 'outbox'] },
        { name: 'order_archive', tables: ['orders_2025'] },
        { name: 'analytics', tables: ['order_daily', 'event_log'] },
        { name: 'information_schema', tables: [], system: true }
      ],
      postgres: [
        { name: 'order_db', schemas: [
          { name: 'public', tables: ['orders', 'payments'] },
          { name: 'archive', tables: ['orders_2025'] }
        ] },
        { name: 'report_db', schemas: [{ name: 'public', tables: ['order_daily', 'event_log'] }] },
        { name: 'postgres', schemas: [] }
      ],
      oracle: [
        { name: 'ORDER', tables: ['orders', 'order_items', 'payments'] },
        { name: 'REPORT', tables: ['order_daily', 'event_log'] },
        { name: 'SYSTEM', tables: [] }
      ],
      doris: [
        { name: 'dw', tables: ['order_daily', 'event_log'] },
        { name: 'ods', tables: ['orders', 'order_items', 'outbox'] },
        { name: 'tmp', tables: [] }
      ],
      sqlite: [
        { name: 'main', tables: ['orders', 'order_items', 'payments', 'outbox'] },
        { name: 'archive', tables: ['orders_2025'], attached: true, file: 'order-archive.db' }
      ],
      duckdb: [
        { name: 'main', tables: ['orders', 'order_items', 'payments', 'outbox'] },
        { name: 'analytics', tables: ['order_daily', 'event_log'] },
        { name: 'archive', tables: ['orders_2025'] }
      ]
    },
    sqlMeta: {
      mysql: {
        metrics: [
          { label: '当前连接数', value: '18 / 200', sub: 'Threads_connected' },
          { label: 'QPS', value: '248.6', sub: 'Queries per second' },
          { label: '活跃事务', value: '2', sub: 'InnoDB 事务' },
          { label: '慢查询', value: '3', sub: '最近 5 分钟', tone: 'warn' },
          { label: '缓存命中率', value: '99.2%', sub: 'InnoDB Buffer Pool' },
          { label: '主从延迟', value: '0 ms', sub: 'Seconds_Behind_Master' }
        ],
        trend: [42, 38, 45, 52, 48, 61, 58, 66, 72, 64, 70, 68],
        sessions: [
          { id: '41201', user: 'order', host: '10.0.1.21:51234', db: 'order_db', state: 'Sleep', time: 6, sql: '' },
          { id: '41202', user: 'order', host: '10.0.1.22:51008', db: 'order_db', state: 'Query · Sending data', time: 1, sql: "SELECT id, order_no, status, amount FROM orders WHERE status = 'CREATED' ORDER BY id DESC LIMIT 100" },
          { id: '41208', user: 'root', host: '10.0.1.5:49822', db: '—', state: 'Query', time: 0, sql: "SHOW GLOBAL STATUS LIKE 'Threads_connected'" },
          { id: '41215', user: 'readonly', host: '10.0.2.33:52110', db: 'analytics', state: 'Sleep', time: 24, sql: '' },
          { id: '41219', user: 'order', host: '10.0.1.21:51260', db: 'order_db', state: 'Waiting for table metadata lock', time: 3, sql: 'ALTER TABLE outbox ADD INDEX idx_published (published, created_at)' }
        ],
        users: [
          { user: 'root', host: 'localhost', plugin: 'caching_sha2_password', locked: false, grants: 1, created: '2025-03-12' },
          { user: 'order', host: '10.0.1.%', plugin: 'caching_sha2_password', locked: false, grants: 2, created: '2025-04-08' },
          { user: 'readonly', host: '%', plugin: 'mysql_native_password', locked: false, grants: 1, created: '2025-06-20' },
          { user: 'backup', host: '10.0.1.99', plugin: 'caching_sha2_password', locked: true, grants: 1, created: '2025-08-02' }
        ],
        grants: [
          { user: 'root', host: 'localhost', scope: '*.*', privileges: 'ALL PRIVILEGES', grantable: true },
          { user: 'order', host: '10.0.1.%', scope: 'order_db.*', privileges: 'SELECT, INSERT, UPDATE, DELETE, CREATE, DROP, INDEX', grantable: false },
          { user: 'order', host: '10.0.1.%', scope: 'order_db.outbox', privileges: 'SELECT, INSERT, UPDATE', grantable: false },
          { user: 'readonly', host: '%', scope: '*.*', privileges: 'SELECT, SHOW VIEW', grantable: false },
          { user: 'backup', host: '10.0.1.99', scope: 'order_db.*', privileges: 'SELECT, LOCK TABLES, SHOW VIEW', grantable: false }
        ]
      },
      postgres: {
        metrics: [
          { label: '当前连接数', value: '12 / 100', sub: 'max_connections' },
          { label: 'QPS', value: '86.4', sub: 'xact_commit + rollback' },
          { label: '活跃事务', value: '1', sub: 'pg_stat_activity' },
          { label: '慢查询', value: '1', sub: '超过 1s', tone: 'warn' },
          { label: '缓存命中率', value: '98.7%', sub: 'shared_buffers' },
          { label: '复制延迟', value: '12 ms', sub: 'pg_stat_replication' }
        ],
        trend: [18, 22, 20, 26, 24, 30, 28, 34, 32, 36, 33, 38],
        sessions: [
          { id: '58201', user: 'order', host: '10.0.1.21:52110', db: 'order_db', state: 'idle', time: 4, sql: '' },
          { id: '58202', user: 'order', host: '10.0.1.22:51044', db: 'order_db', state: 'active', time: 1, sql: 'SELECT id, order_no, status FROM orders WHERE status = $1 ORDER BY id DESC LIMIT 100' },
          { id: '58209', user: 'postgres', host: '10.0.1.5:49510', db: 'postgres', state: 'idle', time: 32, sql: '' },
          { id: '58214', user: 'analytics', host: '10.0.2.33:52112', db: 'report_db', state: 'active', time: 2, sql: 'SELECT dt, order_count, gmv FROM order_daily ORDER BY dt DESC' }
        ],
        users: [
          { user: 'postgres', host: 'localhost', plugin: 'scram-sha-256', locked: false, grants: 1, created: '2025-02-18' },
          { user: 'order', host: '10.0.1.%', plugin: 'scram-sha-256', locked: false, grants: 1, created: '2025-04-08' },
          { user: 'readonly', host: '%', plugin: 'md5', locked: false, grants: 1, created: '2025-06-21' },
          { user: 'analytics', host: '10.0.2.%', plugin: 'scram-sha-256', locked: false, grants: 1, created: '2025-09-02' }
        ],
        grants: [
          { user: 'postgres', host: 'localhost', scope: '*.*', privileges: 'ALL PRIVILEGES', grantable: true },
          { user: 'order', host: '10.0.1.%', scope: 'order_db.public', privileges: 'SELECT, INSERT, UPDATE, DELETE', grantable: false },
          { user: 'order', host: '10.0.1.%', scope: 'order_db.archive', privileges: 'SELECT', grantable: false },
          { user: 'readonly', host: '%', scope: 'order_db.public', privileges: 'SELECT', grantable: false },
          { user: 'analytics', host: '10.0.2.%', scope: 'report_db.public', privileges: 'SELECT', grantable: false }
        ]
      },
      oracle: {
        metrics: [
          { label: '会话数', value: '9 / 300', sub: 'v$session' },
          { label: 'QPS', value: '54.1', sub: 'User calls per second' },
          { label: '活跃事务', value: '1', sub: 'v$transaction' },
          { label: '慢查询', value: '0', sub: '超过 2s' },
          { label: '缓冲命中率', value: '97.4%', sub: 'Buffer Cache Hit Ratio' },
          { label: '表空间使用率', value: '62%', sub: 'USERS', tone: 'warn' }
        ],
        trend: [28, 31, 27, 35, 33, 38, 36, 42, 40, 45, 41, 44],
        sessions: [
          { id: '211', user: 'ORDER', host: 'JDBC Thin Client', db: 'ORDER', state: 'INACTIVE', time: 8, sql: '' },
          { id: '215', user: 'ORDER', host: 'JDBC Thin Client', db: 'ORDER', state: 'ACTIVE', time: 1, sql: 'SELECT id, order_no, status, amount FROM orders WHERE status != :1 ORDER BY id FETCH FIRST 100 ROWS ONLY' },
          { id: '219', user: 'SYSTEM', host: 'sqlplus@10.0.1.5', db: 'SYSTEM', state: 'INACTIVE', time: 46, sql: '' },
          { id: '224', user: 'REPORT', host: 'JDBC Thin Client', db: 'REPORT', state: 'ACTIVE', time: 2, sql: 'SELECT dt, order_count, gmv FROM order_daily ORDER BY dt DESC' }
        ],
        users: [
          { user: 'SYS', host: 'localhost', plugin: '口令认证', locked: false, grants: 1, created: '2025-01-15' },
          { user: 'SYSTEM', host: 'localhost', plugin: '口令认证', locked: false, grants: 1, created: '2025-01-15' },
          { user: 'ORDER', host: '%', plugin: '口令认证', locked: false, grants: 2, created: '2025-04-08' },
          { user: 'REPORT', host: '%', plugin: '口令认证', locked: false, grants: 1, created: '2025-07-11' }
        ],
        grants: [
          { user: 'ORDER', host: '%', scope: 'ORDER', privileges: 'SELECT, INSERT, UPDATE, DELETE', grantable: false },
          { user: 'ORDER', host: '%', scope: 'ORDER.PAYMENTS', privileges: 'SELECT', grantable: false },
          { user: 'REPORT', host: '%', scope: 'REPORT', privileges: 'SELECT', grantable: false },
          { user: 'SYSTEM', host: 'localhost', scope: 'SYSTEM', privileges: 'SELECT ANY TABLE, CREATE SESSION', grantable: true }
        ]
      },
      doris: {
        metrics: [
          { label: '当前连接数', value: '7 / 100', sub: 'FE 连接数' },
          { label: 'QPS', value: '132.0', sub: 'Query per second' },
          { label: '活跃事务', value: '0', sub: '导入事务' },
          { label: '慢查询', value: '2', sub: '超过 1s', tone: 'warn' },
          { label: '缓存命中率', value: '95.8%', sub: 'Page Cache' },
          { label: '平均查询耗时', value: '86 ms', sub: '最近 5 分钟' }
        ],
        trend: [88, 92, 104, 98, 112, 121, 118, 136, 128, 140, 134, 132],
        sessions: [
          { id: '301', user: 'doris', host: '10.0.1.21:51220', db: 'dw', state: 'Sleep', time: 3, sql: '' },
          { id: '302', user: 'doris', host: '10.0.2.5:49100', db: 'dw', state: 'Running · 86%', time: 2, sql: 'SELECT dt, order_count, gmv, refund_amount FROM order_daily ORDER BY dt DESC LIMIT 30' },
          { id: '305', user: 'root', host: '10.0.1.5:49720', db: '—', state: 'Sleep', time: 18, sql: '' }
        ],
        users: [
          { user: 'root', host: '%', plugin: 'mysql_native_password', locked: false, grants: 1, created: '2025-05-02' },
          { user: 'doris', host: '10.0.1.%', plugin: 'mysql_native_password', locked: false, grants: 1, created: '2025-05-08' },
          { user: 'readonly', host: '%', plugin: 'mysql_native_password', locked: false, grants: 1, created: '2025-06-19' }
        ],
        grants: [
          { user: 'root', host: '%', scope: '*.*', privileges: 'ALL PRIVILEGES', grantable: true },
          { user: 'doris', host: '10.0.1.%', scope: 'dw.*', privileges: 'SELECT, INSERT, UPDATE, DELETE, CREATE', grantable: false },
          { user: 'readonly', host: '%', scope: 'dw.*', privileges: 'SELECT', grantable: false }
        ]
      },
      sqlite: {
        metrics: [
          { label: '打开连接', value: '1', sub: '本地文件连接' },
          { label: '数据库大小', value: '48.2 MB', sub: 'order.db' },
          { label: '用户表数量', value: '4', sub: 'main schema' },
          { label: '页缓存命中率', value: '99.9%', sub: 'cache_size = 2000' },
          { label: '写事务', value: '0', sub: 'PRAGMA transactions' },
          { label: '最近查询耗时', value: '4 ms', sub: 'SELECT orders' }
        ],
        trend: [6, 4, 8, 5, 7, 4, 9, 6, 8, 5, 7, 6],
        sessions: [
          { id: '1', user: 'local', host: 'order.db', db: 'main', state: 'idle', time: 0, sql: '' }
        ]
      },
      duckdb: {
        metrics: [
          { label: '打开连接', value: '1', sub: '本地文件连接' },
          { label: '数据库大小', value: '156 MB', sub: 'analytics.duckdb' },
          { label: '用户表数量', value: '3', sub: 'main schema' },
          { label: '页缓存命中率', value: '98.1%', sub: 'Buffer Manager' },
          { label: '活动线程', value: '4', sub: 'threads = 4' },
          { label: '最近查询耗时', value: '38 ms', sub: 'SELECT order_daily' }
        ],
        trend: [14, 18, 16, 22, 19, 25, 21, 28, 24, 30, 26, 27],
        sessions: [
          { id: '1', user: 'local', host: 'analytics.duckdb', db: 'main', state: 'idle', time: 0, sql: '' }
        ]
      }
    },
    redis: {
      dbs: [
        {
          index: 0,
          keys: [
            { key: 'order:1001:status', type: 'string', value: 'PAID', ttl: 3480, bytes: 8 },
            { key: 'order:1002:status', type: 'string', value: 'CREATED', ttl: 2950, bytes: 8 },
            { key: 'order:1001:items', type: 'hash', fields: [['sku-100', '2'], ['sku-205', '1']], ttl: -1, bytes: 64 },
            { key: 'order:queue:pending', type: 'list', items: ['1002', '1003', '1004'], ttl: 120, bytes: 48 },
            { key: 'order:tags:1001', type: 'set', members: ['vip', 'coupon', 'flash'], ttl: -1, bytes: 56 },
            { key: 'order:paid:rank', type: 'zset', members: [['1001', 128], ['1003', 320], ['1004', 19.9]], ttl: -1, bytes: 72 },
            { key: 'session:9f3a', type: 'string', value: '{"uid":42,"role":"admin"}', ttl: 860, bytes: 28 },
            { key: 'config:order-timeout', type: 'string', value: '30m', ttl: -1, bytes: 4 },
            { key: 'lock:order:1002', type: 'string', value: '1', ttl: 12, bytes: 1 }
          ]
        },
        {
          index: 1,
          keys: [
            { key: 'cache:hot-orders', type: 'list', items: ['1001', '1002'], ttl: 300, bytes: 32 },
            { key: 'rate:api:10.0.1.21', type: 'string', value: '87', ttl: 58, bytes: 3 }
          ]
        }
      ]
    },
    etcd: {
      keys: [
        { key: '/order-service/config/order-timeout', value: '30m', createRev: 118, modRev: 12841, version: 3, lease: 0, bytes: 2 },
        { key: '/order-service/config/retry-max', value: '3', createRev: 118, modRev: 12837, version: 2, lease: 0, bytes: 1 },
        { key: '/order-service/config/feature/order-split', value: 'true', createRev: 120, modRev: 12840, version: 1, lease: 0, bytes: 4 },
        { key: '/order-service/instances/10.0.1.21', value: '{"host":"10.0.1.21","port":8080,"status":"healthy","weight":100}', createRev: 12901, modRev: 12890, version: 1, lease: '694d2f1a', leaseTtl: 14, bytes: 64 },
        { key: '/order-service/instances/10.0.1.22', value: '{"host":"10.0.1.22","port":8080,"status":"healthy","weight":100}', createRev: 12902, modRev: 12891, version: 1, lease: '694d2f1b', leaseTtl: 14, bytes: 64 },
        { key: '/order-service/leader', value: '10.0.1.21', createRev: 12910, modRev: 12910, version: 1, lease: '694d2f0c', leaseTtl: 9, bytes: 9 }
      ]
    },
    s3: {
      buckets: [
        {
          name: 'acme-assets', region: 'cn-north-1', objects: [
            { key: 'avatars/u-1001.png', bytes: 18842, type: 'image/png', updated: '2026-12-29 14:02', storage: 'STANDARD', etag: '"9f2c41a7"', preview: null },
            { key: 'config/feature-flags.json', bytes: 1228, type: 'application/json', updated: '2026-12-30 08:15', storage: 'STANDARD', etag: '"7b1d8e02"', preview: '{\n  "orderSplit": true,\n  "newCheckout": false,\n  "maxRetry": 3\n}' },
            { key: 'exports/orders-2026-12.csv', bytes: 2516582, type: 'text/csv', updated: '2026-12-30 02:00', storage: 'STANDARD_IA', etag: '"3c9a51f0"', preview: 'id,order_no,status,amount\n1001,NO20250101001,PAID,128.00\n1002,NO20250101002,CREATED,59.90\n1003,NO20250101003,CLOSED,320.00' },
            { key: 'docs/readme.txt', bytes: 412, type: 'text/plain', updated: '2026-12-28 17:40', storage: 'STANDARD', etag: '"5e6f20b8"', preview: 'ACME 静态资源桶\n\navatars/   用户头像\nconfig/    前端配置\nexports/   订单导出文件\ndocs/      说明文档' }
          ]
        },
        {
          name: 'order-backups', region: 'cn-north-1', objects: [
            { key: 'mysql/2026-12-29/order_db.sql.gz', bytes: 172805324, type: 'application/gzip', updated: '2026-12-29 23:30', storage: 'GLACIER', etag: '"b48c19e3"', preview: null },
            { key: 'mysql/2026-12-28/order_db.sql.gz', bytes: 169030451, type: 'application/gzip', updated: '2026-12-28 23:30', storage: 'GLACIER', etag: '"a7d320c1"', preview: null },
            { key: 'redis/2026-12-29/dump.rdb', bytes: 25165824, type: 'application/octet-stream', updated: '2026-12-29 23:45', storage: 'STANDARD_IA', etag: '"6f01e8b4"', preview: null }
          ]
        }
      ]
    },
    mq: {
      kafka: {
        topics: [
          {
            name: 'order-events', partitions: 6, groups: ['order-service', 'analytics'],
            messages: [
              { id: 'k1', partition: 2, offset: 184220, key: '1001', time: '2026-12-30 09:12:31', headers: { 'event-type': 'ORDER_PAID', 'trace-id': 'a1c3f9' }, payload: '{\n  "orderNo": "NO20250101001",\n  "status": "PAID",\n  "amount": 128.00\n}' },
              { id: 'k2', partition: 0, offset: 172104, key: '1002', time: '2026-12-30 09:12:18', headers: { 'event-type': 'ORDER_CREATED' }, payload: '{\n  "orderNo": "NO20250101002",\n  "status": "CREATED",\n  "amount": 59.90\n}' },
              { id: 'k3', partition: 3, offset: 159882, key: '1003', time: '2026-12-30 09:11:52', headers: { 'event-type': 'ORDER_CLOSED' }, payload: '{\n  "orderNo": "NO20250101003",\n  "status": "CLOSED",\n  "amount": 320.00\n}' },
              { id: 'k4', partition: 1, offset: 181430, key: '1004', time: '2026-12-30 09:13:05', headers: { 'event-type': 'ORDER_PREPARED' }, payload: '{\n  "orderNo": "NO20250101004",\n  "status": "PREPARED",\n  "amount": 19.90\n}' }
            ]
          },
          {
            name: 'payment-events', partitions: 3, groups: ['payment-service'],
            messages: [
              { id: 'k5', partition: 1, offset: 92118, key: '5001', time: '2026-12-30 09:12:33', headers: { 'event-type': 'PAYMENT_SUCCESS' }, payload: '{\n  "paymentId": 5001,\n  "orderId": 1001,\n  "channel": "alipay"\n}' },
              { id: 'k6', partition: 0, offset: 88042, key: '5002', time: '2026-12-30 09:12:20', headers: { 'event-type': 'PAYMENT_CREATED' }, payload: '{\n  "paymentId": 5002,\n  "orderId": 1002,\n  "channel": "wechat"\n}' }
            ]
          },
          {
            name: 'inventory-events', partitions: 3, groups: ['inventory-service'],
            messages: [
              { id: 'k7', partition: 2, offset: 64028, key: 'sku-100', time: '2026-12-30 09:12:19', headers: { 'event-type': 'STOCK_DEDUCT' }, payload: '{\n  "sku": "sku-100",\n  "delta": -1,\n  "stock": 842\n}' },
              { id: 'k8', partition: 0, offset: 59882, key: 'sku-310', time: '2026-12-30 09:11:53', headers: { 'event-type': 'STOCK_LOCK' }, payload: '{\n  "sku": "sku-310",\n  "delta": -3,\n  "stock": 120\n}' }
            ]
          }
        ]
      },
      rocketmq: {
        topics: [
          {
            name: 'order-topic', queues: 4, groups: ['order-consumer', 'notify-consumer'],
            messages: [
              { id: '7F000001000000000000000000000001', queue: 'Queue 0', offset: 184220, tag: 'PAID', keys: '1001', time: '2026-12-30 09:12:31', payload: '{\n  "orderNo": "NO20250101001",\n  "status": "PAID",\n  "amount": 128.00\n}' },
              { id: '7F000001000000000000000000000002', queue: 'Queue 1', offset: 172104, tag: 'CREATED', keys: '1002', time: '2026-12-30 09:12:18', payload: '{\n  "orderNo": "NO20250101002",\n  "status": "CREATED",\n  "amount": 59.90\n}' },
              { id: '7F000001000000000000000000000003', queue: 'Queue 0', offset: 159882, tag: 'CLOSED', keys: '1003', time: '2026-12-30 09:11:52', payload: '{\n  "orderNo": "NO20250101003",\n  "status": "CLOSED",\n  "amount": 320.00\n}' }
            ]
          },
          {
            name: 'notify-topic', queues: 2, groups: ['notify-consumer'],
            messages: [
              { id: '7F000001000000000000000000000011', queue: 'Queue 0', offset: 42102, tag: 'SMS', keys: '1001', time: '2026-12-30 09:12:34', payload: '{\n  "mobile": "138****2041",\n  "template": "ORDER_PAID"\n}' },
              { id: '7F000001000000000000000000000012', queue: 'Queue 1', offset: 39918, tag: 'PUSH', keys: '1002', time: '2026-12-30 09:12:20', payload: '{\n  "device": "ios",\n  "template": "ORDER_CREATED"\n}' }
            ]
          }
        ]
      },
      rabbitmq: {
        vhost: '/order',
        exchanges: ['order.events', 'dlx.notify'],
        queues: [
          {
            name: 'order.notify.queue', ready: 3, unacked: 0, consumers: 2,
            messages: [
              { id: 'r1', exchange: 'order.events', routingKey: 'order.paid', redelivered: false, time: '2026-12-30 09:12:33', headers: { 'x-retry': '0' }, payload: '{\n  "orderNo": "NO20250101001",\n  "template": "PAID"\n}' },
              { id: 'r2', exchange: 'order.events', routingKey: 'order.created', redelivered: false, time: '2026-12-30 09:12:19', headers: { 'x-retry': '0' }, payload: '{\n  "orderNo": "NO20250101002",\n  "template": "CREATED"\n}' },
              { id: 'r3', exchange: 'order.events', routingKey: 'order.closed', redelivered: true, time: '2026-12-30 09:11:53', headers: { 'x-retry': '1' }, payload: '{\n  "orderNo": "NO20250101003",\n  "template": "CLOSED"\n}' }
            ]
          },
          {
            name: 'order.dlq', ready: 1, unacked: 0, consumers: 0,
            messages: [
              { id: 'r4', exchange: 'dlx.notify', routingKey: 'order.notify.failed', redelivered: true, time: '2026-12-30 09:05:12', headers: { 'x-retry': '3', 'x-death': 'rejected' }, payload: '{\n  "orderNo": "NO20250101003",\n  "reason": "SMTP timeout"\n}' }
            ]
          }
        ]
      }
    }
  },
  connections: {
    groups: [
      { id: 'g-prod', name: '生产环境', parentId: '' },
      { id: 'g-prod-order', name: '订单服务', parentId: 'g-prod' },
      { id: 'g-prod-pay', name: '支付服务', parentId: 'g-prod' },
      { id: 'g-stage', name: '测试环境', parentId: '' },
      { id: 'g-stage-web', name: 'Web 前端', parentId: 'g-stage' },
      { id: 'g-dev', name: '开发环境', parentId: '' },
      { id: 'g-ops', name: '跳板与运维', parentId: '' }
    ],
    list: [
      { id: 'c-bastion', groupId: 'g-ops', name: 'bastion-prod', protocol: 'ssh', host: '203.0.113.10', port: 22, user: 'ops', auth: 'key', keyPath: '~/.ssh/id_ed25519', hasPassphrase: true, jumpId: '', initCmd: '', encoding: 'UTF-8', keepalive: 60, note: '生产环境跳板机' },
      { id: 'c-prod-web1', groupId: 'g-prod-order', name: 'prod-web-01', protocol: 'ssh', host: '10.0.1.21', port: 22, user: 'deploy', auth: 'key', keyPath: '~/.ssh/id_ed25519', hasPassphrase: true, jumpId: 'c-bastion', initCmd: '', encoding: 'UTF-8', keepalive: 60, note: '订单服务 Web 节点' },
      { id: 'c-prod-web2', groupId: 'g-prod-order', name: 'prod-web-02', protocol: 'ssh', host: '10.0.1.22', port: 22, user: 'deploy', auth: 'key', keyPath: '~/.ssh/id_ed25519', hasPassphrase: true, jumpId: 'c-bastion', initCmd: 'cd /srv/app && tail -n 20 logs/app.log', encoding: 'UTF-8', keepalive: 60, note: '订单服务 Web 备用节点' },
      { id: 'c-prod-db', groupId: 'g-prod-order', name: 'prod-db-01', protocol: 'ssh', host: '10.0.1.31', port: 22, user: 'dba', auth: 'password', hasPassword: true, jumpId: 'c-bastion', initCmd: '', encoding: 'UTF-8', keepalive: 60, note: 'PostgreSQL 主库' },
      { id: 'c-prod-win', groupId: 'g-prod-pay', name: 'prod-pay-win', protocol: 'rdp', host: '10.0.1.40', port: 3389, user: 'administrator', auth: 'password', hasPassword: true, jumpId: 'c-bastion', initCmd: '', encoding: 'UTF-8', keepalive: 60, note: '支付服务 Windows 运维机' },
      { id: 'c-prod-vnc', groupId: 'g-prod-pay', name: 'prod-pay-vnc', protocol: 'vnc', host: '10.0.1.50', port: 5900, user: 'vncuser', auth: 'password', hasPassword: true, jumpId: '', initCmd: '', encoding: 'UTF-8', keepalive: 60, note: '支付服务图形桌面' },
      { id: 'c-stage-api', groupId: 'g-stage', name: 'staging-api', protocol: 'ssh', host: '10.0.8.11', port: 22, user: 'deploy', auth: 'key', keyPath: '~/.ssh/id_ed25519', hasPassphrase: false, jumpId: '', initCmd: 'cd /opt/order-api', encoding: 'UTF-8', keepalive: 60, note: '测试 API 节点' },
      { id: 'c-stage-gw', groupId: 'g-stage-web', name: 'staging-gateway', protocol: 'ssh', host: '10.0.8.12', port: 2222, user: 'deploy', auth: 'password', hasPassword: true, jumpId: '', initCmd: '', encoding: 'UTF-8', keepalive: 60, note: '测试网关' },
      { id: 'c-stage-telnet', groupId: 'g-stage', name: 'staging-telnet', protocol: 'telnet', host: '10.0.8.30', port: 23, user: 'admin', auth: 'password', hasPassword: true, jumpId: '', initCmd: '', encoding: 'UTF-8', keepalive: 60, note: '测试交换机' },
      { id: 'c-stage-old', groupId: 'g-stage', name: 'staging-legacy', protocol: 'ssh', host: '10.0.8.99', port: 22, user: 'backup', auth: 'key', keyPath: '~/.ssh/id_ed25519', hasPassphrase: false, jumpId: '', initCmd: '', encoding: 'UTF-8', keepalive: 60, note: '已下线主机（演示连接失败状态）', offline: true },
      { id: 'c-dev-build', groupId: 'g-dev', name: 'dev-build', protocol: 'ssh', host: '192.168.10.20', port: 22, user: 'dev', auth: 'agent', jumpId: '', initCmd: '', encoding: 'UTF-8', keepalive: 60, note: 'Jenkins 构建机' },
      { id: 'c-dev-k8s', groupId: 'g-dev', name: 'dev-k8s-master', protocol: 'ssh', host: '192.168.10.30', port: 22, user: 'dev', auth: 'key', keyPath: '~/.ssh/id_ed25519', hasPassphrase: false, jumpId: '', initCmd: '', encoding: 'UTF-8', keepalive: 60, note: '开发 K8s 主节点' },
      { id: 'c-dev-tunnel', groupId: 'g-dev', name: 'dev-db-tunnel', protocol: 'tunnel', host: '192.168.10.30', port: 5432, user: 'tunnel', auth: 'agent', jumpId: '', initCmd: '', encoding: 'UTF-8', keepalive: 60, note: '本地 15432 → 远端 PostgreSQL' }
    ],
    sessions: []
  },
  terminal: {
    defaultShell: 'powershell',
    shells: [
      { id: 'powershell', name: 'PowerShell', cmd: 'powershell.exe' },
      { id: 'cmd', name: '命令提示符', cmd: 'cmd.exe' },
      { id: 'gitbash', name: 'Git Bash', cmd: 'bash.exe' },
      { id: 'wsl', name: 'WSL Ubuntu', cmd: 'wsl.exe' }
    ],
    sessions: [
      {
        id: 's1', name: 'order-service', shellId: 'powershell', cwd: 'C:\\work\\order-service', alive: true, pane: 0,
        history: ['mvn spring-boot:run'], histIdx: 1,
        blocks: [
          {
            cmd: 'mvn spring-boot:run', cwd: 'C:\\work\\order-service', running: true, exitCode: null,
            lines: [
              '[INFO] Scanning for projects...',
              '[INFO] Building order-service 1.4.0',
              '[INFO] --- spring-boot:run ---',
              '  .   ____          _            __ _ _',
              " /\\\\ / ___'_ __ _ _(_)_ __  __ _ \\ \\ \\ \\",
              "( ( )\\___ | '_ | '_| | '_ \\/ _` | \\ \\ \\ \\",
              ' \\\\/  ___)| |_)| | | | | || (_| |  ) ) ) )',
              "  '  |____| .__|_| |_|_| |_\\__, | / / / /",
              ' =========|_|==============|___/=/_/_/_/',
              '[INFO] Started OrderApplication in 1.284 seconds (process running for 2.105)',
              '[INFO] Tomcat started on port 8080 (http) with context path \'\'',
              '[INFO] 订单接口: http://localhost:8080/api/orders'
            ]
          }
        ]
      },
      {
        id: 's2', name: 'mvn test', shellId: 'powershell', cwd: 'C:\\work\\order-service', alive: true, pane: 0,
        history: ['mvn test -Dtest=OrderServiceTest'], histIdx: 1,
        blocks: [
          {
            cmd: 'mvn test -Dtest=OrderServiceTest', cwd: 'C:\\work\\order-service', running: false, exitCode: 0,
            lines: [
              '[INFO] Scanning for projects...',
              '[INFO] Building order-service 1.4.0',
              '[INFO] Running com.acme.order.OrderServiceTest',
              '[INFO] Tests run: 6, Failures: 0, Errors: 0, Skipped: 0',
              '[INFO] BUILD SUCCESS',
              '[INFO] Total time:  1.842 s',
              '[INFO] Finished at: 2026-12-30T09:12:41+08:00'
            ]
          }
        ]
      },
      {
        id: 's3', name: 'build', shellId: 'gitbash', cwd: '~/order-service/web', alive: true, pane: 0,
        history: ['npm run build'], histIdx: 1,
        blocks: [
          {
            cmd: 'npm run build', cwd: '~/order-service/web', running: false, exitCode: 0,
            lines: [
              '> order-web@1.0.0 build',
              '> vite build',
              'vite v5.4.0 building for production...',
              '✓ 42 modules transformed.',
              'dist/index.html                   0.48 kB │ gzip:  0.31 kB',
              'dist/assets/index-4f3a1c.css    12.36 kB │ gzip:  3.21 kB',
              'dist/assets/index-8b2f9d.js     86.41 kB │ gzip: 28.07 kB',
              '✓ built in 1.42s'
            ]
          }
        ]
      }
    ]
  },
  htmlPreview: '<!doctype html><html><head><title>订单管理</title></head><body><div style="font-family:system-ui;padding:20px"><h1 style="margin:0 0 8px;font-size:20px">订单管理</h1><p style="color:#555;margin:0">这是一个静态 HTML 预览示例页面（WebView2 渲染）。</p><table style="margin-top:14px;border-collapse:collapse;font-size:13px"><tr><th style="border:1px solid #ccc;padding:4px 8px">订单号</th><th style="border:1px solid #ccc;padding:4px 8px">状态</th></tr><tr><td style="border:1px solid #ccc;padding:4px 8px">NO20250101001</td><td style="border:1px solid #ccc;padding:4px 8px">PAID</td></tr></table></div></body></html>',
  recent: [
    { name: 'order-service', path: 'C:\\work\\order-service' },
    { name: 'demo-blog', path: 'C:\\work\\demo-blog' },
    { name: 'notes', path: 'C:\\Users\\dev\\notes' }
  ]
};
