// 启动：默认进入编辑器场景（Java 项目）
(function () {
  var OS = window.OS;
  OS.state.tabs = [
    { id: 'file:OrderService.java', label: 'OrderService.java', kind: 'editor', payload: { name: 'OrderService.java', path: 'src/main/java/com/acme/order/OrderService.java' }, preview: false },
    { id: 'file:OrderController.java', label: 'OrderController.java', kind: 'editor', payload: { name: 'OrderController.java', path: 'src/main/java/com/acme/order/OrderController.java' }, preview: false }
  ];
  OS.state.activeTab = 'file:OrderService.java';
  document.documentElement.dataset.theme = 'light';
  OS.render();
  OS.bindSubbarActions();
})();
