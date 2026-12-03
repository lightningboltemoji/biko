# Login cost

**Decision (stage 0, 2026-11-21): Argon2id, m = 128 MiB, t = 3, p = 1**, version 0x13, as OPAQUE's key-stretching function (`biko_core::opaque::BikoKsf`).

The plan's starting point was m = 64 MiB, t = 3, p = 1, with the rule "at most about 1 s on a 2020 laptop". The measurements below show room for twice the memory, which doubles the memory an attacker must spend per password guess against a stolen OPAQUE record.

## Method

The stretching runs inside the same WASM module the web app ships (`biko-wasm`, release profile with `wasm-opt -Os`), in a page driven by Playwright. Each figure is the median of 5–7 runs after a warm-up, on an Apple M5 Pro.

The benchmarks (`benchLogin` and `benchArgon2` in biko-wasm, the pages in `web/bench/` and their scripts) were removed after the decision, so they don't ship in the web app. They're still in commit `191a3ca`:

```sh
git worktree add ../biko-bench 191a3ca && cd ../biko-bench/web
pnpm install && node scripts/build-wasm.mjs --release
node scripts/bench-login.mjs    # the full OPAQUE registration finish, three engines
node scripts/bench-argon2.mjs   # Argon2id alone, a parameter matrix, CPU-throttled
```

A 2020 laptop is approximated with Chromium's CPU throttling (`Emulation.setCPUThrottlingRate`). Throttling slows the CPU but not memory bandwidth, so it's an estimate. 4× is roughly a 2020 Intel MacBook Air against this machine. A 2020 M1 is closer to 2×.

## Results

OPAQUE registration finish (dominated by Argon2id) at the starting point, m = 64 MiB, t = 3:

| Engine   | Median |
| -------- | ------ |
| Chromium | 94 ms  |
| WebKit   | 90 ms  |
| Firefox  | 95 ms  |

Argon2id alone, Chromium:

| Parameters        | Full speed | Throttled 4× | Throttled 6× |
| ----------------- | ---------- | ------------ | ------------ |
| 64 MiB, t = 3     | 88 ms      | 385 ms       | 595 ms       |
| **128 MiB, t = 3** | **187 ms** | **839 ms**   | 1,246 ms     |
| 128 MiB, t = 4    | 255 ms     | 1,137 ms     | 1,667 ms     |
| 256 MiB, t = 2    | 258 ms     | 1,117 ms     | 1,700 ms     |

128 MiB with three passes stays under a second at 4× and is the most memory that does. 256 MiB would need t = 2 and still go over.

## Consequences

- The web app runs the stretching in a Web Worker created for each login and terminated afterwards, so the 128 MiB of WASM memory is returned to the system. The UI thread never blocks.
- The parameters are fixed per protocol version. Changing them later means re-registering, which a password change already does. A future version can carry its parameters in the key bundle.
- The Mac app runs the same code natively, where it's faster.
