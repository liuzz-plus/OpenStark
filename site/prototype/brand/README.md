# OpenStark 系列产品标识

## 规则

- 骨架：256×256 外层产品色斜向渐变圆角底板（圆角 60）+ 左上偏移的深色前景块（圆角 44，右下露出产品色边形成叠层）+ 右上角柔光斑 + 前景块内描边高光；白色几何粗体代号位于前景块内。
- 代号：主产品取 `OS`；子产品取 `OS` + 子产品名首字母（`OpenStark-Bus` → `OSB`，`OpenStark-Cache` → `OSC`）。字形按统一字高（CAP）缩放、按归一化宽度表（O 0.92 / S 0.86 / B 0.86 / C 0.94）平衡各字母视觉重量并紧凑字距（S、C 用描边加粗笔画），代号整体在前景块内水平垂直居中，宽度最多占前景块内宽 196。
- 尺寸：≥ 32px 使用完整代号；≤ 20px 退化为 `OS`，用产品色区分（`*-small.svg`）。
- 颜色：主产品色为克莱因蓝 `#002FA7`；子产品各固定一个颜色：OSB `#0B6E4F`、OSC `#7A3E9D`，不随界面强调色变化。渐变与高光灯效由 `generate.js` 按产品色自动派生。
- 界面强调色：应用内部所有强调色（选中态、主按钮、链接）跟随用户设置，默认克莱因蓝 `#002FA7`。

## 生成与资产

- `generate.js`：按规则生成全部 SVG（`node 原型/v2/brand/generate.js`），改字形/配色只改这里。
- `app-os.svg`：主产品彩色图标。
- `app-osb.svg` / `app-osc.svg`：子产品彩色图标。
- `app-*-small.svg`：小尺寸（≤20px）退化版。
- `app-*-mono.svg`：单色版（透明底，`fill="currentColor"`）。
- `brand.js`：原型内联数据（由 SVG 同步生成，`window.OpenStarkBrand`）。
- `../brand-preview.html`：亮/暗底多尺寸预览页。

## 新增子产品

1. 在 `generate.js` 的 `products` 中追加 `{ code, letters, color }`。
2. 运行 `generate.js`，再按同样字段同步 `brand.js` 与 `brand-preview.html`。
3. 子产品颜色单独固定，不复用主产品色。
