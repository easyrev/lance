# 11897 相关实验记录 · 按需加载大型 MiniBlock

[原交接单](handoff.md) 按字节保存。交接单的时间与未运行状态指准备期。本目录记录 2026-12-13 UTC 的实际运行。

## 版本

| 用途 | 分支 | 提交 |
| --- | --- | --- |
| 实现 | `perf/11897-miniblock-stream` | `bac2587d7fa31ab00b8e3660698efd17e1cf5b8b` |
| 计时 | `perf/11897-miniblock-stream` 的被测版本 | `1a63a89babcb178d523858ea71b5e990df3ea1d7` |
| 审查 | `review/11897-miniblock-stream` | 本提交，可用 `git rev-parse HEAD` 读取 |
| 上游基线 | `lance-format/lance main` | `4b90340970d88fe350d812c5fc41d05cad321a51` |
| 配套审查 | `review/11897-wide-list-groups` | 对应另一实现 |
| 上游 PR | 未发起 | — |

计时均对照只含一个改动的二进制。写入计时版本 544e463 和实现分支顶端 4029fd9 在 `writer_tests.rs` 以外的文件一致。读取计时与交付版本均为 1a63a89。文件读取器与布局的版本分别保存在每条记录的 `variant` 与 `origin` 字段。写入布局稀疏查询一栏的读取器始终为基线。两份补丁都应用时只做测试，未把组合版当成单项计时。

## 环境与命令

- [Linux](linux/logs/env.log) 使用一台多伦多 N2 Spot，32 个逻辑 CPU，128 GiB 标称内存，100 GiB pd-balanced，ext4，无交换分区。主表使用本机合成数据和文件对象存储。默认配置另测本地普通路径。
- [Mac](tests/mac-env.log) 为 M1 Pro，10 核，32 GiB，macOS 27.0.1。Rust 1.98.1，Cargo.lock 固定，基准用 `release-no-lto` 并关闭调试信息，库测试用 `ci`。没有以跟踪程序计时。
- [Linux 按时间排序的原始命令](linux/jobs.json) 有 66 条作业，含开始、结束、退出时间、命令与退出码。每个正式计时作业与其余作业的时间区间无交叠。包级命令及参数见 [方法](METHODS.md) 和 [实际运行脚本](bench/)。
- [Mac 来源](tests/verified-mac-trees.json)、[命令与输出](tests/leaf-run.log)、[数据集回归](tests/leaf/integration-run.log)、[计时记录](mac/logs/)、[原始行](mac/results/) 逐项保留。审查副本中本机家目录前缀换为 `$HOME`，原始 Linux 清单和 JSONL 未更改。

```sh
python3 bench/verify.py
```

## 数值

Linux 两套汇总共 2238 次进程操作，含短批并行度试验，Mac 主矩阵和复测共 584 次。数目包括预热和行为检查，下面的中位数与范围只取重复轮，输入为 800,000,000 字节，默认 32 MiB 页目标。按 4 行指定批次，只有标注自然首批的行未设置批量。请求数是 Lance 对象存储层统计。

| 2.2 等长单列 | 版本 | 实测提交 | 次数 | 中位数 | 最小值至最大值 | 交接单对应项 | 原始记录 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 全扫峰值 MiB | 基线 | `4b90340970d88fe350d812c5fc41d05cad321a51` | 5 | 1,075.73 | 1,058.78–1,081.88 | 旧文件读取 | [JSONL](linux/results/leaf/main-leaf.jsonl) |
| 全扫峰值 MiB | 读取候选 | `1a63a89babcb178d523858ea71b5e990df3ea1d7` | 5 | 634.01 | 608.13–665.67 | 旧文件读取 | [JSONL](linux/results/leaf/main-leaf.jsonl) |
| 全扫 ms | 基线 | `4b90340970d88fe350d812c5fc41d05cad321a51` | 5 | 433.96 | 418.69–436.40 | 全扫时长 | [JSONL](linux/results/leaf/main-leaf.jsonl) |
| 全扫 ms | 读取候选 | `1a63a89babcb178d523858ea71b5e990df3ea1d7` | 5 | 353.04 | 334.05–354.77 | 全扫时长 | [JSONL](linux/results/leaf/main-leaf.jsonl) |
| 取 4 行 MB | 基线 | `4b90340970d88fe350d812c5fc41d05cad321a51` | 5 | 813.28 | 813.28–813.28 | 提前停止 | [JSONL](linux/results/leaf/main-leaf.jsonl) |
| 取 4 行 MB | 读取候选 | `1a63a89babcb178d523858ea71b5e990df3ea1d7` | 5 | 37.09 | 37.09–37.09 | 提前停止 | [JSONL](linux/results/leaf/main-leaf.jsonl) |
| 取 4 行 ms | 基线 | `4b90340970d88fe350d812c5fc41d05cad321a51` | 5 | 153.91 | 152.71–154.96 | 首批耗时 | [JSONL](linux/results/leaf/main-leaf.jsonl) |
| 取 4 行 ms | 读取候选 | `1a63a89babcb178d523858ea71b5e990df3ea1d7` | 5 | 39.50 | 39.02–40.09 | 首批耗时 | [JSONL](linux/results/leaf/main-leaf.jsonl) |
| 自然首批 MB | 基线 | `4b90340970d88fe350d812c5fc41d05cad321a51` | 5 | 813.28 | 813.28–813.28 | 不指定批次 | [JSONL](linux/results/leaf/defaults/default.jsonl) |
| 自然首批 MB | 读取候选 | `1a63a89babcb178d523858ea71b5e990df3ea1d7` | 5 | 440.97 | 440.97–440.97 | 不指定批次 | [JSONL](linux/results/leaf/defaults/default.jsonl) |
| 自然首批行数 | 基线 | `4b90340970d88fe350d812c5fc41d05cad321a51` | 5 | 10.00 | 10.00–10.00 | 不指定批次 | [JSONL](linux/results/leaf/defaults/default.jsonl) |
| 自然首批行数 | 读取候选 | `1a63a89babcb178d523858ea71b5e990df3ea1d7` | 5 | 13.00 | 13.00–13.00 | 不指定批次 | [JSONL](linux/results/leaf/defaults/default.jsonl) |

[格式、保护组、受限对照与点查](DETAILS.md) 给出逐组次数、中位数和最小最大值。[库测试明细](tests/ci.csv) 分开列出前期与交付提交。组合版在 Linux 和 Mac 的成功项数分别为 10,383 和 10,330。Mac 的 Dataset 成功项数另计 222。Linux [超大列表](linux/logs/leaf/ci/opt-test_jumbo_list.log)、[超大字符串](linux/logs/leaf/ci/opt-test_jumbo_string.log)、[宽 FixedSizeList](linux/logs/leaf/ci/extra-fsl.log) 单独运行。

## 偏差、异常和未覆盖范围

- 按开工时的主干锁定基线，最后的 [上游差异](tests/upstream-range.log) 和 [补丁应用记录](tests/upstream-apply.log) 单独存档。原交接单列的是准备期的 4c96a0a，实际基线为 4b90340。后续主干 bc6b83f 仅核对补丁能否应用，未在该提交上运行测试。
- 交接单中的写入、旧文件读取分别建立分支。二者都没有修改文件格式。旧文件读分段只在可确定行边界的稠密、定宽原始类型叶子上启用。写入保留 blob schema 路径。2.3 仍按实验格式统计。
- 8 和 16 GiB 受限组每种配置各 3 次，主对照各 5 次，2.2 混合样本另有 12 对交错复测。按用户要求停止新增实验，40 亿字节组在第一个操作完成前终止，退出码 143，原始文件 0 行，未计入汇总。未测该规模下的受限组。Mac 上的 scaled 编译已中止，未启动该版本的计时。未完成页目标、I/O 窗口、跨配置预算和多宽列扫描，未测交付版 FileReader 模拟网络。Mac 的逐请求模拟只涉及原版读取器与两种写入布局。原始大文件由脚本再生。两次早期含空值嵌套输入超出编码范围，正式样本收窄单行长度，含空值组只覆盖回退。
- 返回非零的 Linux 作业包括 `large-tests` (1), `shared-test` (101), `tiny` (1), `guard-init` (1), `combined-check` (1), `leaf-tiny` (1), `time-stress` (143)。保留历史输出。未优化的超大输入测试超时，后用优化构建单独运行。首次共享会话的取消行数断言期望恰好 4 行，实际会少于 4 行。修订后核对首批 1 到 4 行。早期取消测试的模拟写入器在重复 poll 后返回错误，改为保持等待后重复验证。Mac 曾有测试目标重叠导致筛选为 0 项，重新隔离构建并核对每轮实际选中的两项。
- [固定维度父项](linux/nested.csv)、[两层列表](tests/list-depth.csv)、[逐请求范围](tests/point.csv)、[UTF-8](tests/text.csv)、[Int32](tests/scalar.csv)、[读取错误](linux/fault.csv)和[解码错误](tests/decode-fault.csv)单独列出。旧读取原型出现了背压等待、固定维度父项与变长输出的异常。仅用于诊断的 512 字节门槛下有 1 项相邻小页请求合并断言不成立。原本 1 次变为 20 次，另 4 项逐值检查退出码为 0。正常门槛下该项退出码为 0。错误前已交付的行数在版本间有差异。新文件的稀疏读取请求数也有差异。
- 未运行真实云存储、真实训练负载、全工作区和所有特性组合。没有对跨读取单元窄列缓存、跨列逐批准入或移除读取单元作改动。未发布、认领或更新台账。

## 文件核验

[SHA-256 清单](SHA256SUMS) 覆盖本审查目录内除清单自身外的文件。[云端文件摘要](linux/sources.sha256) 覆盖原机回传的 Linux 日志与输入输出记录。审查目录不重复打包仓库本身、云机资料或邮件补丁。
