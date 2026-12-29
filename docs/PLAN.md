# 实施计划

1. **Rust 匹配核心（TDD）**
   - 文件：`Cargo.toml`、`src/lib.rs`、`src/csv_table.rs`、`src/matcher.rs`、`src/export.rs`、`tests/matching.rs`。
   - 先写集成测试并确认红灯，再实现 CSV 解析、ppm 最近匹配、原表风格导出。
   - 验证：`cargo test` 全部通过。

2. **桌面界面**
   - 文件：`src/main.rs`、`src/app.rs`、`src/theme.rs`。
   - 实现文件选择、列选择、独立容差窗口、匹配、筛选预览、详情、导出。
   - 验证：编译、启动、截图检查。

3. **真实数据与独立复核**
   - 文件：`scripts/verify_real_data.py`（Python 标准库独立复算）。
   - 用示例两份 CSV 匹配，逐行比对 Rust 导出与 Python 结果。
   - 验证：行数、匹配数、差值一致。

4. **发布**
   - `cargo build --release`，复制 `PeakMatcher.exe` 到 `dist/`，编写使用说明。
   - 验证：release 程序启动截图，最终测试全绿。

---

## v1.1.0 增补（2026-12-28）

5. **化学注释核心（TDD）**
   - 文件：`src/chem.rs`、`src/schema.rs`、`src/matcher.rs`、`src/annotate.rs`、`src/export.rs`、`tests/chem.rs`、`tests/fixtures/`。
   - 先写 16 项集成测试再实现：分子式与加合态、ppm/Da、字段对齐与重命名指引、分类、推荐、聚合、带注释导出。
   - 验证：`cargo test --test matching`（20 项）与 `cargo test --test chem`（16 项）全部通过。

6. **界面升级与可视化**
   - 文件：`src/app.rs`、`src/charts.rs`、`scripts/ui_probe.py`、`scripts/ui_flow.py`。
   - 三标签页、容差单位切换、字段对齐弹窗、范围输入与指标卡、自绘图表与点击交互、分类阈值重算、详情页推荐与分类。
   - 验证：端到端界面流程与截图检查。

7. **真实数据快照、文档与发布**
   - 文件：`examples/real_data_check.rs`、`scripts/verify_real_data_v2.py`、`README.md`、`dist/使用说明.txt`。
   - 用 v1 发布 CSV 重建实验/数据库快照，复核 15 条匹配的化学注释；构建 release 并打包 `PeakMatcher-v1.1.0-windows-x64.zip`。

## v1.2.0 增补（2026-12-29）

1. 主题系统：`src/theme.rs` 调色板 + 浅/深两套主题，标题栏一键切换。
2. 界面美化：标题栏自绘横幅与光晕、指标卡强调色条与投影、图表顶部圆角与面积填充。
3. 自动化：`scripts/ui_probe.py` 新增 `wide_soft_buttons`（按钮自动定位，替代硬编码坐标）、`find_button(y0=…)`（跳过标题栏光晕）、深色主题青色识别；`scripts/ui_flow.py` 改为导入后重新定位数据库按钮；新增 `scripts/ui_theme_shot.py`（主题切换与深色截图）。
4. 验证：单元测试 16 + 20 项通过；`py scripts/ui_flow.py` 在美化后的构建上全流程通过；浅色与深色截图人工复核。
5. 发布：`cargo build --release`，刷新 `dist/PeakMatcher.exe` 与 `dist/PeakMatcher-v1.2.0-windows-x64.zip`。
