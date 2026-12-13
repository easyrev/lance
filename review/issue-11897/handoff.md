# 下一轮实验交接单

2026-12-13 · [Lance #11897](https://github.com/lance-format/lance/issues/11897) 相关 · 草案，未执行云端工作。

## 本轮建议的目标

先在一台 Linux x86_64 机器上回答一个问题。**调用方仍传一整批，写入器在建立大块嵌套结构数据前按顶层行分段，能否降低峰值，同时保留目标查询性能和普通表的吞吐？** 这是对 [#11769](https://github.com/lance-format/lance/pull/11769) 之后残留问题的探查。即使效果很好，也只适合说与 #11897 相关。

### 机器和版本

- 预选多伦多 northamerica-northeast2-b 的 n2-standard-32 Spot，128 GiB，100 GiB pd-balanced。第一窗口预留 4 小时，含启动、依赖、构建和实验。以约 1–2 小时编译准备、1–2 小时定向实验安排时间，未在该机型上实测工期。当前标价约 $0.69 / 4 小时。只在授权覆盖新实例后执行。保留自动销毁设置，不自动换机或延长。
- [VMISS 迁移和同步陷阱](handoff/README.md)。先按 SHA 在 GCP 准备完整公开仓库。Mac 或 VMISS 保存源码改动、日志和校验摘要。计算节点只留可再生输入、大文件和缓存。每组结束即回传。原有旧探针只负责窄列预算，别误用来验小批写入。
- 已核对的上游是 [4c96a0a](https://github.com/lance-format/lance/commit/4c96a0aac354b49d75e4d75d864b9a1d9c89de90)，Rust 1.98.1。开工前刷新主干和在途 PR。若目标路径变化，先比较差异并固定新基线。基线、补丁使用同一机器、编译选项、分配器、线程数、锁文件和数据种子。非优化构建只定位错误。临时分支隔离，不推送、不发评论、不写台账。

### 先复现，再选择改法

1. 把本次脚本用于主干绑定或相同数据分布的 Rust 探针。先对 800 MB 等长 List 和混合样本复核页布局、编码、写入峰值、写吞吐、全量扫描和点查字节。单列和加一个窄列各做对照。普通小 List、FixedSizeList、平铺 Binary 是保护组。先核清每个进程实际用量，再做受限对照，绝不预设会触发 OOM。
2. 在 [结构编码器](https://github.com/lance-format/lance/blob/4c96a0aac354b49d75e4d75d864b9a1d9c89de90/rust/lance-encoding/src/encodings/logical/primitive/structural_encoder.rs#L3691-L3712) 的序列化前后、页任务提交与完成时，采集输入缓冲、重复与定义层、任务持有字节和在途任务数。读取端另记录实际取回和仍被引用的字节。优先定位峰值出现在哪一步。
3. 现有 [宽值拆分](https://github.com/lance-format/lance/blob/4c96a0aac354b49d75e4d75d864b9a1d9c89de90/rust/lance-encoding/src/encodings/logical/primitive/wide_value_split.rs#L74-L95) 对行结构和数据类型有限制。[2.2 的结构预算处理](https://github.com/lance-format/lance/blob/4c96a0aac354b49d75e4d75d864b9a1d9c89de90/rust/lance-encoding/src/repdef.rs#L1271-L1379) 会在某些空值分布下另行拆页，[2.3 的 Planar 路径](https://github.com/lance-format/lance/blob/4c96a0aac354b49d75e4d75d864b9a1d9c89de90/rust/lance-encoding/src/encodings/logical/primitive/planar.rs#L161-L216) 还可能选择稀疏结构。若峰值发生在结构数组生成阶段，优先试提前按完整顶层行分段。若峰值来自并发持有的多个任务，先试限制同时在途的字节。不要一次混入读调度和格式变化。
4. 同一份完整输入比较原版、单项原型、调用方提前分批的参考组。32 MiB 只是仓库默认页目标和实验起点。试 16、32、64 MiB 的已有配置，不固定 40 行。单行超过目标时允许独占，不截断、不丢失空行，保持父子偏移、行号、null、空列表和投影结果。加入不同起始偏移、全空、尾部极大行、失败与取消。新旧读取器兼容性和 2.3 实验标记分别报告。
5. 先做 256 MB、800 MB、约 1 GB。稳定后再加 4,000,000,000 字节的输入。标准 [Arrow List](https://arrow.apache.org/docs/format/Columnar.html#list-layout) 用有符号 32 位元素偏移。4 GiB 的原始 int16 已是 2³¹ 个值，恰好超过普通 List 单数组终点上限。更大输入若用 LargeList 或多个数组要另列结果。记录实测页大小，别把输入总字节当物理页大小。
6. 分开写入与扫描进程，测峰值 RSS、cgroup memory.peak / memory.events、吞吐、文件体积、页数、点查实读字节与延迟。按相同顺序随机化配对，先预热再做至少 5 次，保留离散度，必要时加轮次。受限对照可先用 8 GiB、16 GiB，明确预算、进程内存与操作系统文件缓存的区别。时间、复制开销和校验开销分别统计。

### 判定和停止条件

- 同输入、同输出、同布局约束下，宽列表的写入峰值在多轮独立进程中稳定降低，并能用分配和任务生命周期解释。普通表、2.3、混合空值不能出现未解释的吞吐回退。若只对单一种子有效，或收益只出现在调用方预先分批时，停止把它当作已验证实现。
- 只要出现错行、null 与空列表混淆、读取不兼容、越界、样本不一致、交换持续发生或主机被中断，就停止该组速度比较。保留原始失败结果和最后完成的位置。2.2 混合样本的写入时间回退必须复核。若需要先集中做一项，优先把问题缩到能稳定降低内存且无吞吐倒退的布局。
- 如果主目标改为存量文件，转向 [MiniBlock 调度](https://github.com/lance-format/lance/blob/4c96a0aac354b49d75e4d75d864b9a1d9c89de90/rust/lance-encoding/src/encodings/logical/primitive/miniblock_decode.rs#L3130-L3208) 的分段加载。现实现先选择需要的块再等待本次提交的数据，并有 [逐块移交引用](https://github.com/lance-format/lance/blob/4c96a0aac354b49d75e4d75d864b9a1d9c89de90/rust/lance-encoding/src/encodings/logical/primitive/miniblock_decode.rs#L2083-L2102)。要看底层共享缓冲何时释放，不能凭 pop_front 或调用次数推断峰值。对同一旧文件比较，覆盖稀疏 take、跨块长行、解码错误和取消。
- 窄列方向另开验证。先在 Rust 用两个约 1 GB 分片、20 个整数、2 / 8 GiB 会话预算和 64 KiB 合并间隙。逐步做 1、8、32 并发，加入 0 / 1 窄列和稀疏读取对照。若要解释作者的时间差，再校准 50 ms、单请求 100 MB/s 和共享 1.25 GB/s 的模拟器。分别记录请求合并、精确重复字节、预留、等待、释放和已完成吞吐。实现不得把跨读取单元保留的字节藏进不计费缓存。

**候选简历表述**只在真正完成对照后填入实测值。示例为「在 Lance 嵌套列写入中按顶层行限制在途数据量，保留空值和超大行语义。在相同输入及内存上限下，将写入峰值由 X 降至 Y，普通列吞吐变化 Z，覆盖 2.2 与实验性 2.3。」如果最终采用其他机制，按实际实现重写。
