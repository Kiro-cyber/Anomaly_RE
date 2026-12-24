# Audit Report: branch `audit/parallel-fix-capability-check-20261224`

Date: 2026-12-24  
Repo: https://github.com/Kiro-cyber/Anomaly_RE  
Scope: full review of hardening commits on the audit branch (including ChatGPT-assisted changes).

## Summary

The branch is a systematic safety pass: non-finite rejection, overflow-safe arithmetic, panic isolation in parallel workers, reliable-UDP resend limits, conservative HOM on bad projections, Win32 poison recovery, viewport/extent validation.

**Overall quality: high.** Most commits are correct, well-tested, and idiomatic.

**One real defect found and fixed** (LZO length-run overflow). No other critical issues found in the audited modules.

---

## 1. xray-vfs — parallel batch + LZO

### Parallel `read_batch` (`vfs.rs`)
- `std::thread::scope` + ordered chunk join: correct.
- Panic isolation via `failed_batch_chunk` → `VfsError::Io`: correct (commits 358858d, 5816000).
- Shared state: `Arc<MountedArchive>` + global `BLOCK_CACHE` Mutex with poison recovery (`into_inner`): correct.
- **Verdict: OK, no changes needed.**

### LZO1X (`lzo.rs`) — **FIXED**
- Prior hardening used `checked_add` for buffer bounds (`range_fits` / `need_ip!` / `need_op!`): good.
- **Bug:** length accumulation on zero-runs used plain `len += 255` (literal, M3, M4). Malicious long zero-runs could overflow `usize`, wrap, and pass `need_op!`, enabling out-of-bounds writes in the copy loops.
- **Fix applied:**
  - Added `checked_len_add`.
  - All three accumulation sites (literal run, M3, M4) + M4 distance combine now use checked arithmetic; overflow → `LzoError::OutputOverrun` / `LookbehindOutOfBounds`.
  - Regression test: `length_run_zero_bytes_do_not_overflow_usize`.
- Patched file applied on this branch.

---

## 2. CFORM / collision (`xray-formats/src/cform.rs`)

Commits reviewed: 287f652, e0f76cb, a8426b1, 695ae69.

- Non-finite vertices rejected at construction.
- Raycast / box / sphere / triangle-AABB / ray-triangle all reject non-finite inputs and negative extents/radii.
- Query AABB overflow after center±half checked for finite results.
- Ray-triangle hit parameters checked finite after division.
- Sphere: radius² finite check after multiply.
- Tests cover NaN / Inf / negative cases.

**Verdict: OK.** No further changes required.

---

## 3. AI graph (`xray-formats/src/ai_graph.rs`)

Commits reviewed: 9d7d300, 94498ce, 1d0aa34.

- Spatial queries (`vertex_plane_y`, `find_vertex_by_position`, `nearest_vertex`) reject non-finite positions.
- Plane evaluation result checked finite (covers overflowed dy with large coords).
- `nearest_vertex` uses `f64` distance math for large finite coordinates.
- Header parse validates cell_size, factor_y, AABB, grid dimensions with checked arithmetic.
- Binary size calculations use `checked_mul` / `checked_add`.

**Verdict: OK.**

---

## 4. Networking reliability (`xray-net`)

Commits reviewed: 8b76ca2, c7f3423, 2e39aad, 00269ce, 6a63df6, 33bcdcc.

- `MAX_RESENDS = 10`, `exhausted` flag, clear pending on exhaust.
- Host/Client only retransmit while peer/session still connected; stop + clear on timeout.
- Heartbeat timeout drops peer and clears level notices + pending reliable.
- Tests for exhaust, ACK retirement, heartbeat refresh.

**Verdict: OK.**

---

## 5. Render geometry / viewport / HOM

Commits reviewed: 9f1ae31, 1ba5527, 9118b2e.

- `valid_render_extent` / `valid_render_viewport`: reject zero and values that overflow `i32` after conversion; checked add for right/bottom.
- Missing camera / invalid mesh handles → explicit renderer errors.
- HOM `test_rect`: non-finite or overflowing depth → **conservatively visible** (correct for occlusion).

**Verdict: OK.**

---

## 6. Win32 windowing

Commits reviewed: f9d25f1, 1509e75, 3c4f6ed.

- All event-queue mutex locks recover from poison via `into_inner`.
- Window dimensions validated (1..=16384) before integer conversion.

**Verdict: OK.**

---

## Remaining / optional follow-ups (non-blocking)

1. LZO length-overflow fix is included on this branch.
2. Optional: mirror the same checked length pattern if any other custom decompressors are added later (LZHUF currently clean).
3. Broader sweep of non-audit modules (savegames, particles, weather, spawn overlays already received similar hardening in the same branch; spot-checks look consistent).

## Recommendation

Accept the audit branch with the LZO length-overflow patch applied. The capability / parallel safety pass is solid.
