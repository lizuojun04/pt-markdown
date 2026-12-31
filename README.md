# pt-render

Rust 终端文档渲染库，支持 Markdown、HTML、表格、结构化数据、Mermaid 和 SVG。Rust 1.89，Ratatui 0.29，AGPL-3.0-only。

```sh
cargo run --locked --release --example preview
cargo run --locked --release --example preview -- examples/documents/field.html
cargo run --locked --release --example preview -- examples/documents/readings.csv
cargo run --locked --release --example preview -- examples/documents/telemetry.tsv
cargo run --locked --release --example preview -- --blocks examples/documents/pipeline.mmd
```

不传文件时展示内置 Markdown。用 `j`、`k` 滚动，`q` 退出。示例只读取文档所在目录及其子目录的图片，不下载网络文件。图标使用终端字体，Mermaid 和 SVG 使用系统字体。数学排版使用 STIX Two Math。

## 独立文件

`Renderer::render` 继续按 Markdown 解释输入。读取独立文件时，调用方用 `Format::from_path` 识别扩展名，或显式传入格式。无法识别的扩展名返回 `None`。

```rust
use pt_render::{Format, Renderer};

let renderer = Renderer::default();
let format = Format::from_path("page.html").unwrap();
let mut page = renderer.render_as(format, r#"<a id="lake"></a><h2>湖岸</h2>"#, 72, ".");
assert_eq!(page.fragment("#lake"), Some(0));
page.resize(32);
assert_eq!(page.lines()[0].to_string(), "## 湖岸");
```

| 文件 | 展示方式 |
|---|---|
| `.md`、`.markdown`、`.mdown`、`.mkd` | 支持流式追加、Callouts、表格、代码高亮和媒体。围栏按语言选择展示方式。 |
| `.html`、`.htm` | 从 HTML5 文档树生成标题、段落、引用、列表、链接、图片、表格和代码。表单控件提供静态文本。支持常用行内样式，不执行脚本、提交表单或进行浏览器级 CSS 排版。 |
| `.csv`、`.tsv` | 固定表头和行号，数值右对齐。支持引号、跨行字段、不同列数、自动适配宽度和横向滚动。 |
| `.json`、`.yaml`、`.yml`、`.toml` | 按源文件顺序展示键、数组下标和带类型颜色的值。`{ n }` 表示对象有 n 个键，`[ n ]` 表示数组有 n 个元素。YAML 支持多个文档，按原名展示锚点和别名。 |
| `.mmd`、`.mermaid` | 直接渲染 Mermaid 源码。图形不可用时尝试字符图，无法解析时保留源码。 |
| `.svg` | 使用 resvg 光栅化，支持 Kitty 图形和字符预览。外部及嵌入的图片引用不加载。 |

`Document::fragment` 将 HTML 的 `id` 或旧式 `a name` 定位到所属块，空锚点不占一行。重新排版后再查询即可得到新位置。`Document::diagnostic` 返回解析错误，视口同时保留原文。图形任务的状态由 `Diagram::status` 提供。

## 锚点和链接

按块读取 Markdown 时先用 `markdown::Index::new(text)` 切块，再调用 `navigation::Catalog::markdown(text, &index)` 建立全篇索引。独立 HTML 使用 `Catalog::html(text)`。索引包含标题、显式 ID、HTML 锚点和脚注的行号与字节偏移。修改文件时重建索引，窗口缩放只需重新排版可见块。

- `entries()` 按源文顺序返回条目，`find(id)` 按已解码的标识符查找。Markdown 标题支持中文、重复标题后缀及 `{#custom}`。代码示例不创建文档锚点。
- `block(raw, offset)` 为分块排版补全脚注编号，只处理解析器确认的脚注。用 `Renderer::with_footnote_returns()` 在定义后显示返回链接。
- `row(index, offset, &layout)` 定位到块内的排版行。空锚点落在块末时，阅读器可继续找下一个有内容的块。整篇排版时可直接调用 `Document::fragment("#section")`。
- `Document::links(start..end)` 按终端行查询可见链接片段，给出列、目标与本次排版中的链接编号。换行后的同一条链接共用编号。
- `navigation::target` 区分 HTTP(S)、文件和本页链接，路径与片段各解码一次。`line_range` 解析 `L37` 或 `L37-L42`。应用负责文件访问、跳转历史和打开浏览器。

## Markdown 中的预览

围栏首行只写语言名。正文和全屏视口独立排版，原文可供查看和复制。

| 输入 | 正文 | 全屏 |
|---|---|---|
| 内嵌 HTML | 直接排版 | HTML 页面 |
| `html`、`htm` | 高亮源码 | HTML 页面 |
| `csv`、`tsv` | 限高表格和未显示的行列提示 | 虚拟滚动表格 |
| `json`、`yaml`、`yml`、`toml` | 高亮源码 | 结构树 |
| `svg`、`mermaid`、`math` | 图片、图表、公式 | 复用媒体预览 |
| 其他语言 | 源码，按可用语法高亮 | 源码 |

```rust
use pt_render::{Renderer, Presentation};
let renderer = Renderer::default().with_preview_key("m");
let page = renderer.render("~~~csv\nid,name\n1,湖岸\n~~~", 64, ".");
let entry = &page.embeds()[0];
assert_eq!(entry.presentation(), Presentation::Table);
let full = entry.open(&renderer, 120, page.base()).unwrap();
assert_eq!(full.table_cell(0, 1).as_deref(), Some("湖岸"));
assert_eq!(entry.source(), "id,name\n1,湖岸\n");
```

- `markdown::Index::new` 提供顶层块、标题和引用定义的源区间。对于 `plugins().may_have_visual(raw)` 返回假的单个围栏，可直接用 `Embed::fence` 保存区间，打开预览时才提取内容。未闭合的流式围栏只显示源码。
- 合并 `Document::embeds()` 和 `Document::media()` 的行区间即可按阅读位置导航。前者用 `Embed::open` 获取独立视口，纯代码返回 `None`。图形用 `Diagram::viewer` 或 `Diagram::text`。用 `source` 获取原文，`Embed::source_lines` 获取高亮行。
- 内嵌 HTML 和 CSV/TSV 在正文与全屏间共享解析数据和源文本。HTML 围栏及结构树按需解析。源码中的链接不会发起请求，嵌入页面的图片由调用方按可见范围加载。HTML 的 `pre` 和 `code` 保留字面内容。
- 开启 `terminal` 功能后可直接使用 `preview::Grid` 维护表格光标、滚动和单元格详情。其 `draw` 输出语义颜色，宿主负责应用主题、绘制状态栏和执行复制。

## CSV 和 TSV

默认使用 `AUTO`。可用宽度从终端列数中扣去行号和分隔符，文字按显示列计宽。表头及最多 256 条均匀抽样的记录决定列宽。普通文本参考第 95 百分位长度，数值参考样本最大宽度。布尔、数值、日期、时间、路径和文本各自有宽度上限，极长的单个字段不会挤掉整张表。

| 模式 | 排版规则 |
|---|---|
| `AUTO` | 理想宽度能放下所有列时原宽显示。可读最小宽度能放下时优先压缩长字段并折行。仍放不下时整列横向滚动。 |
| `WRAP` | 强制在当前窗口换行。连每列一个宽字符都放不下时，按相同的列分组把每条记录分成几段显示。 |
| `NOWRAP` | 保留理想列宽，按列滚动。单元格过长或含换行时显示省略号，可在详情中读全。 |

[预览示例](examples/preview/table.rs) 用 `w` 轮换模式。方向键或 `h/j/k/l` 移动，`H/L` 横向翻页，`0/$` 跳首尾列，`gg/G` 跳首尾行，`Ctrl+u/d` 上下半页。`Enter` 打开单元格，`Esc` 返回。`y` 用 OSC 52 请求复制完整字段值，保留字段内的引号和换行。实际写入取决于终端剪贴板权限。

```rust
use pt_render::{Format, Renderer, TableMode, TablePosition};

let mut doc = Renderer::default().render_as(Format::Csv, "id,name,comment\n1,小明,已核对", 14, "");
doc.set_table_mode(TableMode::Auto);
let table = doc.table().unwrap();
let column = table.reveal(0, 2);
let pos = TablePosition { row: 0, column, line: 0 };
let view = doc.table_window(pos, 8).unwrap();
assert!(view.cell_area(0, 2).is_some());
assert_eq!(doc.table_cell(0, 2).as_deref(), Some("已核对"));
```

- [数据适配器](crates/pt-data/src/delimited.rs) 对原文建立记录索引，每 32 个字段保留一个偏移量。支持跨行引号和双引号转义。自定义数据源实现 `pt_render::format::Sheet`，只需返回指定记录的列区间。索引中第 0 条记录是表头。
- [排版层](src/sheet.rs) 保存列宽统计和列偏移。调用方保存光标与视口位置。对外的 `TablePosition` 和 `table_cell` 从第 0 条**数据**记录、第 0 列计数，`line` 可定位一条高记录内部的视觉行。缩放后调用 `doc.resize(width)`，再用 `table.reveal(first, cursor)` 让光标所在列可见。
- `doc.paint_at(frame, area, pos, placements)` 绘制当前视口并返回 `TableWindow`。只取布局时调用 `table_window`，`cell_area` 返回相对视口的可见矩形。表格的 `height()` 是含表头的逻辑记录数。`lines()` 会一次生成并缓存第一个横向窗口的全部行，大表滚动应使用视口接口。
- `table_cell` 返回解码后的原始字段。行末缺失字段返回 `None`，显式空字段返回空字符串。键盘、剪贴板和文件读取由应用负责。

## 架构与扩展

- [pt-reader](crates/pt-reader/src/lib.rs) 独立处理块索引、选区、滚动和左侧标记。只使用 Rust 标准库，不读取文件，不绑定键盘、终端或编辑器。
- [pt-document](crates/pt-document/src/lib.rs) 定义 `Adapter`、`Content`、`Section`、`Sheet` 和 `Value`。富文本使用成对的结构事件，锚点随段落一起布局。
- [pt-markdown](crates/pt-markdown/src/lib.rs) 负责 Markdown 语法和源区间。[pt-html](crates/pt-html/src/lib.rs) 直接遍历 HTML5 文档树，文本中的星号、美元符和缩进保持 HTML 语义。[pt-data](crates/pt-data/src/lib.rs) 负责表格和数据树。
- 根包 `pt-render` 提供 [格式选择](src/format.rs)、[文档状态](src/document.rs)、[共享排版](src/layout.rs)、主题、图标、语法高亮、媒体缓存与终端绘制。独立 HTML、表格和数据树在源码改变时解析，调整列宽、切换主题和应用图片尺寸时复用解析结果。
- 新格式可实现 `pt_render::Adapter` 并直接传给 `render_as`。自定义适配器负责提供平衡的事件、表格的按区间读取接口及安全的文本，参见[适配器测试](tests/documents.rs)。

## 按块阅读

对于按整条消息排版的阅读器，在 `Renderer` 上启用 `with_block_map()`。每次排版后，`Document::blocks()` 给出可见顶层块在 `source()` 中的原始字节范围 `bytes` 和在 `lines()` 中的终端行范围 `lines`。两个范围均左闭右开，不含块间空行。连续独立公式作为一组。流式追加、宽度变化和媒体更新后应重新读取这些范围。默认关闭此功能，单块排版的客户端不需要额外记录位置。

在同级项目中添加 `pt-reader = { path = "../pt-render/crates/pt-reader" }`。每个分屏保留一个 `Reader`，由应用把按键映射成选块操作。Markdown 文档将已有解析结果 `index.blocks` 交给 `Blocks::markdown(text, index.blocks)`，普通文本使用 `Blocks::lines(text)`。独立文件可用 `reading::Reading::new(format, text)` 取得阅读索引，传入 `Blocks::ranges(text, index.ranges.iter().cloned())`。这三个构造函数都为空文档保留一个空块。

`Reading` 以原文的 UTF-8 字节范围记录可选单元。完整 HTML 页面和同样内容的 Markdown 文件共用 HTML 分块，普通 Markdown 返回 `None`，继续使用 Markdown 索引。HTML 的 `anchors` 提供标题和片段位置，`summaries` 给出可折叠块的摘要。对 HTML 分片调用 `render_as(Format::Html, …)`，让同一源码行上的多个标签独立排版。数据树用 `tree` 按顶层项排版，CSV、TSV 以 `table` 建立列宽计划，再按可见记录调用 `record`。`preview` 保留完整原文和解析数据，供全屏预览复用。

```rust
use pt_reader::{Blocks, Extent, Reader};

let text = "第一行\n第二行\n第三行";
let blocks = Blocks::lines(text);
let mut reader = Reader::default();
reader.focus(1);
reader.start_visual();
reader.step(1, blocks.len());
reader.viewport(blocks.len(), 20, |_| Extent { rows: 1, gap: 0 }).fit();
let span = blocks.span(text, &reader.selected());
assert_eq!(&text[span], "第二行\n第三行");
```

- 实际排版时由闭包按需返回块的正文高度和后续间隔。跳到远处无需测量中间所有块。调整窗口或图片加载后调用 `fit()`，默认上下各保留视口高度的五分之一。
- `select_middle` 使用上一帧实际绘制的块坐标。`decoration` 返回调暗范围或节点与竖线的位置，界面决定用什么颜色绘制。仅移动选区时可用 `damage_since` 限定重绘范围。
- 加载历史或重读文档时，用 `remap` 将视口、光标和多选起点映射到新索引。文档解析、缓存和剪贴板仍由调用方管理。

## 接入

Cargo 包名为 `pt-render`，Rust 代码中使用 `pt_render`。同级项目可在 `Cargo.toml` 中添加以下依赖。

```toml
[dependencies]
pt-render = { path = "../pt-render" }
ratatui = { version = "0.29", default-features = false }
```

默认的 `terminal` 功能提供可选的终端探测和交互示例。将依赖设置为 `default-features = false` 后可使用自己的终端后端，直接传入 `Mode` 和 `CellSize`。排版本身不读取终端状态。

```rust
use pt_render::{CellSize, Mode, Plugins, Renderer};

let renderer = Renderer::new(Mode::Blocks)
    .with_cell_size(CellSize::new(10., 20.).unwrap())
    .with_plugins(Plugins::theme("tide"))
    .with_preview_key("m");
let mut page = renderer.render("# 观察记录\n\n", 80, "/work");
page.append_batch(["**温度** ", "$T=18$", " °C"]);
let updates = page.pending(0..24)
    .map(|job| job.render(&[])) // 这里仅有数学公式
    .collect::<Vec<_>>();
let pin = page.anchor(2);
page.apply(updates);
let top = page.locate(pin);
assert!(top < page.height());
```

在应用中，把 `Request` 发到工作线程，将产出的 `Update` 按帧合并。完整绘制顺序见 [examples/preview.rs](examples/preview.rs)。该示例为便于阅读，同步处理媒体任务。

- `Renderer` 是可克隆的配置快照。每个文档可独立选择主题、图标、代码围栏扩展、单元格尺寸和预览提示文字。提示文字不绑定按键。菜单等纯文本区域可用 `render_text`，独立代码块可用 `code_block`，两者使用同一份样式配置。
- `Document` 保存一次排版的源码、行、代码片段和媒体位置。可按消息、文件或独立块划分文档。引用定义、脚注等跨段语法应放在同一文档。切换工作区、Host 或权限范围时创建新文档。
- `replace`、`append_batch` 和批量 `apply` 各自至多排版一次。为保证后文定义能影响前文，变更时仍解析当前文档全文。已完成的顶层代码块可复用整框排版。流式追加围栏内的代码时从上一个完整行末继续高亮。滚动时只调用 `paint`，无需重新解析。用 `resize` 更新列数，用 `configure` 更新终端模式、字体尺寸、插件和列数。
- `lines()` 返回带语义色的 Ratatui 行。直接使用 `paint` 会解析颜色并收集图片位置。自定义绘制可用 `Diagram::paint` 和 `Plugins::apply`，同一矩形只解析一次颜色。
- 所有分屏共用一帧的 `Vec<Placement>`。绘制前清空向量，在 Ratatui 刷新后用同一份 `Graphics` 调用 `sync`。切换视图可 `hide`，退出前 `clear`。隐藏纹理按终端解码像素计算，默认预算 64 MiB，可用 `with_budget` 指定。可见纹理不强制淘汰。应用自己控制文档及原始文件缓存。

## 媒体边界

1. 用 `pending(top..end)` 按行获取任务，范围可自行加入前后预取。文档内同一图片的多个位置共享 ID，正文和表格也可复用。调用方用 ID 管理在途任务。外部文件内容变化时调用 `invalidate(id)`，旧请求的结果会失效。多项变更可用 `invalidate_many` 合并重排。用 `release` 释放图像内容并保留占位尺寸。

   应用可用 `Update::cache_bytes` 估算缓存大小。跨文档复用前，应用须先核对工作区、权限范围和文件版本，再调用 `Update::reuse` 匹配目标请求的内容和渲染条件。失效的原始结果不能直接写入新文档。
2. 路径、URL、访问权限、代理、网络下载、远程文件读取和视频解码均由应用处理。`base` 用于路径显示。渲染器不会打开文档中给出的文件和 URL，SVG 的外部图像引用也不会加载。
3. 图片默认以 16∶9 占位，图形模式下限高 14 行。可用 `header` 读头，或用 `dimensions` 传入探测到的原始尺寸。传入 `render_measured` 的回调可提前提交测量。提交前用 `anchor` 记录阅读位置，提交后用 `locate` 跟随同一张图或表格行。这个锚点适用于同一份源码的媒体重排。
4. 普通图片和 GIF 向 `render` 传入编码文件，视频传入已解码的首帧 PNG 或 JPEG。需要时用 `with_duration` 加上毫秒时长。公式、Mermaid、独立 SVG 传空切片。获取失败时由应用调用 `request.failed("[Image not found]")` 等并提交结果。只传入可信的单行静态提示，避免显示原始路径、URL 或进程输出。库对无效图片返回 `[Image decode failed]`，对渲染异常返回 `[Render failed]`。正文、表格及 `Status::Failed` 使用同一提示。可见的错误项保留行位置，应用可在预览中显示提示，或用 `invalidate` 重新加载。PNG、JPEG、GIF、WebP、BMP、ICO、SVG 均可作为图片输入。
5. 全屏使用 `Diagram::viewer` 或 `Viewer::image`。应用自行决定按键、选中对象、播放时钟与解码方式。用 `Viewer::frame` 传递来自可信解码器的 PNG 帧，通过 `adjust` 缩放和平移，`canvas` 绘制。图形模式先放置新帧再删除旧帧。
6. `Diagram::copy` 返回 `Payload`。原文件返回目标引用，应用解析后写入剪贴板。公式和图表可导出 PNG 或源码。复制动图或视频当前帧需提供当前 `Viewer`。字符模式复制静态图片画面时也应提供由原图构造的 `Viewer`。

## Callouts

在引用的第一行写 `[!类型]`。标记不区分大小写，同一行的文字会替换默认标题。两个独立的提示块之间留一个空行。正文支持嵌套引用、任务列表、表格和代码块。未注册的类型保留为普通引用。

```markdown
> [!WARNING] 观测前检查
> 请确认设备时间，**不要覆盖原始记录**。
>
> > [!TIP]
> > 先备份昨天的记录。

> [!TODO]
> - [x] 校准传感器
> - [ ] 复核读数
```

内置 27 个标记，各自保留名称，同组共用图标和颜色。

| 用途 | 标记 |
|---|---|
| 信息、摘要、待办 | `NOTE` / `INFO`、`ABSTRACT` / `SUMMARY` / `TLDR`、`TODO` |
| 建议、完成 | `TIP` / `HINT`、`SUCCESS` / `CHECK` / `DONE` |
| 重要、示例 | `IMPORTANT`、`EXAMPLE` |
| 警告、提问 | `WARNING` / `ATTENTION`、`QUESTION` / `HELP` / `FAQ` |
| 风险、异常 | `CAUTION`、`FAILURE` / `FAIL` / `MISSING`、`DANGER` / `ERROR`、`BUG` |
| 引用 | `QUOTE` / `CITE` |

通过 `Plugins::new` 的 `markdown.callouts` 新增类型或覆盖单个标记。省略的字段保留原值，后面的声明只覆盖指定字段。默认图标使用 Nerd Font，设为 `""` 可隐藏图标。下面的配置添加 `[!PERFORMANCE]`，并把 `[!TIP]` 的标题改为中文。

```json
[{
  "id": "observation",
  "markdown": {
    "callouts": {
      "performance": {"title":"Performance","icon":"󰓅","color":"#74D6C1","quote":"┃"},
      "tip": {"title":"建议"}
    }
  }
}]
```

## 样式与协议

支持标题、粗斜体、删除线、高亮、任务列表、嵌套引用、GitHub Alerts、脚注、常用 HTML、文件和网页链接、带语言图标的高亮代码、对齐表格、行内与独立公式、Mermaid。表格单元格可混排图片、视频封面、GIF 首帧和公式。

`Plugins::theme` 提供 `terminal`、`tide`、`night`、`plain`。用 `Plugins::new(&manifests, "lab")` 注入声明式扩展。每个渲染器单独解析，无全局可变配置。模板使用 `$0` 表示整行，`$1` 至 `$9` 对应字段，`$$` 表示字面量美元符号。模板输出只能交给内置目标。

```json
[{
  "id": "lab",
  "theme": {"base":"tide","colors":{"h3":"#E08BA0","bold":"#74D6C1"}},
  "icons": {"code":{"sensor":{"glyph":"◇","color":"#74D6C1"}}},
  "markdown": {
    "fences":{"measure":"render:measurements","graph":"mermaid","py":"code:python"},
    "renderers":{"measurements":{"target":"table","split":"|","header":"Name\tValue","line":"$1\t$2"}}
  }
}]
```

| 模式 | 使用场景 |
|---|---|
| `Kitty` | Kitty 图形协议直连，含 SSH 透传 |
| `Tmux` | Kitty 与 tmux，含 SSH 后启动的 tmux。tmux 3.3 及以上需启用 `allow-passthrough` |
| `Blocks` | 无图形协议时使用彩色半块字符 |
| `Mono` | 单色明暗字符。自动探测遇到非空 `NO_COLOR` 时使用 |

## 验证

```sh
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets --all-features -- -D warnings
cargo test --workspace --locked --all-features
cargo test --workspace --locked --no-default-features
cargo test --locked --example preview
cargo bench --locked --bench layout
cargo bench --locked --bench sheets
rustup target add x86_64-unknown-linux-musl
CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
  cargo build --locked --release --target x86_64-unknown-linux-musl --example preview
```

[逐格测试](tests/parity.rs)使用从 PUA TUI 与 ptv 独立取得的共同结果，覆盖 4 种主题及 27、66、118 列，检查字符、前景色、背景色和字体修饰。媒体、视口、流式输入与插件另有测试。[性能测试](benches/layout.rs)使用内存后端，输出预热后耗时的中位数和第 95 百分位，绘制不含终端传输。[表格基准](benches/sheets.rs) 使用 120×32 的内存终端，分别测量索引和列宽统计、首屏、随机纵向滚动、缩放重绘与横向移动。输入数据在计时前生成。

代码图标数据来自 nvim-web-devicons。第三方授权文件见 [licenses](licenses/)。
