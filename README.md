# pt-markdown

一个可独立使用的 Rust 终端 Markdown 库。Rust 1.89，Ratatui 0.29，AGPL-3.0-only。

```sh
cargo run --locked --release --example preview
cargo run --locked --release --example preview -- --blocks
```

示例只使用内存中的文档和图片。用 `j`、`k` 滚动，`q` 退出。图标使用终端字体，Mermaid 使用运行环境的系统字体。缺少图表所需字形时优先回退到文字。数学排版使用 STIX Two Math。

## 接入

Cargo 包名为 `pt-markdown`，Rust 代码中使用 `pt_markdown`。同级项目可在 `Cargo.toml` 中添加以下依赖。

```toml
[dependencies]
pt-markdown = { path = "../pt-markdown" }
ratatui = { version = "0.29", default-features = false }
```

默认的 `terminal` 功能提供可选的终端探测和交互示例。将依赖设置为 `default-features = false` 后可使用自己的终端后端，直接传入 `Mode` 和 `CellSize`。排版本身不读取终端状态。

```rust
use pt_markdown::{CellSize, Mode, Plugins, Renderer};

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

在应用中，把 `Request` 发到工作线程，将产出的 `Update` 按帧合并。完整绘制顺序见 [examples/preview.rs](examples/preview.rs)。该示例为便于阅读，同步生成固定样本。

- `Renderer` 是可克隆的配置快照。每个文档可独立选择主题、图标、代码围栏扩展、单元格尺寸和预览提示文字。提示文字不绑定按键。菜单等纯文本区域可用 `render_text`，独立代码块可用 `code_block`，两者使用同一份样式配置。
- `Document` 保存一次排版的源码、行、代码片段和媒体位置。可按消息、文件或独立块划分文档。引用定义、脚注等跨段语法应放在同一文档。切换工作区、Host 或权限范围时创建新文档。
- `replace`、`append_batch` 和批量 `apply` 各自至多排版一次。为保证后文定义能影响前文，变更时仍解析当前文档全文。已完成的顶层代码块可复用整框排版。流式追加围栏内的代码时从上一个完整行末继续高亮。滚动时只调用 `paint`，无需重新解析。用 `resize` 更新列数，用 `configure` 更新终端模式、字体尺寸、插件和列数。
- `lines()` 返回带语义色的 Ratatui 行。直接使用 `paint` 会解析颜色并收集图片位置。自定义绘制可用 `Diagram::paint` 和 `Plugins::apply`，同一矩形只解析一次颜色。
- 所有分屏共用一帧的 `Vec<Placement>`。绘制前清空向量，在 Ratatui 刷新后用同一份 `Graphics` 调用 `sync`。切换视图可 `hide`，退出前 `clear`。隐藏纹理按终端解码像素计算，默认预算 64 MiB，可用 `with_budget` 指定。可见纹理不强制淘汰。应用自己控制文档及原始文件缓存。

## 媒体边界

1. 用 `pending(top..end)` 按行获取任务，范围可自行加入前后预取。文档内同一图片的多个位置共享 ID，正文和表格也可复用。调用方用 ID 管理在途任务。外部文件内容变化时调用 `invalidate(id)`，旧请求的结果会失效。多项变更可用 `invalidate_many` 合并重排。用 `release` 释放图像内容并保留占位尺寸。

   应用可用 `Update::cache_bytes` 估算缓存大小。跨文档复用前，应用须先核对工作区、权限范围和文件版本，再调用 `Update::reuse` 匹配目标请求的内容和渲染条件。失效的原始结果不能直接写入新文档。
2. 路径、URL、访问权限、代理、网络下载、远程文件读取和视频解码均由应用处理。`base` 用于路径显示。渲染器不会打开 Markdown 中给出的文件和 URL，SVG 的外部图像引用也不会加载。
3. 图片默认以 16∶9 占位，图形模式下限高 14 行。可用 `header` 读头，或用 `dimensions` 传入探测到的原始尺寸。传入 `render_measured` 的回调可提前提交测量。提交前用 `anchor` 记录阅读位置，提交后用 `locate` 跟随同一张图或表格行。这个锚点适用于同一份源码的媒体重排。
4. 普通图片和 GIF 向 `render` 传入编码文件，视频传入已解码的首帧 PNG 或 JPEG。需要时用 `with_duration` 加上毫秒时长。公式、Mermaid 传空切片。获取失败时由应用调用 `request.failed("[Image not found]")` 等并提交结果。只传入可信的单行静态提示，避免显示原始路径、URL 或进程输出。库对无效图片返回 `[Image decode failed]`，对渲染异常返回 `[Render failed]`。正文、表格及 `Status::Failed` 使用同一提示。可见的错误项保留行位置，应用可在预览中显示提示，或用 `invalidate` 重新加载。PNG、JPEG、GIF、WebP、BMP、ICO、SVG 均可作为图片输入。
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
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --no-default-features
cargo bench --locked --bench layout
rustup target add x86_64-unknown-linux-musl
CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
  cargo build --locked --release --target x86_64-unknown-linux-musl --example preview
```

[逐格测试](tests/parity.rs)使用从 PUA TUI 与 ptv 独立取得的共同结果，覆盖 4 种主题及 27、66、118 列，检查字符、前景色、背景色和字体修饰。媒体、视口、流式输入与插件另有测试。[性能测试](benches/layout.rs)使用内存后端，输出预热后耗时的中位数和第 95 百分位，绘制不含终端传输。

代码图标数据来自 nvim-web-devicons。第三方授权文件见 [licenses](licenses/)。
