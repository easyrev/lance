// No Lance, Arrow, slices of a serialized file or unsafe casts. Recreate each
// expected content digest directly from row numbers in bounded memory.
use std::io::BufRead;
fn value(i: usize) -> [u8; 2] {
    let mut z = (1827 + i as u64).wrapping_mul(11400714819323198485);
    z = (z ^ (z >> 30)).wrapping_mul(13787848793156543929);
    z = (z ^ (z >> 27)).wrapping_mul(10723151780598845931);
    ((z ^ (z >> 31)) as u16).to_le_bytes()
}
fn main() {
    let mixed: Vec<usize> = include_str!("lengths.txt")
        .split_whitespace()
        .map(|s| s.parse().unwrap())
        .collect();
    assert_eq!(mixed.len(), 1000);
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let mut params = line.split_whitespace();
        let kind = params.next().unwrap();
        let n = params.next().unwrap().parse::<usize>().unwrap();
        let width = params.next().unwrap().parse::<usize>().unwrap();
        let mode = params.next().unwrap();
        let mut count = 0usize;
        let spans: Vec<_> = (0..n)
            .map(|i| {
                let len = match kind {
                    "mixed" => mixed[i % 1000],
                    "empty" => 0,
                    "single" if i == n / 2 => 41943040,
                    "tail" if i + 1 == n => 17825792,
                    "binary" | "list" | "fsl" | "large" | "tail" | "single" => width,
                    _ => panic!("shape {kind}"),
                };
                let before = count;
                count += len;
                before..count
            })
            .collect();
        let selected: Vec<usize> = match mode {
            "full" => (0..n).collect(),
            "range" => (n / 4..n / 4 + n / 2).collect(),
            "take" => (0..16)
                .map(|i| (3 + 47 * i) % n)
                .chain([0, n / 2, n - 1, 0])
                .collect(),
            _ if mode.starts_with("head") => (0..n.min(mode[4..].parse().unwrap())).collect(),
            _ => panic!("mode {mode}"),
        };
        let mut buf = vec![0u8; 256 * 1024];
        let mut used = 0;
        let mut h = blake3::Hasher::new();
        let mut total = 0_u64;
        for idx in selected {
            for j in spans[idx].clone() {
                buf[used..used + 2].copy_from_slice(&value(j));
                used += 2;
                total += 2;
                if used == buf.len() {
                    h.update(&buf);
                    used = 0;
                }
            }
        }
        h.update(&buf[..used]);
        println!("{line} {total} {}", h.finalize());
    }
}
