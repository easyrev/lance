# Issue 10526: structural-bounded-page-encodes — execution record

Handoff: [handoff.md](handoff.md) (verbatim, GCP identifiers redacted). This record states facts only; reviewers judge them.

## Branches and commits

| Role | Ref | Commit |
| --- | --- | --- |
| Pure PR | `perf/10526-structural-bounded-page-encodes` | `4d50e1c1eaff8426eae10bedafa27a7aed614ea6` |
| Review | `review/10526-structural-bounded-page-encodes` | this commit (`git rev-parse HEAD`) |
| Upstream baseline | `upstream/main` | `4dfe9c6093fc95b0ac140b3397a4b5ea696132ef` |
| Upstream PR | pending creation | — |

Sibling approaches (if any): `review/10526-wide-value-page-split`, `review/10526-decode-readahead-byte-budget`, `review/10526-reader-sliced-and-mixed-bridging`, `review/fullzip-variable-shared-buffers`

## Environment

- Benchmark VM: GCP Compute Engine Spot `n2-standard-64` in `us-central1-a` (`<gcp-project>`), Intel Xeon 2.80 GHz, 2 sockets × 16 cores × 2 threads = 64 vCPUs across 2 NUMA nodes, 251 GiB RAM, 0 swap, 100 GB `pd-ssd` boot disk (`auto-delete`), dedicated `64 GiB` `tmpfs` reserved for `.lance` benchmark output files (`host.txt`).
- OS & toolchain: Ubuntu `24.04.5 LTS` `x86_64`, Linux `7.0.0-1022-gcp`, `cgroup v2`, `rustc 1.98.1 (48a229cea 2026-09-01)`, `cargo build --profile release-with-debug --locked`.
- Isolation: Each run executed sequentially in a fresh child cgroup with `taskset -c 0-(n-1)` and `LANCE_CPU_THREADS=n` (`n in {4, 8, 64}`), rotating `main`, `win8`, `win16` by one position each round.

## Commands run

```bash
bash build.sh
sudo bash matrix.sh
python3 verify.py
cargo fmt --all -- --check
cargo clippy --all --tests --benches -- -D warnings
cargo nextest run -p lance-file -p lance-encoding
```

## Results

`results.json` contains `144` runs (`90` runs at `64` vCPUs with `N = 10` rounds × `3` arms × `3` workload/version cells, plus `54` runs at `4` and `8` vCPUs with `N = 3` rounds × `3` arms × `3` cells). Committed code `4d50e1c1eaff8426eae10bedafa27a7aed614ea6` sets `MAX_IN_FLIGHT_PAGES = 16` (`get_num_compute_intensive_cpus().clamp(1, 16)`, matching `win16`).

| Metric | Build | Tested commit | Runs | Median | Min–max | Handoff criterion | Raw data |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `64vCPU` `W2` `v2.2` — MiB/s (pooled 3915.4, pooled Δ +0.00%, paired Δ +0.00%) | `main` | `4dfe9c6093` (unbounded) | 10 | 3992.4 | 3418.1–4162.1 | 64-vCPU W2 4.39 GiB Zstd LargeUtf8 (N=10) | `results.json`, `summary.json` |
| `64vCPU` `W2` `v2.2` — VmHWM MiB / cgroup peak MiB (`sha` `5293f806c526`, `pi` `9f96e63a5a55`) | `main` | `4dfe9c6093` (unbounded) | 10 | 6049.7 / 6962.8 | 5989.4–6163.7 / 6872.0–6993.5 | 64-vCPU W2 4.39 GiB Zstd LargeUtf8 (N=10) | `results.json` |
| `64vCPU` `W2` `v2.2` — MiB/s (pooled 3612.4, pooled Δ -7.74%, paired Δ -6.31%) | `win8` | `4d50e1c1ea` (`cap = 8`) | 10 | 3657.6 | 3144.2–3927.2 | 64-vCPU W2 4.39 GiB Zstd LargeUtf8 (N=10) | `results.json`, `summary.json` |
| `64vCPU` `W2` `v2.2` — VmHWM MiB / cgroup peak MiB (`sha` `5293f806c526`, `pi` `9f96e63a5a55`) | `win8` | `4d50e1c1ea` (`cap = 8`) | 10 | 5195.7 / 6270.4 | 5167.5–5244.2 / 6243.1–6318.8 | 64-vCPU W2 4.39 GiB Zstd LargeUtf8 (N=10) | `results.json` |
| `64vCPU` `W2` `v2.2` — MiB/s (pooled 3765.2, pooled Δ -3.84%, paired Δ -4.57%) | `win16` | `4d50e1c1ea` (`cap = 16`, committed) | 10 | 3771.4 | 3435.1–4370.4 | 64-vCPU W2 4.39 GiB Zstd LargeUtf8 (N=10) | `results.json`, `summary.json` |
| `64vCPU` `W2` `v2.2` — VmHWM MiB / cgroup peak MiB (`sha` `5293f806c526`, `pi` `9f96e63a5a55`) | `win16` | `4d50e1c1ea` (`cap = 16`, committed) | 10 | 5401.0 / 6459.1 | 5328.3–5461.4 / 6387.5–6537.1 | 64-vCPU W2 4.39 GiB Zstd LargeUtf8 (N=10) | `results.json` |
| `64vCPU` `W1` `v2.2` — MiB/s (pooled 1200.1, pooled Δ +0.00%, paired Δ +0.00%) | `main` | `4dfe9c6093` (unbounded) | 10 | 1263.3 | 917.0–1552.3 | 64-vCPU W1 2.0 GiB random LargeBinary v2.2 (N=10) | `results.json`, `summary.json` |
| `64vCPU` `W1` `v2.2` — VmHWM MiB / cgroup peak MiB (`sha` `ae6858300a74`, `pi` `9d8b805a3325`) | `main` | `4dfe9c6093` (unbounded) | 10 | 4075.6 / 4196.1 | 3510.9–4134.0 / 4191.0–4214.7 | 64-vCPU W1 2.0 GiB random LargeBinary v2.2 (N=10) | `results.json` |
| `64vCPU` `W1` `v2.2` — MiB/s (pooled 1319.3, pooled Δ +9.94%, paired Δ +2.70%) | `win8` | `4d50e1c1ea` (`cap = 8`) | 10 | 1341.2 | 1208.3–1423.6 | 64-vCPU W1 2.0 GiB random LargeBinary v2.2 (N=10) | `results.json`, `summary.json` |
| `64vCPU` `W1` `v2.2` — VmHWM MiB / cgroup peak MiB (`sha` `ae6858300a74`, `pi` `9d8b805a3325`) | `win8` | `4d50e1c1ea` (`cap = 8`) | 10 | 2454.6 / 4282.5 | 2422.5–2476.4 / 4247.6–4308.1 | 64-vCPU W1 2.0 GiB random LargeBinary v2.2 (N=10) | `results.json` |
| `64vCPU` `W1` `v2.2` — MiB/s (pooled 1417.6, pooled Δ +18.13%, paired Δ +12.50%) | `win16` | `4d50e1c1ea` (`cap = 16`, committed) | 10 | 1427.2 | 1306.1–1508.4 | 64-vCPU W1 2.0 GiB random LargeBinary v2.2 (N=10) | `results.json`, `summary.json` |
| `64vCPU` `W1` `v2.2` — VmHWM MiB / cgroup peak MiB (`sha` `ae6858300a74`, `pi` `9d8b805a3325`) | `win16` | `4d50e1c1ea` (`cap = 16`, committed) | 10 | 2838.9 / 4419.0 | 2749.1–2859.7 / 4327.4–4441.2 | 64-vCPU W1 2.0 GiB random LargeBinary v2.2 (N=10) | `results.json` |
| `64vCPU` `W1` `v2.3` — MiB/s (pooled 1163.2, pooled Δ +0.00%, paired Δ +0.00%) | `main` | `4dfe9c6093` (unbounded) | 10 | 1216.9 | 938.0–1397.1 | 64-vCPU W1 2.0 GiB random LargeBinary v2.3 (N=10) | `results.json`, `summary.json` |
| `64vCPU` `W1` `v2.3` — VmHWM MiB / cgroup peak MiB (`sha` `ac65a770b037`, `pi` `04d9baddba6b`) | `main` | `4dfe9c6093` (unbounded) | 10 | 4107.0 / 4187.8 | 3888.8–4253.8 / 4186.6–4338.6 | 64-vCPU W1 2.0 GiB random LargeBinary v2.3 (N=10) | `results.json` |
| `64vCPU` `W1` `v2.3` — MiB/s (pooled 1281.2, pooled Δ +10.14%, paired Δ +5.21%) | `win8` | `4d50e1c1ea` (`cap = 8`) | 10 | 1262.9 | 1182.2–1409.9 | 64-vCPU W1 2.0 GiB random LargeBinary v2.3 (N=10) | `results.json`, `summary.json` |
| `64vCPU` `W1` `v2.3` — VmHWM MiB / cgroup peak MiB (`sha` `ac65a770b037`, `pi` `04d9baddba6b`) | `win8` | `4d50e1c1ea` (`cap = 8`) | 10 | 2447.1 / 4273.6 | 2435.2–2531.3 / 4260.5–4358.7 | 64-vCPU W1 2.0 GiB random LargeBinary v2.3 (N=10) | `results.json` |
| `64vCPU` `W1` `v2.3` — MiB/s (pooled 1384.1, pooled Δ +18.99%, paired Δ +15.65%) | `win16` | `4d50e1c1ea` (`cap = 16`, committed) | 10 | 1398.7 | 1232.1–1486.5 | 64-vCPU W1 2.0 GiB random LargeBinary v2.3 (N=10) | `results.json`, `summary.json` |
| `64vCPU` `W1` `v2.3` — VmHWM MiB / cgroup peak MiB (`sha` `ac65a770b037`, `pi` `04d9baddba6b`) | `win16` | `4d50e1c1ea` (`cap = 16`, committed) | 10 | 2827.5 / 4401.0 | 2796.2–2909.6 / 4368.7–4486.9 | 64-vCPU W1 2.0 GiB random LargeBinary v2.3 (N=10) | `results.json` |
| `8vCPU` `W2` `v2.2` — MiB/s (pooled 2043.3, pooled Δ +0.00%, paired Δ +0.00%) | `main` | `4dfe9c6093` (unbounded) | 3 | 2045.4 | 2033.4–2051.2 | 8-vCPU W2 4.39 GiB Zstd LargeUtf8 (N=3) | `results.json`, `summary.json` |
| `8vCPU` `W2` `v2.2` — VmHWM MiB / cgroup peak MiB (`sha` `5293f806c526`, `pi` `9f96e63a5a55`) | `main` | `4dfe9c6093` (unbounded) | 3 | 5576.3 / 6531.0 | 5570.5–5579.8 / 6495.1–6537.7 | 8-vCPU W2 4.39 GiB Zstd LargeUtf8 (N=3) | `results.json` |
| `8vCPU` `W2` `v2.2` — MiB/s (pooled 2392.4, pooled Δ +17.08%, paired Δ +13.21%) | `win8` | `4d50e1c1ea` (`cap = 8`) | 3 | 2315.5 | 2272.4–2617.4 | 8-vCPU W2 4.39 GiB Zstd LargeUtf8 (N=3) | `results.json`, `summary.json` |
| `8vCPU` `W2` `v2.2` — VmHWM MiB / cgroup peak MiB (`sha` `5293f806c526`, `pi` `9f96e63a5a55`) | `win8` | `4d50e1c1ea` (`cap = 8`) | 3 | 4704.2 / 5770.8 | 4649.3–4732.6 / 5715.9–5800.0 | 8-vCPU W2 4.39 GiB Zstd LargeUtf8 (N=3) | `results.json` |
| `8vCPU` `W2` `v2.2` — MiB/s (pooled 2392.3, pooled Δ +17.08%, paired Δ +16.33%) | `win16` | `4d50e1c1ea` (`cap = 16`, committed) | 3 | 2386.1 | 2275.7–2528.5 | 8-vCPU W2 4.39 GiB Zstd LargeUtf8 (N=3) | `results.json`, `summary.json` |
| `8vCPU` `W2` `v2.2` — VmHWM MiB / cgroup peak MiB (`sha` `5293f806c526`, `pi` `9f96e63a5a55`) | `win16` | `4d50e1c1ea` (`cap = 16`, committed) | 3 | 4695.8 / 5759.5 | 4685.3–4729.3 / 5749.7–5790.6 | 8-vCPU W2 4.39 GiB Zstd LargeUtf8 (N=3) | `results.json` |
| `8vCPU` `W1` `v2.2` — MiB/s (pooled 1455.1, pooled Δ +0.00%, paired Δ +0.00%) | `main` | `4dfe9c6093` (unbounded) | 3 | 1481.6 | 1373.9–1517.5 | 8-vCPU W1 2.0 GiB random LargeBinary v2.2 (N=3) | `results.json`, `summary.json` |
| `8vCPU` `W1` `v2.2` — VmHWM MiB / cgroup peak MiB (`sha` `ae6858300a74`, `pi` `9d8b805a3325`) | `main` | `4dfe9c6093` (unbounded) | 3 | 3795.7 / 4210.9 | 3732.0–3891.7 / 4210.6–4211.4 | 8-vCPU W1 2.0 GiB random LargeBinary v2.2 (N=3) | `results.json` |
| `8vCPU` `W1` `v2.2` — MiB/s (pooled 1376.3, pooled Δ -5.42%, paired Δ -3.10%) | `win8` | `4d50e1c1ea` (`cap = 8`) | 3 | 1361.4 | 1335.6–1435.7 | 8-vCPU W1 2.0 GiB random LargeBinary v2.2 (N=3) | `results.json`, `summary.json` |
| `8vCPU` `W1` `v2.2` — VmHWM MiB / cgroup peak MiB (`sha` `ae6858300a74`, `pi` `9d8b805a3325`) | `win8` | `4d50e1c1ea` (`cap = 8`) | 3 | 2388.2 / 4211.3 | 2387.5–2388.9 / 4210.8–4211.8 | 8-vCPU W1 2.0 GiB random LargeBinary v2.2 (N=3) | `results.json` |
| `8vCPU` `W1` `v2.2` — MiB/s (pooled 1402.0, pooled Δ -3.65%, paired Δ -4.20%) | `win16` | `4d50e1c1ea` (`cap = 16`, committed) | 3 | 1409.1 | 1378.1–1419.4 | 8-vCPU W1 2.0 GiB random LargeBinary v2.2 (N=3) | `results.json`, `summary.json` |
| `8vCPU` `W1` `v2.2` — VmHWM MiB / cgroup peak MiB (`sha` `ae6858300a74`, `pi` `9d8b805a3325`) | `win16` | `4d50e1c1ea` (`cap = 16`, committed) | 3 | 2388.4 / 4211.0 | 2386.9–2388.6 / 4210.9–4211.1 | 8-vCPU W1 2.0 GiB random LargeBinary v2.2 (N=3) | `results.json` |
| `8vCPU` `W1` `v2.3` — MiB/s (pooled 1454.7, pooled Δ +0.00%, paired Δ +0.00%) | `main` | `4dfe9c6093` (unbounded) | 3 | 1465.3 | 1382.1–1523.8 | 8-vCPU W1 2.0 GiB random LargeBinary v2.3 (N=3) | `results.json`, `summary.json` |
| `8vCPU` `W1` `v2.3` — VmHWM MiB / cgroup peak MiB (`sha` `ac65a770b037`, `pi` `04d9baddba6b`) | `main` | `4dfe9c6093` (unbounded) | 3 | 3776.2 / 4210.4 | 3766.4–3807.8 / 4210.3–4211.3 | 8-vCPU W1 2.0 GiB random LargeBinary v2.3 (N=3) | `results.json` |
| `8vCPU` `W1` `v2.3` — MiB/s (pooled 1382.1, pooled Δ -4.99%, paired Δ -6.86%) | `win8` | `4d50e1c1ea` (`cap = 8`) | 3 | 1366.1 | 1364.7–1416.7 | 8-vCPU W1 2.0 GiB random LargeBinary v2.3 (N=3) | `results.json`, `summary.json` |
| `8vCPU` `W1` `v2.3` — VmHWM MiB / cgroup peak MiB (`sha` `ac65a770b037`, `pi` `04d9baddba6b`) | `win8` | `4d50e1c1ea` (`cap = 8`) | 3 | 2387.8 / 4210.7 | 2386.3–2387.9 / 4210.6–4211.9 | 8-vCPU W1 2.0 GiB random LargeBinary v2.3 (N=3) | `results.json` |
| `8vCPU` `W1` `v2.3` — MiB/s (pooled 1400.2, pooled Δ -3.75%, paired Δ -3.81%) | `win16` | `4d50e1c1ea` (`cap = 16`, committed) | 3 | 1409.4 | 1348.2–1446.5 | 8-vCPU W1 2.0 GiB random LargeBinary v2.3 (N=3) | `results.json`, `summary.json` |
| `8vCPU` `W1` `v2.3` — VmHWM MiB / cgroup peak MiB (`sha` `ac65a770b037`, `pi` `04d9baddba6b`) | `win16` | `4d50e1c1ea` (`cap = 16`, committed) | 3 | 2387.1 / 4210.7 | 2386.2–2387.5 / 4210.6–4211.5 | 8-vCPU W1 2.0 GiB random LargeBinary v2.3 (N=3) | `results.json` |
| `4vCPU` `W2` `v2.2` — MiB/s (pooled 1204.5, pooled Δ +0.00%, paired Δ +0.00%) | `main` | `4dfe9c6093` (unbounded) | 3 | 1212.3 | 1184.2–1217.4 | 4-vCPU W2 4.39 GiB Zstd LargeUtf8 (N=3) | `results.json`, `summary.json` |
| `4vCPU` `W2` `v2.2` — VmHWM MiB / cgroup peak MiB (`sha` `5293f806c526`, `pi` `9f96e63a5a55`) | `main` | `4dfe9c6093` (unbounded) | 3 | 5516.9 / 6538.7 | 5514.7–5518.6 / 6521.9–6545.0 | 4-vCPU W2 4.39 GiB Zstd LargeUtf8 (N=3) | `results.json` |
| `4vCPU` `W2` `v2.2` — MiB/s (pooled 1324.5, pooled Δ +9.97%, paired Δ +10.90%) | `win8` | `4d50e1c1ea` (`cap = 8`) | 3 | 1344.4 | 1279.0–1352.8 | 4-vCPU W2 4.39 GiB Zstd LargeUtf8 (N=3) | `results.json`, `summary.json` |
| `4vCPU` `W2` `v2.2` — VmHWM MiB / cgroup peak MiB (`sha` `5293f806c526`, `pi` `9f96e63a5a55`) | `win8` | `4d50e1c1ea` (`cap = 8`) | 3 | 4547.2 / 5609.8 | 4497.2–4563.4 / 5554.2–5627.3 | 4-vCPU W2 4.39 GiB Zstd LargeUtf8 (N=3) | `results.json` |
| `4vCPU` `W2` `v2.2` — MiB/s (pooled 1288.4, pooled Δ +6.97%, paired Δ +7.23%) | `win16` | `4d50e1c1ea` (`cap = 16`, committed) | 3 | 1305.4 | 1218.8–1347.9 | 4-vCPU W2 4.39 GiB Zstd LargeUtf8 (N=3) | `results.json`, `summary.json` |
| `4vCPU` `W2` `v2.2` — VmHWM MiB / cgroup peak MiB (`sha` `5293f806c526`, `pi` `9f96e63a5a55`) | `win16` | `4d50e1c1ea` (`cap = 16`, committed) | 3 | 4539.2 / 5603.1 | 4529.6–4577.6 / 5593.4–5641.1 | 4-vCPU W2 4.39 GiB Zstd LargeUtf8 (N=3) | `results.json` |
| `4vCPU` `W1` `v2.2` — MiB/s (pooled 1383.3, pooled Δ +0.00%, paired Δ +0.00%) | `main` | `4dfe9c6093` (unbounded) | 3 | 1396.0 | 1340.5–1415.7 | 4-vCPU W1 2.0 GiB random LargeBinary v2.2 (N=3) | `results.json`, `summary.json` |
| `4vCPU` `W1` `v2.2` — VmHWM MiB / cgroup peak MiB (`sha` `ae6858300a74`, `pi` `9d8b805a3325`) | `main` | `4dfe9c6093` (unbounded) | 3 | 3612.7 / 4175.8 | 3533.0–3635.2 / 4175.8–4176.0 | 4-vCPU W1 2.0 GiB random LargeBinary v2.2 (N=3) | `results.json` |
| `4vCPU` `W1` `v2.2` — MiB/s (pooled 1245.8, pooled Δ -9.94%, paired Δ -10.56%) | `win8` | `4d50e1c1ea` (`cap = 8`) | 3 | 1251.0 | 1199.0–1290.7 | 4-vCPU W1 2.0 GiB random LargeBinary v2.2 (N=3) | `results.json`, `summary.json` |
| `4vCPU` `W1` `v2.2` — VmHWM MiB / cgroup peak MiB (`sha` `ae6858300a74`, `pi` `9d8b805a3325`) | `win8` | `4d50e1c1ea` (`cap = 8`) | 3 | 2226.9 / 4175.8 | 2226.1–2227.7 / 4175.5–4175.8 | 4-vCPU W1 2.0 GiB random LargeBinary v2.2 (N=3) | `results.json` |
| `4vCPU` `W1` `v2.2` — MiB/s (pooled 1226.9, pooled Δ -11.31%, paired Δ -9.70%) | `win16` | `4d50e1c1ea` (`cap = 16`, committed) | 3 | 1210.5 | 1200.3–1272.4 | 4-vCPU W1 2.0 GiB random LargeBinary v2.2 (N=3) | `results.json`, `summary.json` |
| `4vCPU` `W1` `v2.2` — VmHWM MiB / cgroup peak MiB (`sha` `ae6858300a74`, `pi` `9d8b805a3325`) | `win16` | `4d50e1c1ea` (`cap = 16`, committed) | 3 | 2226.9 / 4175.3 | 2226.9–2227.1 / 4174.9–4176.1 | 4-vCPU W1 2.0 GiB random LargeBinary v2.2 (N=3) | `results.json` |
| `4vCPU` `W1` `v2.3` — MiB/s (pooled 1390.1, pooled Δ +0.00%, paired Δ +0.00%) | `main` | `4dfe9c6093` (unbounded) | 3 | 1389.9 | 1362.6–1418.8 | 4-vCPU W1 2.0 GiB random LargeBinary v2.3 (N=3) | `results.json`, `summary.json` |
| `4vCPU` `W1` `v2.3` — VmHWM MiB / cgroup peak MiB (`sha` `ac65a770b037`, `pi` `04d9baddba6b`) | `main` | `4dfe9c6093` (unbounded) | 3 | 3569.5 / 4175.5 | 3505.5–3592.9 / 4175.4–4175.7 | 4-vCPU W1 2.0 GiB random LargeBinary v2.3 (N=3) | `results.json` |
| `4vCPU` `W1` `v2.3` — MiB/s (pooled 1218.0, pooled Δ -12.38%, paired Δ -13.85%) | `win8` | `4d50e1c1ea` (`cap = 8`) | 3 | 1214.0 | 1173.9–1269.8 | 4-vCPU W1 2.0 GiB random LargeBinary v2.3 (N=3) | `results.json`, `summary.json` |
| `4vCPU` `W1` `v2.3` — VmHWM MiB / cgroup peak MiB (`sha` `ac65a770b037`, `pi` `04d9baddba6b`) | `win8` | `4d50e1c1ea` (`cap = 8`) | 3 | 2225.8 / 4175.7 | 2225.6–2226.0 / 4175.0–4175.8 | 4-vCPU W1 2.0 GiB random LargeBinary v2.3 (N=3) | `results.json` |
| `4vCPU` `W1` `v2.3` — MiB/s (pooled 1235.4, pooled Δ -11.12%, paired Δ -11.11%) | `win16` | `4d50e1c1ea` (`cap = 16`, committed) | 3 | 1243.3 | 1211.3–1252.4 | 4-vCPU W1 2.0 GiB random LargeBinary v2.3 (N=3) | `results.json`, `summary.json` |
| `4vCPU` `W1` `v2.3` — VmHWM MiB / cgroup peak MiB (`sha` `ac65a770b037`, `pi` `04d9baddba6b`) | `win16` | `4d50e1c1ea` (`cap = 16`, committed) | 3 | 2225.5 / 4175.4 | 2225.1–2225.7 / 4175.3–4175.5 | 4-vCPU W1 2.0 GiB random LargeBinary v2.3 (N=3) | `results.json` |
| File SHA-256 & decoded `PageInfo` parity (`win8` + `win16` vs same-round `main`) | candidate vs baseline | `4d50e1c1ea` vs `4dfe9c6093` | 96 | 96/96 identical SHA-256 and `PageInfo` | 96–96 | Byte-for-bit `.lance` output parity | `results.json`, `verify.py`, `meta/*.tsv` |
| `cargo fmt --all -- --check` | candidate | `4d50e1c1ea` | 1 | exit 0 | — | Formatting check | `fmt.log` |
| `cargo clippy --all --tests --benches -- -D warnings` | candidate | `4d50e1c1ea` | 1 | exit 0 (0 diagnostics) | — | Workspace-wide Clippy check | `clippy.log` |
| `cargo nextest run -p lance-file -p lance-encoding` | candidate | `4d50e1c1ea` | 1 | 11,163/11,163 exit 0 (4 skipped) | — | Unit and integration test suite | `nextest.log` |
| GCP VM & disk teardown audit | host audit | — | 1 | 0 temporary VMs/disks remaining; 2 pre-existing VMs `TERMINATED` | — | GCP teardown verification | `gcp_cleanup_audit.txt` |

## Deviations from the handoff

- During the workspace test build on the 100 GB boot disk, a separate `tmpfs` held temporary compiler artifacts and linker parallelism was capped at `4` (`steps.log`); all compilation and test steps finished before the timed benchmark runs began.
- Benchmark builds used `benchmark-only.diff` (adding a runtime ceiling override inside `encode_in_order`) so `win8` and `win16` executed from the same compiled binary; production commit `4d50e1c1eaff8426eae10bedafa27a7aed614ea6` (`verified.diff`) uses constant `MAX_IN_FLIGHT_PAGES = 16` with no environment override.
- GCP project ID, pre-existing VM names, and IP addresses were replaced with placeholders across all saved files.

## Anomalies (observed, not explained)

- At `64` vCPUs on `W1`, process `VmHWM` decreased from `4,075.6 MiB` (`main`) to `2,454.6 MiB` (`win8`) and `2,838.9 MiB` (`win16`) on `v2.2` (and `4,107.0` → `2,447.1` / `2,827.5 MiB` on `v2.3`), whereas `tmpfs`-inclusive `cgroup memory.peak` moved from `4,196.1 MiB` (`main`) to `4,282.5 MiB` (`win8`) and `4,419.0 MiB` (`win16`) on `v2.2` (and `4,187.8` → `4,273.6` / `4,401.0 MiB` on `v2.3`).
- On `W1` `v2.2` round 9 at `64` vCPUs, `win16` trailed same-round `main` while `win8` trailed by less; across all `10` rounds on `64`-vCPU `W1`, `win16` had shorter wall time than same-round `main` in `9/10` rounds on `v2.2` and `9/10` rounds on `v2.3`.

## Not done

- Durable local SSD/NVMe or remote object-store write throughput was not measured (all timed runs wrote to `tmpfs`).
- Multi-batch `write_batch_deferred` (`eager = true`) throughput was not benchmarked (its code path is unchanged).

## Files

| Path | Purpose | sha256 |
| --- | --- | --- |
| `handoff.md` | Raw script, log, diff, or measurement | `6f677646194587b00db3cd38ead7313f22a97f2fc2ec0c622aeb30d4d8a1b558` |
| `results.json` | Raw script, log, diff, or measurement | `45836034724b03882d2a2e3a1fdc6427f066e090eac2c6b4f39d772270317a8b` |
| `measurements.jsonl` | Raw script, log, diff, or measurement | `3e0571d5cb024d7ef3b33d72d125d9e1930c6a4d9c27b74016afa975b99cac31` |
| `summary.json` | Raw script, log, diff, or measurement | `86837138febcaafc3e2938ec90f7956043152e3af00de4f5ea3a9620b6e63a2f` |
| `verify.py` | Raw script, log, diff, or measurement | `8f4d2b1b92d6a478fca3e042976db4912cd4bb1e17200d7e2073a5e1d822e2ec` |
| `run.py` | Raw script, log, diff, or measurement | `172958ef60d8a0a942e2f169b06cf4aca2d1b74d3c7f07570d6cc1f4fe88a475` |
| `a1.rs` | Raw script, log, diff, or measurement | `6500a8650d6c49dcf94c755c050e085bfde748cc0d5ee0abf36a8fc6669e9d64` |
| `a1.sh` | Raw script, log, diff, or measurement | `b5553c4bcde6cb9e4e281b9dd05ee45f427d31344739b0903f195b443321929b` |
| `build.sh` | Raw script, log, diff, or measurement | `31e6a4e81a2693f258e3baaef1a8239fa7316fda32aa79eecb0c5d2d61e043f7` |
| `matrix.sh` | Raw script, log, diff, or measurement | `4fbfdc21c0e30fca87a0bdccfb6872fbedc9c4cb7941184f535eea52e6c43d91` |
| `verified.diff` | Raw script, log, diff, or measurement | `09142578f10d132fd396477a04b1c2785e2014249fb5850a72edc3f68d5a4731` |
| `benchmark-only.diff` | Raw script, log, diff, or measurement | `01965abc1fd038f8acd8f926c6d2fca89177ebb54263e59b5020f8c95e487980` |
| `host.txt` | Raw script, log, diff, or measurement | `7298e7369464d03778c794ce3774d65828c254a5d74e86969daf88bab59a434d` |
| `fmt.log` | Raw script, log, diff, or measurement | `937ed138211fcfe2607cc25fa4c0da31f249413a292db30573c518858c5a3916` |
| `clippy.log` | Raw script, log, diff, or measurement | `74085fa3d83d2e99dd651a2f143ea4930f9d45203e9195a44f25199dfb1f99e0` |
| `nextest.log` | Raw script, log, diff, or measurement | `2eeca7b523f666c8512cb0e20bf20cb4762240cc02e829e6ae9f9a80457838b3` |
| `gcp_cleanup_audit.txt` | Raw script, log, diff, or measurement | `86864b6b0d6c8c6ca35d0b90a2a7a431f9614137f9dfac685db531579a7ce423` |
| `meta/*.tsv` | Decoded `PageInfo` TSV layouts keyed by SHA-256 | see `SHA256SUMS` |
| `SHA256SUMS` | SHA-256 manifest of all files in `review/issue-10526/` | — |
