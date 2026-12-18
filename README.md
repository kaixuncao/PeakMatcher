# 质谱峰匹配工作台（PeakMatcher）

一个离线运行的 Windows 桌面工具：通过交互窗口导入实验 CSV 与数据库 CSV，设置负向/正向允许偏差（ppm），为每条实验 `m/z` 找到容差内绝对误差最小的数据库记录，并按实验表原有风格导出 CSV。

- 桌面程序：**Rust + egui/eframe 原生界面**，单个 `PeakMatcher.exe`（约 3.8 MB），无需安装、无需联网、数据不上传。
- 配套脚本：Python（真实数据独立复核、界面冒烟测试），Rust 测试见 `tests/`。
- 发布包：`dist/PeakMatcher-v1.0.0-windows-x64.zip`

![匹配结果界面](artifacts/screenshots/07_results.png)

## 直接使用

1. 解压 `dist/PeakMatcher-v1.0.0-windows-x64.zip`，双击 `PeakMatcher.exe`。
2. 在「01 实验数据 CSV」点击 **选择实验数据 CSV**，选择如 `F:\数据注释\实验数据.csv`。程序自动跳过开头 `#` 元数据、识别分隔符，并默认选中 `m/z` 列。
3. 在「02 数据库 CSV」点击 **选择数据库 CSV**，选择如 `F:\数据注释\数据库.csv`，默认选中 `mz` 列。两份文件的数值列均可在下拉框中改选。
4. 点击 **设置容差并匹配**，在弹出的独立窗口中填写负向允许偏差（≤ 0）和正向允许偏差（≥ 0），例如 `-10` 与 `+10`；可用 ±5 / ±10 / ±20 / ±50 / ±100 ppm 快捷预设，按 Enter 确认或 Esc 取消。
5. 在结果区按「全部 / 已匹配 / 未匹配 / 数值无效」筛选；点击任意行，在下方查看该数据库记录的完整字段（超长文本界面预览前 700 个字符，导出文件保留全文）。
6. 点击 **导出结果 CSV**，默认保存到实验文件所在目录，文件名 `<实验文件名>_ppm匹配结果.csv`。勾选「仅导出已匹配」可只导出命中记录（默认不勾选，保留全部实验行）。

![容差设置窗口](artifacts/screenshots/06_tolerance_dialog.png)

## 匹配口径

对实验值 x 与数据库值 y（要求 y > 0）：

```
差值(Da)  = x - y
差值(ppm) = (x - y) / y × 1,000,000
```

- 负向允许偏差 `lower ≤ 0`，正向允许偏差 `upper ≥ 0`，且 `lower > -1,000,000`。
- 命中条件：`lower ≤ 差值(ppm) ≤ upper`（含边界）。
- 在**所有命中记录**中取 `|差值(ppm)|` 最小者；若绝对误差相同，取数据库数据行号更小者（数据库行号从 1 开始，不计注释和表头）。
- 实验 `m/z` 缺失、非数字或 ≤ 0 → `数值无效`；数据库数值列中非数字或 ≤ 0 的值不参与匹配。
- 没有命中记录 → `未匹配`。

## 导出格式（沿用实验表样式）

以 `F:\数据注释\实验数据.csv` 为例，导出文件：

- 保留原文件开头的 8 行 `#` 元数据、分号分隔符、原有 4 列和全部 153 行，顺序不变；
- 在原始列后追加 6 列：`匹配状态`、`匹配数据库行号`、`数据库m/z`、`差值(Da)`、`差值(ppm)`、`绝对差值(ppm)`；
- 再追加数据库全部 25 个字段，列名加 `DB_` 前缀（如 `DB_formula`、`DB_adduct`、`DB_ion`、`DB_moleculeNames`）；
- 未匹配 / 数值无效的行，匹配相关列与数据库列留空；
- 输出 UTF-8 BOM，便于 Excel 正确显示中文表头；分隔符与换行风格沿用实验输入。

示例导出见 [`artifacts/real_data_ppm_match_release.csv`](artifacts/real_data_ppm_match_release.csv)（由 release 程序经界面导出）。

## 对示例数据的实际结果（容差 -10 ~ +10 ppm）

| 项目 | 数值 |
| --- | --- |
| 实验记录 | 153 条（4 列，8 行元数据） |
| 数据库记录 | 30,790 条（25 列，2 行元数据；全部 m/z 有效） |
| 已匹配 | **15 条**（命中率 9.8%） |
| 未匹配 | 138 条 |
| 数值无效 | 0 条 |
| 导出文件 | 153 行 × 35 列，32,644 字节 |

前几条命中示例：

| 实验 m/z | 数据库 m/z | 差值 (Da) | 差值 (ppm) | 数据库行号 | 数据库命中摘要 |
| ---: | ---: | ---: | ---: | ---: | --- |
| 732.5950 | 732.5902 | +0.004833 | +6.5966 | 15299 | PC(O-15:0/18:1(6Z)) |
| 757.5770 | 757.5753 | +0.001720 | +2.2702 | 28739 | PA(22:0/18:1(11Z)) |
| 760.6240 | 760.6215 | +0.002532 | +3.3295 | 24338 | PE(O-22:0/16:1(9Z)) |
| 772.5530 | 772.5487 | +0.004303 | +5.5705 | 29713 | PS(O-18:1(13Z)/18:2(9Z)) |
| 774.5570 | 774.5526 | +0.004443 | +5.7367 | 23407 | GlcCer(iso-t17:0/22:6(4Z... |

> 提示：±10 ppm 对示例数据较严格；如需更多候选，可在界面中改用 ±20 ppm 或更宽的非对称范围后重新匹配。

## 界面截图

| 导入两份 CSV 后 | 已匹配记录表 | 数据库详情 |
| --- | --- | --- |
| ![](artifacts/screenshots/05_ready.png) | ![](artifacts/screenshots/09_matched_table.png) | ![](artifacts/screenshots/11_detail_final.png) |

## 验证

```bash
# 20 项核心集成测试（解析、ppm 公式、非对称容差、边界、最近匹配、并列、导出）
cargo test

# 用独立 Python 标准库实现逐行复核 release 程序经界面导出的真实数据结果
py scripts/verify_real_data.py artifacts/real_data_ppm_match_release.csv
```

复核输出：

```
experiment: 153 rows, 4 cols, metadata=8
database:   30790 rows, 25 cols, metadata=2
export:     153 rows, 35 cols, metadata=8, BOM=True
PASS: all 153 experiment rows verified; 15 matched, 138 unmatched.
PASS: metadata, delimiter, original columns, appended DB fields and numeric values all match independent calculation.
```

## 从源码构建

环境：Windows x64、Rust（本机使用 `stable-x86_64-pc-windows-gnu`，不依赖 MSVC）与 Cargo。

```bash
cargo test
cargo build --release
# 产物：target\release\PeakMatcher.exe
```

Rust 依赖：`csv`、`encoding_rs`、`eframe`/`egui_extras`（原生界面）、`rfd`（系统文件对话框）。首次构建需要联网下载 crate；构建完成后程序运行完全离线。

## 项目结构

```
Cargo.toml / Cargo.lock
src/
  lib.rs          核心库入口
  csv_table.rs    CSV 解析、编码/分隔符检测、数值列识别
  matcher.rs      ppm 计算、容差校验、排序索引与最近匹配
  export.rs       原表风格导出
  main.rs         程序入口、窗口图标
  app.rs          桌面交互界面
tests/matching.rs 20 项核心测试
scripts/
  verify_real_data.py  独立 Python 复核
  ui_smoke.py          界面自动化冒烟辅助
docs/DESIGN.md    设计规格
docs/PLAN.md      实施计划
dist/             发布 exe、使用说明与压缩包
artifacts/        示例导出与界面截图
```

## 说明与边界

- 本工具当前处理 CSV / TSV / TXT 文本表格，不直接读取 `.xlsx`；实验数据的 `#` 元数据仅保留在导出文件顶部。
- 每条实验记录只输出**一条**最近的数据库记录；不列出容差内全部候选。
- 数据量较大时（如数万行数据库）导入在界面线程内同步完成，通常为秒级；结果全部在内存中处理。
- 界面文字依赖 Windows 自带中文字体（优先 `msyh.ttc`，依次回退黑体/等线/宋体）。
