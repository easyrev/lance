Part of #11897

### Summary

Following up on #11713 (incremental on-demand loading for large `FullZip` pages), oversized `MiniBlock` pages (`> 64 MiB`) were still fetched in a single I/O submission and retained until their final chunk was drained. On existing files or large-batch writes containing wide `List<Primitive>` / `LargeList<Primitive>` or dense scalar pages, full scans held the entire compressed page in memory at once and early-stopping consumers paid for full-page I/O.

This PR plans and loads eligible oversized dense `MiniBlock` pages incrementally across row-complete chunk groups:

- **Row-complete load planning (`miniblock_decode/load.rs`):** Starts with a `32 MiB` initial load (scaled down via `simple_page_load_policy` under `< 2 GiB` cgroup limits, matching `FullZipScheduler`) so callers that stop early avoid fetching the whole page, then scales follow-up groups to `min(page_bytes / 4, io_buffer_size).clamp(load_bytes, 8 * load_bytes)` to keep parallel `16 MiB` range reads saturated on high-latency stores. Multi-chunk row continuations are charged before cutting so every load ends on a complete top-level row.
- **Unpinned boundary sharing (`share_last`):** When a chunk both finishes the previous list and starts the next, only that boundary chunk (`4–32 KiB`) is copied (`Bytes::copy_from_slice`) rather than slicing the shared `Bytes` allocation, allowing the preceding multi-tens-of-MiB coalesced I/O buffer to drop as soon as its rows are decoded.
- **Deadlock-free lazy follow-ups:** Matching `FullZipScheduler`, only the first load enters byte-counted I/O backpressure eagerly; follow-up loads submit lazily when polled via `with_bypass_backpressure()` so a scan continues to make forward progress when sibling columns occupy the I/O buffer waiting to complete the current batch.
- **Scoped blast radius:** Enabled only for direct, non-projected dense pages whose leaf satisfies `DataType::primitive_width().is_some()` and whose non-leaf `def_meaning` layers are all lists (`is_list()`). `FixedSizeList` / `Struct` wrappers, variable-width leaves (`Utf8` / `Binary`), `Boolean` / `FixedSizeBinary`, sparse `Planar` pages, and pages `<= 64 MiB` remain on the existing single-decoder path. No file format or public API changes.

### Benchmarks

#### 1. Linux x86_64 (`n2-standard-32`, 800 MB single-page `List<Int16>`, 1,000 rows × 400k values, format 2.2, median of 5 runs on identical file)

| Access pattern | Metric | `main` (`4b90340`) | This PR | Notes |
| --- | --- | ---: | ---: | --- |
| `batch_size=4`, full scan | Peak RSS / Wall / Requests | 1,075.7 MiB / 434.0 ms / 52 | 634.0 MiB / 353.0 ms / 55 | Same 813.28 MB across 195,313 chunks; live chunk-group peak `809.4 -> 403.9 MB` |
| `batch_size=4, readahead=1`, stop after 1st batch (4 rows) | Bytes read / 1st-batch latency / RSS | 813.28 MB / 153.9 ms / 894.2 MiB | 37.09 MB / 39.5 ms / 119.9 MiB | Caller stops dynamically after inspecting first batch |
| Default `Scanner`, full scan (`file-object-store://`) | Peak RSS / Wall | 1,089.4 MiB / 705.6 ms | 784.6 MiB / 713.6 ms | Plain local path wall: `682.3 -> 731.4 ms` (`+7.2%`; unmodified `main` on the same rows as 25 normal `32 MiB` pages is `719.8 ms`), see trade-offs below |
| Default `Scanner`, stop after 1st batch | Bytes read / Peak RSS / 1st-batch rows | 813.28 MB / 1,089.6 MiB / 10 | 440.97 MB / 622.3 MiB / 13 | Initial 128-row width probe + default `batch_readahead` |
| Explicit `limit(4)` / `take(20)` | Bytes read (Requests) | 7.15 MB (4) / 19.35 MB (22) | 7.15 MB (4) / 19.35 MB (22) | Single-load fallback; unchanged |

#### 2. Follow-up load sizing on a simulated `50 ms` RTT, `100 MB/s` per-request (`1.25 GB/s` aggregate) link (`FileReader`, same 800 MB 2.2 page, median of 3 runs)

| Profile | Mode | `main` | Fixed `32 MiB` follow-ups | Cap `128 MiB` | This PR (`cap 256 MiB`) |
| --- | --- | ---: | ---: | ---: | ---: |
| `batch_size=4, readahead=1` | Stop after 1st batch | 872.3 ms (813.3 MB) | 323.1 ms (37.1 MB) | 322.7 ms (37.1 MB) | 329.1 ms (37.1 MB) |
| `batch_size=4, readahead=1` | Full scan (wall / max active IOPs) | 1,342.2 ms / 49 | 6,389.3 ms / 2 | 2,200.3 ms / 8 | 1,736.8 ms / 13 |
| Default `FileReader` (`16 MiB` batches, `readahead=16`) | Full scan (wall / max active IOPs) | 1,019.7 ms / 49 | 5,373.2 ms / 6 | 1,880.9 ms / 8 | 1,403.3 ms / 13 |

Fixed `32 MiB` follow-ups cap each lazy load to two `16 MiB` IOPs and pay an RTT per group (`4.8–5.3×` slower than `main` on full scans); scaling follow-up loads up to `min(page/4, io_window)` keeps `13` concurrent range requests active while preserving `37.1 MB` early-stop reads.

### Known Trade-offs & Scope Boundaries

- **Local default-scan batch fragmentation (`+7–10%` plain local wall time vs. monolithic single-page `main`):** With adaptive byte-sized batching, multiple page/shard decoders produce 1-row batches across boundaries (`188 -> 208` output batches on the 1,000-row 2.2 page, `682.3 -> 731.4 ms` on plain local path; `655.9 -> 720.6 ms` on 2.3). For context, unmodified `main` reading the exact same rows written as 25 normal `~32 MiB` pages exhibits the same multi-decoder batch pattern (`206–244` batches) and takes `719.8 ms` on 2.2 (`701.0 ms` on 2.3, `711.4 ms` on `file-object-store://`), whereas reading a single monolithic `800 MB` page avoids cross-decoder transitions at the cost of holding the entire page in memory.
- **Per-column bypass vs. cross-column batch admission:** Follow-up loads bypass per-scan byte backpressure once polled (still accounted through the session `ReadMemoryBudget` I/O stats hook) rather than participating in cross-column row-aligned admission (#11897 step 3), and do not overlap follow-up I/O across shard boundaries when `readahead=1`.
- **Mid-page I/O errors:** Because leading shard decoders emit batches before later shards are fetched, a storage failure partway through an oversized page returns `Err` after already-decoded leading batches (matching multi-page files and #11713) rather than before row 0; retrying a fresh scan on the same `FileReader` succeeds cleanly.
