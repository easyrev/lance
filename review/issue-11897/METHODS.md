# 复跑与指标定义

## 固定输入

- 上游基线为 `4b90340970d88fe350d812c5fc41d05cad321a51`，写入和读取分别基于它。正式性能测量使用写入 `544e46338a758d5519986b9d576deaf72ceabb9f` 和读取 `1a63a89babcb178d523858ea71b5e990df3ea1d7`。交付的写入分支顶端为 `4029fd944d3fc563ced8fca4ce21cbb9a8a389b7`，只改了一处取消测试的模拟写入器。对比 [实测补丁](patches/write-measured.patch)、[测试修订](patches/cancellation-test.patch) 和 [交付补丁](patches/write.patch) 可重建两次写入提交。较早的读取版本 `e2a95c05f932de7f104c295842b6fb76b3ec2248` 只保留为对照。实测发现大字符串跨段输出可能超过目标，遂用 [叶子类型修订](patches/read-leaf.patch) 限定到 Arrow `primitive_width()` 返回实际宽度的类型，并重跑主矩阵。开发用 Rust 1.98.1 与原仓库锁文件，锁文件摘要为 `c760afc24631d45996169b4bd530382c76da6fcb8e3f12e1236c8ad672d9a660`。合并检查把两份补丁都应用到基线后再跑库测试，没有混入单项性能对照。
- 单列 `List<Int16>` 基准有 1,000 行，每行 400,000 个值，恰为 800,000,000 字节。混合样本的 1,000 个长度固化在 [lengths.txt](bench/lengths.txt)，共 391,722,412 个值、783,444,824 字节，有 24 行 null、27 行非 null 的空列表，最长一行 34 MiB。输入值由 [wide_probe.rs](bench/wide_probe.rs) 中的整数函数生成。新文件和旧文件均使用合成数据，不能当作真实训练分布。
- `base/base` 表示原版布局和原版操作，`write/write` 表示写入分支整批写入，`write/base` 表示原版读取分段写出的文件，`base/read` 表示读分支读取原版文件。`group/base` 表示调用方先切小批，再用原版写入或读取。结果中的 `origin` 决定文件来源，`variant` 决定运行的二进制。
- 2.2 与实验格式 2.3 分开统计。共用一个批量输入时，只对顶层宽列表按完整行分段。默认页目标为 32 MiB 未压缩值。文件页还含编码开销。单行超大、已有缓冲前缀或特殊结构可以超过目标。写入只处理平均可见值大于 32 KiB 且超过目标的多行顶层原始类型列表，最多并行四段，超过目标的单行单独占用一组，邻接的零长度或 null 行可能随它编码。读取按已选块的存储字节规划。大于 64 MiB 的可分多行 MiniBlock 页首段目标 32 MiB，后续使用页大小四分之一和 I/O 窗口两者的较小值，限制在 32 到 256 MiB。窗口未知时维持 32 MiB，显式 0 表示 I/O 窗口不限。跨块长行必须读完，实际值可以超过目标。只在允许独立安排的直接稠密结构上启用，排除了结构投影、blob、稀疏子流、父层不能确定顶层边界的嵌套结构和无固定原始类型宽度的值。`List<Int16>` 的叶子为 `Int16`。UTF-8、Binary 和 FixedSizeBinary 都不会仅凭字节长度被视为这种叶子。

## 测量与复核

[测试驱动](bench/matrix.py) 为每个操作启动独立进程，主矩阵随机顺序种子为 11897。2.2 混合样本另用种子 21589 做 [12 对顺序平衡复测](bench/mixed_repeat.py)。每对连续完成两个写入，再用原版扫描两个文件。先写原版和先写候选各 6 对。复测单独列出，不并入主表。第 0 轮做预热和覆盖验证，`rep > 0` 才进入汇总。每组记录最小值、四分位数、中位数和最大值，比例按两组中位数相除。另存每轮配对百分比。没有跨平台混合计时。Linux 为单机本地 ext4，读路径主要是 `file-object-store://` 加 64 KiB block，另以本地文件路径作正确性检查，默认配置组另计时。本段的主表未清空系统页缓存，也未附加模拟延迟。多次读取可能命中缓存。

| 指标 | 怎么读 |
| --- | --- |
| `peak_rss` | 单次独立进程 `getrusage` 峰值字节，写入包含完整输入，采样在额外检查文件结构之前。与 cgroup 内存峰值分开。 |
| `elapsed_s` | 写入从进入 Dataset::write 到返回，不含样本生成与输入哈希。读取从创建流或调用 take 到消费结束，含结果校验。单独记录 `verify_s`，它可能与后台读取重叠。 |
| `first_s` | 首批到达时刻，结果校验之前。只读首批时，关闭流后立即读取 I/O 计数。 |
| `read_bytes` 和 `read_iops` | 打开数据集后到操作结束的 Lance 对象存储层计数，包含数据和必要元数据。无法据此判断物理磁盘操作、云服务请求账单或单页归因。 |
| `layout` | 额外打开文件元数据，页数和页字节统计对应第一物理列，`other_pages` 为其余列各自页数。 |
| `read_budget` | 会话预算预留统计，执行完毕检查 `final` 和 `waiters`。它和系统的内存上限含义不同。 |
| `cgroup` | 读写各放进单独的 systemd 临时服务，核对 `memory.max` 与 `memory.swap.max=0`。峰值可能含文件页缓存和启动测试的进程，事件记录单独保存。 |
| `take` 和 `sparse` | 20 个索引，含重复和乱序。前者逐次调用，后者一次取完。每个值都与应有的行号、偏移和内容比较。 |

全扫按行核对长度、null、窄列，流式计算所有值的 BLAKE3，再与原始输入及另一版本比较。范围读、点查和首批读逐值核对。原版读取新布局，另用读分支做稀疏访问与投影。不同进程使用同一套合成值，`main-same-file` 在第 0 轮的同一个旧文件上随机交替读取。时长随分配器、缓存和排队变化。单次结果只用于检查行为。


[独立校验器](bench/reference.rs) 没有链接 Lance 或 Arrow。它按行号计算期望的子项值，逐个写入小端字节，在 256 KiB 缓冲中计算 BLAKE3。不读取写出的文件或运行时数组。对应的 [核对脚本](bench/reference.py) 检查实际结果中所有完整、首批、范围、逐个及乱序批量读取的值哈希。null 和空行的偏移、长度、有效位及整数列仍由探针单独断言。空值字节串的哈希没有办法区分 null 和空列表。

Linux 运行过 `bash linux.sh build base write read` 后，在新实验目录可用下列命令编译参考程序。Mac 使用 `shasum -a 256` 校验文件。

```sh
deps="$PWD/target/release-no-lto/deps"
rustc -O --edition 2024 -L "dependency=$deps" --extern blake3="$(find "$deps" -name 'libblake3-*.rlib' -type f | head -1)" reference.rs -o bin/reference
python3 reference.py --reference bin/reference --out reference.csv results/*.jsonl
```

## 默认参数与阈值

- [主矩阵](bench/matrix.py) 明确设置 `batch_size(4)` 和按序扫描，取首批时还把批次与分片预读设为 1。点查与稀疏取数直接调用 `take`。宽行的 4 行一次便于观察第一组数据的生命周期。显式设置行数会影响扫描器按字节估算的默认批量。
- [默认扫描](bench/defaults_run.py) 使用 [单独生成的客户端](bench/default_probe.py)。参数为 0 时省略 `batch_size`、`scan_in_order`、`batch_readahead` 和 `fragment_readahead`。不设批次或 I/O 环境变量。比较 `scan` 全部消费、`first` 自然首批后停止和 `head4` 在扫描前直接指定 `limit(Some(4), None)`。三者需要的行数不同。分别在普通路径和 64 KiB 的文件对象存储路径执行。每个操作新开进程，记录真实批次行数和数据哈希。启动时写入文件的两次操作只用于生成样本。
- 本轮不含 I/O 窗口参数扫描。默认扫描的早期脚本检查的是另一变量，正式命令在脚本外显式清除了 `LANCE_DEFAULT_IO_BUFFER_SIZE`，见[原命令](linux/logs/time-leaf-defaults.cmd)。
- [Mac 触发边界](bench/threshold.py) 覆盖两种列表、两种格式。固定 2,048 行时子项为每行 16,383、16,384、16,385 个 Int16。固定每行 32,768 项时共 511、512、513 行。每个样本两次写和八次读取，核对页数、窄列布局、内容与稀疏查询。这 240 个操作不用于比较耗时。
- 内容哈希只覆盖 Int16 值的字节并保留输出顺序。输入哈希与非整批读取的校验分别在相应操作中进行。混合样本、各宽度和点查选择各有独立期望值。可选的重新计算程序一次只生成一小块数据。

## 独立跟踪

[跟踪注入](bench/trace_inject.py) 只修改单独的实验副本。带跟踪二进制不用来比较速度。写入在序列化后记录重复、定义层的长度乘以 2，还记录计划的页任务持有的稠密层字节与任务数。稀疏规划可以丢弃前面临时生成的层数组。读取把交付块包装进带引用计数的所有者，组内最后一个引用释放时才扣整组字节。该计数包含保守估计，未包含小块边界副本、缓存、读前队列、字典、解码结果或分配器保留空间。RSS 和跟踪各看各的。Mac 读取不到 Linux 的 `/proc` 时，跟踪日志末列 0 表示无该项数据。

[真实队列检查](bench/pressure_probe.rs) 使用 8 MiB I/O 缓冲。先取得 4 行，暂不消费一个更高优先级的 8 MiB 请求，再用低优先级请求确认确有阻塞。继续读到第 96 行或一次等待超过 3 秒。放开占用后同时驱动扫描与对照请求，确认都能继续。本次对比私有读原型和最终候选，初版见 [初版补丁](diagnostics/initial-reader/read-v1.patch)。这里的阻塞只在私有原型中观察到。最终版的首段走正常队列，消费者等待后续段时才走已有的背压旁路。这个旁路没有提供会话内跨列的逐批准入和统一记账。

## 如何找到对应的版本

- 正式测量用 [Linux 数据](linux/results/leaf/) 和 [独立进程日志](linux/logs/leaf/)。原版、写入候选和读取候选分别叫 `base`、`write` 和 `read`，每行有二进制 SHA-256。正式写入候选的构建及单项测试在 [grouped](linux/logs/grouped/)，它与 [第一轮分组输入](linux/logs/adaptive/inputs.sha256) 的写补丁相同。交付写入分支的单项测试在 [final](linux/logs/final/)。读取单项测试在 [leaf/ci](linux/logs/leaf/ci/)，最终组合在 [leaf/final](linux/logs/leaf/final/)。三者独立编译。除了明确标注的读写交叉验证，性能数值对应各自单独的改动。
- [Linux 首版](linux/results/) 根下的 JSONL 用串行写和固定 32 MiB 的读取原型。[第二轮](linux/results/grouped/) 已更新写入，读取仍是固定大小。[第三轮](linux/results/adaptive/) 使用旧读候选 e2a95c0，[旧默认参数](linux/results/defaults/) 也是这个版本。它们和 [Mac 早期版本](diagnostics/) 均未混入正式统计。早期的首个读取原型只用于说明修复经过。Linux 首次读构建前已更换早期补丁，版本由 [替换记录](linux/logs/patch-revision.log) 核对，不能只看环境日志开头的文件摘要。
- [单机增量准备](bench/leaf-setup.sh) 在同一个基线上重新编译读端。原版、写端和若干早期对照使用先前生成的同一可执行文件，每份都对照旧记录校验了 SHA-256。写入分支的生产代码完全相同，唯一新增差异只落在测试模拟器。记录中的 `read-safe` 是各阶段的名称，`logs/leaf/` 下才是 1a63a89，模拟器和嵌套测试的 `read` 是早期固定 32 MiB 版本。主矩阵区分方法为 `origin/variant`。激活背压与跟踪的旧文件另查 [固定文件摘要](linux/logs/leaf/fixtures.sha256)。写端跟踪、原版读端跟踪和压力 v1 的对照取自原始日志，未作为新样本重复统计。
- [Mac 正式结果](mac/audit.json) 来自相同版本的两个候选，主对照包含一列宽列表和一列整数，交错复测只用一列混合列表。与 Linux 单列主表分别汇总。同机的编译、单项和合并检查见 [tests](tests/)。Linux 使用 32 个逻辑 CPU、双线程核心、无交换分区和 ext4，完整工具版本见 [环境日志](linux/logs/env.log)。没有固定 CPU 频率、独占物理主机或主动清系统缓存。
- `peak_rss` 观察进程，`cgroup.memory.peak` 还可能包括文件页缓存、内核和运行脚本。一个会话的 `read_budget` 只表示其预留。不同计量层不可相减来推算究竟是哪个库或页面持有了某些字节。点查、首批等短耗时易受调度噪声影响。所有比例均据样本计算，没有运行真实客户负载。

## 附加验证

- [UTF-8 回归](bench/large_text.rs) 写出超过 64 MiB 的单个稠密页，逐字节校验 16,384 行与隔行选择，比较 1、4、16 MiB 三个目标下的批次、容量和请求。对比 [旧版](tests/text-early.csv) 与 [修订后](tests/text.csv)。容量取自 Arrow 数组的 `get_buffer_memory_size`，含预留空间，不作 RSS。首次实验中只匹配编码名称的判断在原版 2.3 上失败，改为验证实际 chunked 值编码并重跑。
- [放大相邻页测试](bench/large_scalar.rs) 固定三个 80 MiB 的 Int32 输入批，每个页数据缓冲 84,049,920 字节，强制 MiniBlock 值编码，2.3 核对 Planar 分块且非稀疏。采用实际交付阈值。先读一次再清统计，分别测 1 MiB、256 MiB 输出目标下的全扫、间隔 65,536 行取 65,536 行、首批即停。覆盖 2.1、2.2 和 2.3。两个版本分别生成等值文件，逐值比较行号函数，共 [36 条观测](tests/scalar.csv)。每种组合仅 1 次，文件算法和预读会影响请求数。这组不用于平台耗时比较。
- [Mac 逐请求核查](bench/point_matrix.py) 用原版 `Dataset::take`，两种格式各两种样本，原版和交付算法写出的布局各一份。同一套 20 个索引含 19 个不同位置，分别一次取完或连续 20 次调用。并列原版、只加记录器和加模拟延迟的记录器。采用实际 `file-object-store://`、64 KiB 块。记录器在 `get_opts` 返回后对结果范围建模和计数，随后的本机数据读取还有系统调用开销。初始化、枚举缓冲区和重新计算文件 SHA-256 在计时之外。每个进程校验每一项内容。56 次试运行单列，正式 296 次中包括 8 次写文件、48 次预热、240 次计时。每组单独校准，传输参数见下文。原始区间为左闭右开，统计和 Lance 请求数、读字节数逐次相等。详见[记录](tests/point/point.jsonl)、[校验器](bench/check_points.py)与[汇总](tests/point.csv)。
- 每个请求按它与列元数据所列页缓冲的字节交集分类。只和页内最大缓冲重合的记 `largest_only`，只和其他缓冲重合的记 `other_only`，两种都有记 `both`，与任何页缓冲都无交集记 `outside`。[2.2 等长 MiniBlock 的缓冲定义](https://github.com/lance-format/lance/blob/4b90340970d88fe350d812c5fc41d05cad321a51/rust/lance-encoding/src/encodings/logical/primitive/miniblock_decode.rs#L2134-L2178)对应块元数据、编码数据、重复索引。此样本的每一页有三个缓冲，编号 1 最大，编号 0 和 2 在两侧。跨相邻页的一次读取只算一次。其他样本的最大缓冲一律只按大小描述。读取区间只能证明请求覆盖了哪些字节，物理设备操作、真实云服务计费和具体计算耗时未被隔离。
- [共享会话](bench/shared_check.rs) 在真实 Dataset 上让四路扫描共用会话。两种格式各 7 组，分别选用 256、2048、8192 MiB 预算，不同编号的扫描拿到首批后退出，另有无人退出的对照。按 320 行完整扫描或首批 1 至 4 行判定。[24 路测试](bench/contend.py) 让消费者保留首批 100 ms，每种格式各取消 1 路，检查其他 23 路全量哈希。使用独立的 32 GiB 无交换 cgroup。等待时长是各次等待的总和，不能当作墙钟时间。允许短时超额预留，报告实际峰值与结束时的预留数。`overdrawn_bytes` 采用 [上游的累加方式](https://github.com/lance-format/lance/blob/4b90340970d88fe350d812c5fc41d05cad321a51/rust/lance-io/src/read_budget.rs#L611-L615)，累加每次透支准入的字节数。要看峰值超出多少，应比较 `peak_reserved_bytes` 和会话预算。
- [故障注入](bench/failure_probe.rs) 在覆盖文件 100 MiB 处的取数请求注入一次错误。以 32 MiB 读取窗口、两种队列和两种格式分别运行原版及候选。检查错误到达消费者，随后在同一个 `FileReader` 上**发起新扫描**核对全部值。这里没有自动续传。原版与候选在错误之前交付的行数可以不同。
- [解码出错](bench/decoder_fault.sh) 在独立测试树的 `DecodeMiniBlockTask::decode` 入口对块编号 9000 注入一次执行错误，单页 80 MiB，目标批量 262,144 行。基线和读取候选各自运行 2.1、2.2、2.3。核对报错消息、错误前交付的每个值，随后从同一个 reader 重新扫描并逐值校验。[6 个样本](tests/decode-fault.csv) 均在交付 9,175,040 行后报错，从头重读各 20,971,520 个值正确。该故障由测试主动返回，没有制造磁盘损坏。正式分支不含注入代码。
- [两层嵌套列表](bench/list_depth.rs) 使用偏移 4 的 `List<List<Int32>>`。稠密组每个格式 263 行，其中一行包含 9,437,187 个 Int32 的子列表。含空值组 2,603 行，含 null、空行和空子项。分别测整扫、跨间隔、合成大批、单行批量与提前停止。两版 3 个格式共 [60 组观察](tests/list-depth.csv)，逐行比较 51,324 行。稠密组为单页，2.2 的同一首批 3 行取回 131,770,848 与 33,051,080 字节。含空值组均为 835 个小页，只能验证回退。两次早期样本强制指定 MiniBlock，原版写入时分别报告单行 84,541、33,541 个重复与定义层超过可编码范围。两组均未生成可读文件。保留了[第一次](tests/list-depth-initial/base.log)和[第二次](tests/list-depth-capped/base.log)失败。正式样本把含空值的每个子列表改为 2,400 至 3,599 个值，允许 null 或空行，稠密样本保留超长行。
- [真实固定维度父项](bench/nested_fsl.rs) 每个父行含 3 或 5 个结构体，每个结构体含 64 个整数。单页最大缓冲超过 64 MiB。把两种格式、两种维度、两个起点、两种读取批量合成 16 个用例。对每个用例在原版生成的同一文件上分别跑原版、固定段原型、候选。退出码 101 的记录保留原始错误。诊断用的 [512 字节首段](bench/small-groups.sh) 只改变独立工作树，另复制上游样本做 [值核对](bench/tiny_values.py)。未采用降低后的阈值，也没有删除原断言。
- 传输模拟参数为每次 50 ms、单请求 100 MB/s、合计 1.25 GB/s。正式补丁只引用上面的 Mac 点查记录。Linux 早期 [FileReader 模拟](linux/summaries/pre-leaf/wire-sim.csv) 使用不同的读取版本，未与正式结果合并。没有使用真实云对象存储。
- 本轮按用户要求停止，Linux 的 [40 亿字节作业](linux/logs/time-stress.job) 在第一条记录生成前退出，[状态码 143](linux/logs/time-stress.exit)，[原始文件](linux/results/leaf/stress.jsonl) 为 0 字节。没有该规模的内存、耗时或受限结果。保留停机记录，校验脚本要求该文件为空。Mac 的 scaled 增量编译中止，未跑该版本计时，未纳入补丁。未运行最终版页目标和 I/O 窗口扫描、多宽列计时、独立预算扫描及额外布局查询。脚本中可选的未运行配置均不计入汇总。上游 bc6b83f 只做过补丁应用检查。

## 与基线的反向核对

[写入对照](diagnostics/negative/write-negative.patch) 与 [读取对照](diagnostics/negative/read-negative.patch) 只向基线添加测试。前者 8 项未通过，未出现预期的分段或独立大行。后者预期把构造的页分成 3 组，基线只得到 1 组。它们是新能力的区分测试。原版不满足新增断言本身不能判定为上游已有正确性错误。

[写入并行度扫描](linux/summaries/root/summary.csv) 用一列宽 List 和一列整数，在同一台机器交错运行 6 种方案，每组预热后测 3 次。批内后台版本调用已有 `spawn_eagerly`，其注释明确说明丢弃返回任务不会取消编码。交付版在 `FuturesOrdered` 内驱动一组任务，不额外启动该后台任务。比较这两种实现时需要同时考虑失败与取消路径。正式分支还把超大行放在单独的一组。

[较小输入下的并行度](linux/short-groups.csv) 复用了上述运行时可配置的写入器 `tune`。原版 `base` 与固定上限的 `write` 由正式计时目录提供。每组另跑同时 1、2、4 段的对照。各方案仍传入一整批，使用 32 MiB 页目标，所有输出均由原版完整读回。正式数据中的 `tune` 记录为这次诊断，按 `origin` 分开，不能与真实交付版本的实测次数合并。运行时可配置程序来自先前的写入实验。它是判断调整方向的证据，无法代替重新编译新实现后的测试。

[负载过小的诊断](bench/small-groups.sh) 把原始测试样本所见的切分门槛临时调到 512 字节，保留原上游断言。这会人为拆开本来可以一次合并的相邻小页。单独运行复制的内容断言，对比每一个值。在 1a63a89 上强行降低门槛后，10,368 项有 1 项失败。10 个小页本应合并成 1 次读取，实测 20 次。另有 4 个独立逐值对照通过。保留[失败日志](linux/logs/leaf/ci/leaf-tiny.log)及[逐值检查](linux/logs/leaf/ci/tiny-values.log)。交付补丁只允许超过 64 MiB 的页进入分段判断，正常门槛下这项断言通过。主矩阵、合并测试和所有计时都使用交付参数。

## 仓库还原与复跑

本目录是本地审查分支的记录，省略归档包和邮件形式的补丁。使用已有的 Git 仓库和下列命令在全新目录准备实验输入。可用 `git rev-parse HEAD` 读取本地审查提交，`git rev-parse HEAD^` 读取对应实现提交。

```sh
python3 bench/prepare_replay.py /tmp/lance-linux-run --diagnostics
```

准备脚本仅复制实验文件，不创建任何云资源。Linux 运行脚本依赖 Rust 1.98.1、protoc、CMake、clang、cargo-nextest、Python 3 和 32 个可用逻辑 CPU。计时探针用上游 release-no-lto profile，设置 `CARGO_PROFILE_RELEASE_NO_LTO_DEBUG=0`，不改锁文件。普通矩阵运行示例依次为

```sh
cd /tmp/lance-linux-run
bash linux.sh prepare
bash linux.sh build base write read
bash linux.sh matrix pilot 0 pilot
bash linux.sh matrix check 0 check
bash linux.sh matrix main 5 main
bash linux.sh matrix size 5 size
bash linux.sh matrix protect 5 protect
sha256sum mixed_repeat.py matrix.py > logs/repeat.sha256
python3 -u mixed_repeat.py >logs/mixed-repeat.log 2>&1
python3 summarize.py results/*.jsonl --logs logs --out .
bash linux.sh test write read
bash default-build.sh .
(cd defaults && env -u LANCE_DEFAULT_IO_BUFFER_SIZE -u LANCE_DEFAULT_BATCH_SIZE -u LANCE_DEFAULT_FRAGMENT_READAHEAD -u LANCE_DEFAULT_BATCH_READAHEAD python3 -u defaults_run.py --reps 5 >logs/default.log 2>&1)
python3 summarize.py results/defaults/*.jsonl --logs logs/defaults --out summaries/defaults
bash check_final.sh repo check-final . target-ci all
export CARGO_TARGET_DIR="$PWD/target-ci"
bash check_dataset.sh check-final/both dataset-logs .
bash large_text.sh repo large-text . text-logs
bash large_scalar.sh repo large-scalar . scalar-logs
bash decoder_fault.sh repo decode-fault . fault-logs
bash list_depth.sh repo list-depth . depth-logs
unset CARGO_TARGET_DIR
```

已有同名输出时，矩阵拒绝覆盖，重跑请换标签。Linux 实际的总命令顺序、开始与结束、退出码见 [jobs.json](linux/jobs.json)。每个计时组单独占用实验机，检查与其他记录的作业无重叠。真正的主表文件名是 `main-leaf.jsonl`，行内仍为 `main`。`pilot` 和 `check` 只有行为检查，测量时排除。大规模和受限组要先确认磁盘与内存余量，无交换的受限组依赖 systemd、cgroup v2 和 `sudo -n systemd-run`。别将 4,000,000,000 字节写成 4 GiB。后者对 Int16 是 2³¹ 个值，超出普通 Arrow List 的有符号 32 位偏移上限。

[受限对照](linux/results/leaf/cgroup.jsonl) 单独使用 `bash linux.sh matrix cgroup 3 cgroup`。每个上限含 60 个进程，主表单列与受限组多一列整数的结果分开统计。

在上面的 Linux 新目录使用正式版本复查跟踪和压力。原版与正式读分支在这里叫 `base` 与 `read`，旧方案的补丁名为 `read-fixed.patch`。跟踪脚本插入计数器，只用来解释数据生命周期。故障脚本另用无计数器的程序。

```sh
bash linux.sh trace-build base write read read-before
bash linux.sh trace-run
python3 summarize_trace.py logs --out trace.csv
bash pressure-linux.sh
bash shared-build.sh
python3 -u shared_run.py shared2
bash contend.sh
bash fault-build.sh base read-safe
for ver in 2.2 2.3
do
  for q in standard lite
  do
    for v in base read-safe
    do
      timeout -k 15 120 "bin/fault-$v" "$PWD/tmp/trace-$ver-list.lance" "$q" "$v" >"logs/fault/$ver-$q-$v.log" 2>&1
    done
  done
done
bash nested-build.sh base read-safe
python3 -u nested_run.py --tag fixed --policies base,read-safe
```

用 `--history` 代替 `--diagnostics` 另开一个新实验目录，可以按原始名称复现三版读对照。此时根目录的 `read.patch` 是有缺陷的旧试验，`write.patch` 是串行试验，`read-safe.patch` 是 e2a95c0，`write-fast.patch` 是 544e463。`write-stable.patch` 和 `read-stable.patch` 才对应两个交付分支。完成 prepare、trace-build 和 trace-run 后，运行 `bash nested-build.sh base read read-safe` 与 `python3 -u nested_run.py --tag final` 会保留 8 条预期的旧版错误。分层目录的原始命令见 [Linux 日志](linux/logs/)，其中包含针对一次性机器的内部路径，不能直接在常用仓库里执行。

[Mac 源文件复核](tests/verified-mac-trees.json) 覆盖两个旧基准工作树、新读基准、独立读库测试和合并测试。用 [文件校验程序](bench/confirm_sources.py) 逐个比较 Git 对象与实验工作树的文件内容，并核对变更文件集合及 Cargo.lock。

Mac 上在完成三种二进制准备的新目录内，按下列命令单独运行逐请求检查。`writers` 应含已校验的 `bin/base`、`bin/write` 及 `logs/{base,write}.sha256`。实际取自上述 Mac 计时目录。新编译的记录器使用同一公开基线和未改动的库代码，仅新增示例程序。

```sh
writers="$PWD"
bash point_build.sh repo point target
(cd point && bash ../point_run.sh "$writers" pilot)
(cd point && bash ../point_run.sh "$writers" point)
```

Mac 在新目录可用 [build-mac.sh](bench/build-mac.sh) 从基线全量重建。增量复验使用了与 Linux 相同的写入版本选择，复用经过 SHA 校验的原版和写入器，单独编译 1a63a89 的读取程序。采用 [recheck_mac.sh](bench/recheck_mac.sh) 分组记录系统换页。独立交错复测使用 [repeat_mac.sh](bench/repeat_mac.sh)，在没有其他本地实验进行的时段运行，另存这一组的起止快照。Mac 的库与 Dataset 验证用 [check_leaf_mac.sh](bench/check_leaf_mac.sh)，和计时程序分开 Cargo target。各自的起止时间见 [Mac 测试](tests/leaf-run.log) 和 [Mac 基准](mac/logs/)。只复核现有结果时，运行 `python3 bench/verify.py`。该脚本只读交付目录，在临时目录中重算汇总。若给出 `--reference` 并提供按上面方法构建的参考程序，还会重新逐值计算期望哈希。Mac 编译时链接器提示异常展开表过大，该项没有做独立的异常展开性能测试。
