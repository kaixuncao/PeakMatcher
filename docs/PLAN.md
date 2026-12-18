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
