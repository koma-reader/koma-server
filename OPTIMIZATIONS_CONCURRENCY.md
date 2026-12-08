# Suwayomi-Server Rust Port — Fearless Concurrency Pareto Blueprint

> **Companions:** [`rust/OPTIMIZATIONS.md`](OPTIMIZATIONS.md) (Pass 1) & [`rust/OPTIMIZATIONS_DEEP.md`](OPTIMIZATIONS_DEEP.md) (Pass 2).  
> **Scope:** All three pillars of Rust's fearless concurrency across `rust/core` (`suwayomi-core`) and `rust/app` (`suwayomi-server`):
> 1. **Concurrency Correctness & Safety** — verified deadlocks, shared-connection transaction interleaving, async cancellation-safety bugs, TOCTOU races, and predictable `.tmp` collisions.
> 2. **Ownership-Based Actors, Lock-Free State & Structured Concurrency** — replacing Java-style `Arc<Mutex<MutableState>>` (92 locks!) and detached `tokio::spawn` tasks (21 direct + 46 DataLoader spawns) with single-owner actor tasks, `tokio-util` (`TaskTracker` + `CancellationToken`), `arc-swap`, `dashmap`, `parking_lot`, and 3-phase graceful shutdown.
> 3. **Multi-Core CPU Data Parallelism & Bounded Async I/O Pipelining** — `rayon` work-stealing CPU pool bridged cleanly to Tokio, `JoinSet` / `buffer_unordered`, and `governor` per-host rate limiting.
>
> **Hard Constraints (`rust/AGENTS.md`):** Zero `unsafe` (`unsafe_code = "forbid"`), zero production `.unwrap()`/`.expect()`/`panic!()`, `turso = "=0.9.0-pre.8"` (`default-features = false`), `reqwest = "0.12"`, 554/554 `app replay` parity. Items requiring new crates or behavioral policy changes are tagged **`[ADR required]`** alongside zero-dependency `std`/`tokio` drop-in paths where available.

---

## Baseline Concurrency Inventory (Verified Across Production `rust/`)

| Primitive | Verified Prod Count | Risk / Anti-Pattern Observed |
|---|---:|---|
| `std::sync::Mutex` | **52** | Held across blocking disk I/O (`ServerConfig`, `FileStore`, `WebInterface`) and Cranelift JIT (`WasmHost`); silent `PoisonError` swallowing (`.ok()?`) |
| `tokio::sync::Mutex` | **23** | Held across 70 s HTTP calls (`HostHttp::solver_lock`), 3-step `stdin` writes (`HostClient::send`), and `try_lock()` detaching `JoinHandle` (`Downloader::start`) |
| `std::sync::RwLock` / `tokio::sync::RwLock` | **15** / **2** | Read-heavy registries/caches (`SourceRegistry`, `ASSET_CACHE`, `HostHttp::user_agents`) causing reader cache-line ping-pong |
| Direct `tokio::spawn` / `JoinSet::spawn` | **21** | **11 completely detached** fire-and-forget tasks; **9 partially tracked** with zero server-shutdown integration; **0 `CancellationToken`s** |
| `DataLoader` `tokio::spawn` / `spawn_blocking` | **46** / **7** | Only 3 files use `spawn_blocking`; heavy `bcrypt`, Cranelift JIT, ZIP, FS, and EPUB I/O run directly on async Tokio worker threads |
| `tokio::select!` | **2** | Both in `app/src/main.rs:61,76`; `main.rs:60,64` instantiates `shutdown_signal()` twice and drops `running.downloads` without stopping it |
| SQL `BEGIN`/`SAVEPOINT` RAII `Drop` Guards | **0 of 7** | **Critical:** `Updater` (20 workers) & `DownloadQueue` (6 workers) share 1 `turso::Connection` each with zero cancellation rollback protection! |

---

## Executive Summary: Fearless Concurrency Pareto Matrix

| Rank | Tier | Concurrency Optimization / Fix | Pillar | Impact | Effort | Crates / Primitives | Related | Status |
|---:|---|---|---|---|---|---|---|---|
| **1** | **T1** | Single-Owner Turso `DbWriter` Actor + Read Pool & RAII `TxGuard` | Safety + Actor | **Critical** | Med–High | `tokio::sync::mpsc`/`oneshot` | `OPT #11`, `DEEP #1` | Drop-in |
| **2** | **T1** | `DownloadQueue` + `Downloader` Single-Owner Actor (Fixes Duplicate Workers, Detached Handle, Post-Stop Restart & Dropped Updates) | Safety + Actor | **Critical** | Med | `mpsc` + `watch<Arc>` + `CancellationToken` | `OPT #7`, `DEEP #7` | Drop-in / `[ADR]` |
| **3** | **T1** | `Updater` Single-Owner Epoch Actor (Fixes Auto-Update Aborting Manual Updates, `Arc` Cycle, Dead Workers & Channel Deletion) | Safety + Actor | **Critical** | Med | `mpsc` + `JoinSet` + `watch<Arc>` | `OPT #5`, `DEEP #7` | Drop-in / `[ADR]` |
| **4** | **T1** | Structured Concurrency Supervision Tree (`TaskTracker` + `CancellationToken`) & 3-Phase Graceful Shutdown | Structured | **Critical** | Med | `tokio-util` (`TaskTracker`, `CancellationToken`) | `DEEP #3, #10` | `[ADR required]` |
| **5** | **T1** | Atomic Temp-File Helper (`NamedTempFile`) & `.pins.json` Lock (Fixes `.tmp`/`.part` Collisions & Anti-Downgrade Lost Update) | Safety / Races | **Critical** | Low–Med | `tempfile` + `tokio::sync::Mutex` | `DEEP #4` | `[ADR required]` |
| **6** | **T1** | `HostClient` Single-Owner Actor & Framed Writer Task (Fixes Cross-Gen `pending.clear()`, Framing Corruption & Task/File Leaks) | Safety + Actor | **Critical** | Med | `mpsc` + `oneshot` + `Drop` guards | `OPT #27` | Drop-in |
| **7** | **T1** | `WasmHost` Parallel Non-Blocking Cranelift Compile (`rayon`/`thread::scope`) & `set_preference` Generation-Corruption Fix | Safety + CPU | **Critical** | Med | `rayon` (or `thread::scope`) + `JoinSet` + `Mutex` | `OPT #3, #13` | Drop-in / `[ADR]` |
| **8** | **T2** | Lock-Free & Sharded Read-Heavy State (`ArcSwap`: `ServerConfig`, `SourceRegistry`, `FileStore`, `WebRoot` Hot-Reload Fix; `DashMap`: `SessionStore`, `HostHttp`, `ASSET_CACHE`) | Lock-Free | **High** | Low–Med | `arc-swap`, `dashmap`, `parking_lot`, atomics | `OPT #9, #27`, `DEEP #6` | `[ADR required]` |
| **9** | **T2** | `WebInterface` Serialization Mutex + Monotonic Status Lock (Fixes Sampler Overwriting `Finished`/`Error` & Extract/Serve Races) | Safety / Races | **High** | Med | `tokio::sync::Mutex` + `parking_lot::Mutex` | `OPT #21`, `DEEP #3` | Drop-in / `[ADR]` |
| **10** | **T2** | Single-Flight Multi-Waiter Cancellation Hardening in `pages/cache.rs` & `source/host_http.rs` (Fixes Leader-Cancel Kill & 70 s Storm) | Safety / Conc | **High** | Low–Med | `watch` + entry ID + `Semaphore` | `DEEP #2, #6` | Drop-in |
| **11** | **T2** | Bounded Concurrent Page Download Pipeline (`JoinSet` + `Semaphore(4)` + `spawn_blocking` CBZ) & Parallel `DownloadQueue::stop` | Async Pipeline | **High** | Med | `JoinSet` + `Semaphore` | `OPT #7` | `[ADR]` / Drop-in |
| **12** | **T2** | Per-Source `governor` Rate-Limited Concurrency (`MAX_IN_FLIGHT_PER_SOURCE = 3`) in `Updater` | Async Pipeline | **High** | Med | `governor` + `Semaphore` + `JoinSet` | `OPT #5` | `[ADR required]` |
| **13** | **T2** | Bounded HTTP Fan-Out: KOReader Batch (`buffer_unordered(16)`, 14×), Multi-Tracker `track_chapter` (3–4×) & `KoreaderDebouncer` Actor | Actor + Pipeline | **High** | Low | `futures_util` + `JoinSet` + `mpsc` | `OPT #22`, `DEEP #5` | Drop-in |
| **14** | **T2** | GraphQL WebSocket Structured Lifecycle (`Drop for SessionContext`, `AbortOnDrop` Writer, `operations` Guard & Bounded Channel) | Safety + Struct | **High** | Low–Med | `mpsc::channel(256)` + `Drop` + `CancellationToken` | `DEEP #10` | Drop-in |
| **15** | **T2** | Dedicated Bounded CPU Pool (`rayon::ThreadPool` / `Semaphore`) for Thumbnail Resizing & Parallel `bcrypt::verify` (6–8×) | CPU Parallel | **High** | Low | `rayon` (or `Semaphore` + `thread::scope`) | `OPT #3`, `DEEP #4` | Drop-in / `[ADR]` |
| **16** | **T3** | `LocalSource` Parallel Directory/Archive Scanning (`par_iter` ≥ 16 Dirs / ≥ 64 Chapters) + `spawn_blocking` Isolation (4–8×) | CPU Parallel | **High** | Med | `rayon` + `spawn_blocking` | `OPT #12` | `[ADR]` / Drop-in |
| **17** | **T3** | Parallel SyncYomi 3-Way Merge (`par_iter` ≥ 256 Keys, Order-Preserving) & Threshold-Gated `normalize_fetched_chapters` (≥ 512) | CPU Parallel | **Med** | Low | `rayon` | `OPT #22`, `DEEP #17` | `[ADR required]` |
| **18** | **T3** | Parallel WebUI MD5 Directory Hashing (`par_iter`) Overlapped With GitHub `fetch_md5` (`tokio::join!`) | CPU + Pipeline | **Med** | Low | `rayon` + `tokio::join!` | `OPT #21`, `DEEP #3` | Drop-in / `[ADR]` |
| **19** | **T3** | `h2migrate` Bounded Producer/Consumer Pipeline (`mpsc(8)` × 1,024 Rows) & `BackupImporter` Single-Owner Actor | Actor + Pipeline | **Med** | Low–Med | `tokio::sync::mpsc` + `watch` | `OPT #22`, `DEEP #6` | Drop-in |
| **20** | **T3** | Replace `std::sync::Mutex` Poison-Swallowing With `parking_lot::{Mutex, RwLock}` & Striped `CHAPTER_MUTEXES` | Lock-Free / Erg | **Med** | Low | `parking_lot` | `OPT #27` | `[ADR required]` |
| **21** | **T4** | Explicit "Where NOT to Parallelize" Anti-Pattern Guardrails (Single-Writer SQLite, Small Batches, Thread-Safe `Client`) | Guardrails | High (ROI) | None | Design rule | — | Guideline |
| **22** | **T4** | Unified Crate Adoption Plan & Shared `CpuPool` (`rayon` → `tokio::sync::oneshot`) Bridge Pattern | Ecosystem | High (DX) | Low | `rayon`, `tokio-util`, `arc-swap`, `dashmap`, `parking_lot`, `governor`, `tempfile` | — | `[ADR required]` |

```mermaid
flowchart TD
    Root["Root CancellationToken + TaskTracker (app/src/main.rs)"]
    Root --> HTTP["http_token: Axum Server + WS Sessions"]
    Root --> BG["bg_token: Background Actors & Bounded Pools"]
    Root --> DB["db_token (stopped LAST): DbWriter Actor + ReadPool"]

    BG --> DL["DownloadActor (0 Mutexes, watch snapshot)"]
    BG --> UP["UpdaterActor (Epoch + JoinSet + governor)"]
    BG --> KR["KoreaderDebouncer Actor (flushes on exit)"]
    BG --> BK["BackupActor (sequential, per-job watch)"]
    BG --> HC["HostActor (JVM child + framed stdin writer)"]
    BG --> CPU["Dedicated Rayon CpuPool (JIT, bcrypt, resize, local, merge)"]

    DL --> DB
    UP --> DB
    BK --> DB
    HTTP --> DB
```

---

## Tier 1 — Critical Correctness, Data-Corruption Races & Architectural Foundations (Items #1–#7)

### #1. Single-Owner Turso `DbWriter` Actor + Read Pool & RAII `TxGuard`
- **Pillar:** Safety + Actor | **Impact:** Critical | **Effort:** Medium–High | **Status:** Drop-in (`tokio` channels; implements `rust/research/turso.md` §6) | **Related:** `OPTIMIZATIONS.md #11`, `OPTIMIZATIONS_DEEP.md #1`
- **Locations:**
  - Shared single connections: `rust/core/src/bootstrap.rs:254-266`, `rust/core/src/update/updater.rs:132-142, 365-379, 523-535`, `rust/core/src/download/manager.rs:23-36`
  - All 7 unprotected transaction helpers (0 RAII `Drop` guards): `chapter/mod.rs:108-146`, `manga/mod.rs:86-124`, `library/mod.rs:60-98`, `backup/handlers/manga.rs:1129-1153`, `extension/list.rs:206-221`, `user/code.rs:83-103,126-131,164-169`, `h2migrate/import.rs:77-89`

#### Failure Interleaving Traces (Verified Live Bugs!)
1. **Interleaved transactions on a single shared `turso::Connection`:** `bootstrap.rs:254-266` hands **one** `turso::Connection` to `DownloadQueue` (shared across up to 6 concurrent `Downloader` workers) and **one** `turso::Connection` to `Updater` (shared across up to 20 concurrent source workers!).
   - Worker A enters `chapter::in_scope(&inner.conn)` → `is_autocommit() == true` → executes `BEGIN IMMEDIATE`.
   - Worker B concurrently enters `chapter::in_scope(&inner.conn)` → sees `is_autocommit() == false` → opens `SAVEPOINT chapter_1` **inside Worker A's unrelated transaction** (triggering Turso `SQLITE_BUSY` when A has an active write statement, per `turso.md` trap 11!).
   - Worker A executes `COMMIT` → prematurely commits Worker B's half-written rows AND destroys `chapter_1`! Worker B then fails with `no such savepoint` — or if Worker A rolls back, it silently destroys Worker B's committed work!
2. **Cancellation permanently poisons the server's DB connection (`turso.md` trap 11):** User calls `Updater::reset()` (`updater.rs:367-369`), which invokes `handle.abort()` while Worker A is mid-`in_scope`. No `Drop` guard exists, so `ROLLBACK` never runs. Because `UpdaterInner.conn` is long-lived, it stays in an open/rollback-only transaction holding Turso's WAL writer lock **until the server is restarted** — causing `SQLITE_BUSY` on every other GraphQL/REST write!

#### Before
```rust
// rust/core/src/bootstrap.rs:254-266 — ONE shared Connection handed to multi-worker actors!
let downloads = Arc::new(DownloadQueue::new(conn(&db).await?, Arc::clone(&sources), (*download_config).clone()));
let updater = Arc::new(Updater::new(conn(&db).await?, Arc::clone(&sources), UpdateConfig { ... }));

// rust/core/src/chapter/mod.rs:108-146 (duplicated in manga/mod.rs & library/mod.rs; ZERO Drop guard!)
async fn begin(conn: &Connection) -> Result<Scope> {
    if conn.is_autocommit()? {
        conn.execute_batch("BEGIN IMMEDIATE").await?;
        Ok(Scope::Transaction)
    } else {
        let id = NEXT_SAVEPOINT.fetch_add(1, Ordering::Relaxed);
        let name = format!("chapter_{id}");
        conn.execute_batch(&format!("SAVEPOINT {name}")).await?;
        Ok(Scope::Savepoint(name))
    }
}
```

#### After
```rust
// rust/core/src/db/pool.rs — Single-owner DbWriter Actor + bounded warm ReadPool (turso.md §6):
// 1. Only ONE writer ever touches SQLite WAL => ZERO `SQLITE_BUSY` and ZERO shared-conn interleaving!
// 2. Writes execute INSIDE the dedicated actor task, so even if an HTTP client disconnects mid-request
//    and drops its Axum handler future, the actor finishes COMMIT/ROLLBACK cleanly => 100% cancellation-safe!
type WriteJobFn = Box<dyn for<'a> FnOnce(&'a Connection) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> + Send>;

enum WriterMsg {
    Run(WriteJobFn),
    CheckpointAndShutdown(oneshot::Sender<turso::Result<()>>),
}

#[derive(Clone)]
pub struct DbPool {
    readers: Arc<ReadPool>, // 4-8 warm Connections (PRAGMA foreign_keys=ON; PRAGMA query_only=ON;)
    writer_tx: mpsc::Sender<WriterMsg>,
}

impl DbPool {
    pub async fn write_tx<T, E, F, Fut>(&self, op: F) -> Result<T, E>
    where
        T: Send + 'static,
        E: From<turso::Error> + From<PoolClosed> + Send + 'static,
        F: for<'a> FnOnce(&'a Connection) -> Fut + Send + 'static,
        Fut: Future<Output = Result<T, E>> + Send,
    {
        let (reply_tx, reply_rx) = oneshot::channel();
        let job: WriteJobFn = Box::new(move |conn| {
            Box::pin(async move {
                let res = run_atomic_immediate_tx(conn, op).await;
                let _ = reply_tx.send(res);
            })
        });
        self.writer_tx.send(WriterMsg::Run(job)).await.map_err(|_| PoolClosed)?;
        reply_rx.await.map_err(|_| PoolClosed)?
    }

    pub async fn shutdown(&self) -> turso::Result<()> {
        let (tx, rx) = oneshot::channel();
        let _ = self.writer_tx.send(WriterMsg::CheckpointAndShutdown(tx)).await;
        rx.await.unwrap_or(Ok(())) // runs `PRAGMA wal_checkpoint(TRUNCATE)` before exiting
    }
}
```
*(Immediate interim drop-in before full `DbPool` migration: replace `conn: Connection` in `UpdaterInner` & `DownloadQueue::SharedState` with `db: Arc<Database>` opening a per-job `db::connect(&db).await?`, and add an RAII `TxGuard` that schedules rollback on `Drop` if not committed.)*

#### Concurrency Stress Test Harness
```rust
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn db_writer_survives_concurrent_writes_and_mid_tx_caller_cancellation() {
    let (_dir, pool) = temp_pool().await;
    let mut set = tokio::task::JoinSet::new();
    for i in 0..20 {
        let p = pool.clone();
        set.spawn(async move {
            p.write_tx(move |conn| async move {
                conn.execute("INSERT INTO globalmeta (key, value) VALUES (?1, 'v')", (format!("k{i}"),)).await
            }).await
        });
    }
    while let Some(res) = set.join_next().await {
        assert!(res.expect("join").is_ok(), "zero SQLITE_BUSY or savepoint collisions");
    }
    // Cancel caller future mid-write and assert subsequent write succeeds cleanly:
    let p2 = pool.clone();
    let h = tokio::spawn(async move {
        let _ = p2.write_tx(|conn| async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            conn.execute("INSERT INTO globalmeta (key, value) VALUES ('after', '1')", ()).await
        }).await;
    });
    tokio::time::sleep(Duration::from_millis(5)).await;
    h.abort();
    assert!(pool.write_tx(|conn| async move { conn.execute("SELECT 1", ()).await }).await.is_ok());
}
```

---

### #2. `DownloadQueue` + `Downloader` Single-Owner Actor (Fixes 4 Verified Live Races!)
- **Pillar:** Safety + Actor | **Impact:** Critical | **Effort:** Medium | **Status:** Drop-in (`tokio` channels) / `[ADR required]` (`CancellationToken`) | **Related:** `OPTIMIZATIONS.md #7`, `OPTIMIZATIONS_DEEP.md #7`
- **Locations:** `rust/core/src/download/manager.rs:23-36, 80-182, 593-620`, `rust/core/src/download/downloader.rs:19-80`

#### Failure Interleaving Traces (4 Verified Bugs!)
1. **Duplicate concurrent workers for the same `source_id` (`downloader.rs:48-80`):** Worker A exits `run_loop` → sets `active = false`. `stop()` awaits Worker A's handle and pauses before line 79 (`self.active.store(false)`). Meanwhile `start()` CASes `active: false → true` and spawns Worker B. `stop()` resumes line 79 and overwrites `active = false`! A 3rd caller's `start()` CASes `false → true` again, launching **duplicate Worker C concurrently with Worker B** on the exact same chapter directory!
2. **Silent `JoinHandle` loss via `try_lock` (`downloader.rs:68-70`):** If `stop()` holds `self.task.lock().await` while `start()` runs `self.task.try_lock()`, `try_lock` fails and **silently drops (detaches) the new `JoinHandle`** — creating an unstoppable zombie worker while `clear()` wipes the queue!
3. **Uncancellable `schedule_start` (`manager.rs:141-147`):** Enqueueing followed within 1 s by `stop()`/`clear()` gets overridden 1 s later when the detached `sleep(START_DELAY)` wakes and restarts downloads!
4. **Dropped GraphQL updates (`manager.rs:107-111`) + `refresh_downloaders` TOCTOU (`manager.rs:149-182`):** `notify_all_clients` clones `pending_updates`, unlocks, then re-locks to `.clear()` — silently wiping any update pushed between clone and clear! And `refresh_downloaders` releases `downloaders` and `queue` locks before launching workers, exceeding `max_sources_in_parallel`.

#### Before
```rust
// rust/core/src/download/downloader.rs:48-80 (9 locks/atomics across SharedState + Downloader!)
if self.active.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() { return; }
...
if let Ok(mut guard) = self.task.try_lock() { *guard = Some(handle); } // silently detaches on contention!
...
pub async fn stop(&self) {
    let _ = self.cancel_tx.send(true);
    let handle = self.task.lock().await.take();
    if let Some(join_handle) = handle { let _ = join_handle.await; }
    self.active.store(false, Ordering::SeqCst); // clobbers concurrent start()!
}
// rust/core/src/download/manager.rs:107-111
if gql_emit {
    let updates = build_download_updates(state, false);
    state.lock_updates().clear(); // TOCTOU wipes concurrent pushes!
    let _ = state.updates_tx.send(updates);
}
```

#### After
```rust
// Single-owner DownloadActor (0 Mutexes, 0 PoisonError, 0 try_lock, 0 TOCTOU!):
enum DownloadCmd {
    Enqueue { items: Vec<DownloadQueueItem>, reply: oneshot::Sender<()> },
    Dequeue { chapter_ids: Vec<i32>, reply: oneshot::Sender<Vec<i32>> },
    Reorder { reorders: Vec<ChapterDownloadReorder>, reply: oneshot::Sender<Result<()>> },
    Start,
    Stop { reply: oneshot::Sender<()> },
    Clear { reply: oneshot::Sender<()> },
    SetMaxSources { max: usize, reply: oneshot::Sender<()> },
    WorkerProgress { source_id: i64, chapter_id: i32, progress: f32, immediate: bool, reply: oneshot::Sender<StepDecision> },
    WorkerDone { source_id: i64, chapter_id: i32, outcome: Result<(), WorkerError> },
    Shutdown { reply: oneshot::Sender<()> },
}

struct DownloadActor {
    queue: Vec<DownloadQueueItem>,
    pending_updates: Vec<DownloadUpdate>,
    active_workers: HashMap<i64, (CancellationToken, JoinHandle<()>)>,
    delayed_start: Option<Pin<Box<tokio::time::Sleep>>>, // Stop simply sets `self.delayed_start = None`!
    max_sources_in_parallel: usize,
    download_as_cbz: bool,
    status_watch: watch::Sender<Arc<DownloadStatus>>,    // lock-free O(1) `status()`!
    updates_tx: broadcast::Sender<Arc<DownloadUpdates>>,
}
// Actor loop multiplexes `cmd_rx.recv()` and `delayed_start` inside ONE `tokio::select!`.
// `pending_updates` is drained via `std::mem::take(&mut self.pending_updates)` — impossible to drop updates!
// Queue persistence is debounced and offloaded via `spawn_blocking` + atomic temp-file rename (#5).
```

#### Concurrency Stress Test Harness
Spawn 8 threads looping `enqueue`/`start`/`stop`/`clear` concurrently with a mock source holding an `AtomicUsize` per-source active counter — assert `active_per_source <= 1`, `active_sources <= max_sources_in_parallel`, zero downloads start after `stop()` + `sleep(START_DELAY + 200ms)`, and union of `subscribe_updates()` contains 100% of pushed chapter IDs.

---

### #3. `Updater` Single-Owner Epoch Actor (Fixes 6 Verified Live Bugs!)
- **Pillar:** Safety + Actor | **Impact:** Critical | **Effort:** Medium | **Status:** Drop-in (`tokio`) / `[ADR required]` (`CancellationToken`) | **Related:** `OPTIMIZATIONS.md #5`, `OPTIMIZATIONS_DEEP.md #7`
- **Locations:** `rust/core/src/update/updater.rs:31-41, 132-199, 262, 272-442, 509-573`

#### Failure Interleaving Traces (6 Verified Bugs!)
1. **Auto-update silently aborts a user's manual update (`updater.rs:428-435`):** `run_auto_update_task` checks `is_running == false`, awaits `list_user_ids().await`, and then unconditionally calls `self.reset()` — killing any manual update started during the `.await`!
2. **Double-fire on `trigger_immediately` (`updater.rs:401-420`):** Tokio's `interval.tick().await` fires immediately on tick 0; if `delay == 0`, BOTH line 404 and line 418 run `run_auto_update_task()` simultaneously!
3. **`add_categories_to_update_queue` vs `reset()` race (`updater.rs:282-348`):** Calls `reset()` then awaits 3 DB queries; if the user clicks Stop (`reset()`) during those DB queries, it resumes and enqueues jobs AFTER `reset()`!
4. **Old worker deletes a NEW source channel (`updater.rs:532-533`):** After `reset()` clears `source_channels`, a newly started update inserts a fresh channel under `&source_key`; the exiting old worker runs `guard.source_channels.remove(&source_key)`, deleting the new channel!
5. **Permanent `Arc` cycle leak (`updater.rs:187-199`):** `_notify_handle` captures `notify_inner = Arc::clone(&inner)` which owns `notify_tx` → `notify_rx.recv()` NEVER terminates and `UpdaterInner` is never freed!
6. **Detached `set_max_sources_in_parallel` permit-drain race (`updater.rs:262`)** + **unsafe `handle.abort()` mid-DB transaction (`updater.rs:367`)**.

#### Before
```rust
// rust/core/src/update/updater.rs:426-435, 525-535
async fn run_auto_update_task(&self) {
    self.save_last_automated_update_timestamp();
    if self.status().is_running { return; }
    let Ok(user_ids) = list_user_ids(&self.inner.conn).await else { return; };
    self.reset(); // ABORTS any manual update started during list_user_ids().await!
}
...
let handle = tokio::spawn(async move {
    while let Some(job) = rx.recv().await { ... }
    let mut guard = lock_state(&worker_inner);
    guard.source_channels.remove(&source_key); // deletes NEW channel after reset()!
});
```

#### After
```rust
// Single-owner UpdaterActor with monotonic `epoch: u64` & JoinSet dispatch (0 Mutexes, 0 Arc cycles, 0 idle workers!):
struct UpdaterActor {
    epoch: u64,                                               // incremented on Reset; stale completions ignored!
    epoch_token: CancellationToken,                           // checked BEFORE DB commit (never aborts mid-tx!)
    tracker: IndexMap<i32, UpdateJob>,
    per_source_queues: HashMap<String, VecDeque<UpdateJob>>,  // NO resident per-source worker tasks!
    active_sources: HashSet<String>,                          // or HashMap<String, usize> for #12!
    in_flight: JoinSet<(u64, String, UpdateJob, Result<()>)>, // bounded by `max_sources_in_parallel`!
    max_sources_in_parallel: usize,                           // dynamically enforced on dispatch — no Semaphore::forget()!
    debounce_deadline: Option<tokio::time::Instant>,          // replaces leaked `_notify_handle` Arc cycle!
    next_auto_update: Option<(tokio::time::Instant, Duration)>, // replaces detached scheduler & double-fire bug!
    snapshot_tx: watch::Sender<Arc<UpdaterSnapshot>>,         // lock-free `status()` & `is_running()`!
    updates_tx: broadcast::Sender<Arc<UpdateUpdates>>,
}
// When `EnqueueCategories` completes DB queries, actor checks `cmd_epoch == self.epoch` before inserting!
// Auto-update checks `self.active_count() == 0` and starts inside the same actor turn — zero TOCTOU!
```

#### Concurrency Stress Test Harness
Pause `list_user_ids` on a `tokio::sync::Notify` barrier, start a manual update, release the barrier, and assert the manual update is NOT aborted; drop `Updater` and assert `Arc::strong_count` drops to 0 (proving zero `Arc` cycle!).

---

### #4. Structured Concurrency Supervision Tree (`TaskTracker` + `CancellationToken`) & 3-Phase Graceful Shutdown
- **Pillar:** Structured Concurrency | **Impact:** Critical | **Effort:** Medium | **Status:** `[ADR required]` (`tokio-util = { version = "0.7", features = ["rt"] }`) | **Related:** `OPTIMIZATIONS_DEEP.md #3, #10`
- **Locations:**
  - `rust/app/src/main.rs:41-88` (double `shutdown_signal()`, drops `running.downloads`!)
  - `rust/core/src/bootstrap.rs:66-70, 479-517`
  - All 11 detached `tokio::spawn` sites (`download/manager.rs:143`, `update/updater.rs:262,403`, `webui/manager.rs:212,472`, `library/thumbnail.rs:60`, `opds/builder/prefetch.rs:38`, `rest/chapter_page.rs:110`, `graphql/api_jobs/backup_mutation.rs:114`, `source/client.rs:262`, `graphql/http.rs:94` 24h sleep task) + 9 partially-tracked tasks

#### Failure Scenarios Today on `SIGINT`/`SIGTERM`
1. `main.rs:60,64` creates TWO separate `shutdown_signal()` futures inside `tokio::select!`.
2. `running.downloads` is dropped without calling `downloads.stop().await` — CBZ writes are torn mid-file and `download-queue.json` isn't flushed.
3. Open WebSockets (`graphql/ws.rs`) never watch a shutdown token, so `axum::serve::with_graceful_shutdown` **always hangs for the full 10-second hard kill** without sending `Close(1001)`.
4. Turso WAL never runs `PRAGMA wal_checkpoint(TRUNCATE)`; KOReader 5 s debounced pushes are discarded; `/tmp/Tachidesk-<uuid>` leaks on every restart; JVM child (`HostClient`) relies on `kill_on_drop` blocked by detached `read_loop`'s `Arc<Inner>`; in-flight backup restores (`backup_mutation.rs:114`) are aborted mid-restore!

#### Before
```rust
// rust/app/src/main.rs:47-68
let running = suwayomi_core::bootstrap::start(settings).await.map_err(Error::Bootstrap)?;
serve(running.router, running.port).await // running.downloads dropped here!
...
let serving = axum::serve(listener, app).with_graceful_shutdown(shutdown_signal());
tokio::select! {
    served = std::future::IntoFuture::into_future(serving) => served.map_err(Error::Serve),
    () = async {
        shutdown_signal().await; // second signal listener!
        tokio::time::sleep(Duration::from_secs(10)).await;
    } => Ok(()),
}
```

#### After
```rust
// Structured 3-phase shutdown in rust/app/src/main.rs + ShutdownHandle on Running:
pub struct ShutdownHandle {
    pub http_token: CancellationToken, // Phase 1: stop TCP accept + close WS with Close(1001)
    pub bg_token: CancellationToken,   // Phase 2: cancel background prefetch/timers/reaper
    pub tracker: TaskTracker,          // Tracks EVERY spawned actor & background task!
    // Actor handles: koreader, downloads, updater, backup, host_client, db_pool, temp_storage
}

// Single shared shutdown signal drives ordered teardown:
let shutdown_once = tokio::spawn(async move {
    shutdown_signal().await;
    http_token.cancel();
});
let _ = tokio::time::timeout(
    Duration::from_secs(3),
    axum::serve(listener, running.router).with_graceful_shutdown(running.shutdown.http_token.cancelled_owned()),
).await;
// Phase 2: flush KOReader -> stop DownloadActor -> stop UpdaterActor -> stop BackupActor -> cancel bg_token -> tracker.wait(5s)
// Phase 3: HostActor.shutdown() (close stdin + wait + kill) -> DbPool.shutdown() (WAL TRUNCATE) -> temp_storage.cleanup()
```

#### Concurrency Verification Harness
Start server on scratch `rootDir` with 1 open WebSocket client + 1 queued KOReader push + 1 active backup temp file, send `shutdown_token.cancel()`, and assert: (1) WS receives `Close(1001)` in <500 ms (NOT 10 s!); (2) KOReader mock received flushed push; (3) `<db>-wal` is 0 bytes; (4) `/tmp/Tachidesk-*` folder is deleted!

---

### #5. Atomic Temp-File Helper (`NamedTempFile`) & `.pins.json` Lock (Fixes `.tmp`/`.part` Collisions & Anti-Downgrade Lost Update)
- **Pillar:** Safety / Races | **Impact:** Critical | **Effort:** Low–Medium | **Status:** `[ADR required]` (`tempfile` — or zero-dep unique `.{name}.{pid}.{uuid}.tmp` helper) | **Related:** `OPTIMIZATIONS_DEEP.md #4`
- **Locations:**
  - `rust/core/src/storage/image_response.rs:130-150, 222-246` (predictable `{file_path}.tmp` + **deletes `actual_path` BEFORE rename!**)
  - `rust/core/src/extension/install.rs:38-46, 74-118, 167-172` (predictable `.part` + **`.pins.json` read-modify-write lost update!**)
  - `rust/core/src/rest/media.rs:79-110` (in-place non-atomic `tokio::fs::write` serving half-written JPEGs!)
  - `rust/core/src/shared_prefs.rs:90-93`, `rust/core/src/user/backfill.rs:35-38` (`fs::copy` instead of rename!), `rust/core/src/local/cover.rs:47-58`, `rust/core/src/download/persistence.rs:14-24`

#### Failure Interleaving Traces
1. **Ed25519 anti-downgrade `sequence` rollback (`extension/install.rs:74-118`):** Store A and Store B install/pin concurrently. Both read `.pins.json`, `.await` HTTP `signed_index()`, and write `.pins.part` → rename `.pins.json`. Concurrent writes collide on `.pins.part` (`ENOENT`) AND suffer a read-modify-write lost update that wipes another store's key or rolls back `pin.sequence`!
2. **Broken cache window (`storage/image_response.rs:147-150`):** `if Path::new(&actual_path).exists() { fs::remove_file(&actual_path)?; } fs::rename(&temporary_path, &actual_path)?;` leaves a window where `actual_path` does not exist for concurrent readers, and two concurrent writers collide on `{file_path}.tmp`!
3. **Half-written JPEG cached for 24h (`rest/media.rs:80-110`):** Reader observes `!cached.is_empty()` mid-`tokio::fs::write` and serves a truncated JPEG with `Cache-Control: max-age=86400`.

#### Before
```rust
// rust/core/src/storage/image_response.rs:130-150
let temporary_path = format!("{file_path}.tmp");
...
if Path::new(&actual_path).exists() { fs::remove_file(&actual_path)?; } // breaks concurrent readers!
fs::rename(&temporary_path, &actual_path)?;
// rust/core/src/extension/install.rs:42-44
let temp = target.with_extension("part");
std::fs::write(&temp, bytes)?;
std::fs::rename(&temp, target)?;
```

#### After
```rust
// Shared atomic write helper in rust/core/src/util/fs.rs (safe on POSIX & Windows MOVEFILE_REPLACE_EXISTING!):
pub fn write_atomic(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    std::io::Write::write_all(&mut tmp, bytes)?;
    tmp.persist(target).map(|_| ()).map_err(|err| err.error)
}
// In extension/install.rs: serialize `.pins.json` read-modify-write under a per-dir `tokio::sync::Mutex<()>`
// (re-reading `.pins.json` AFTER HTTP await, merging `max(old.sequence, new.sequence)` before `write_atomic`!).
// Use `write_atomic` across image_response.rs, rest/media.rs, shared_prefs.rs, backfill.rs, local/cover.rs,
// config/mod.rs, and download/persistence.rs!
```

#### Concurrency Stress Test Harness
Spawn 16 OS threads calling `write_atomic`, `save_image`, and `pin_store` simultaneously on identical targets while 8 reader threads continuously read & decode JPEGs/JSON — assert **0 `ENOENT`/parse/decode errors** and **100% of pinned stores preserved**.

---

### #6. `HostClient` Single-Owner Actor & Cancellation-Safe Framed Writer
- **Pillar:** Safety + Actor | **Impact:** Critical | **Effort:** Medium | **Status:** Drop-in (`tokio` channels) | **Related:** `OPTIMIZATIONS.md #27`
- **Locations:** `rust/core/src/source/client.rs:39-55, 135-143, 180-232, 262, 287-318, 388-399, 525-593`

#### Failure Interleaving Traces (Verified Bugs!)
1. **Cross-generation `pending.clear()` wipes healthy RPCs (`client.rs:388-399`):** `shutdown(gen=1)` drops `state` lock before calling `inner.pending.lock().await.clear()`. A concurrent caller starts Host `gen=2` and inserts `id=42` into `pending` — then `shutdown(gen=1)` wipes `id=42`!
2. **Mid-write cancellation corrupts JSON-RPC framing (`client.rs:293-305`):** Dropping a caller between `stdin.write_all(line)` and `stdin.write_all(b"\n")` leaves a half-frame in the pipe, corrupting all subsequent RPCs; a full pipe holds `state.lock().await` forever, deadlocking `shutdown()`!
3. **Cancellation resource leaks:** Dropping `call_value()` leaks `id` in `pending`; dropping `call_with_progress()` leaks the `forward` task; dropping `fetch_image`/`fetch_thumbnail` leaks `suwayomi-<uuid>.tmp` on disk; `read_back` blocks Tokio via `std::fs::read`; `start_kill()` without `wait()` leaves zombie JVM processes.

#### Before
```rust
// rust/core/src/source/client.rs:293-305, 388-399
let mut state = self.inner.state.lock().await;
stdin.write_all(line.as_bytes()).await...?;
stdin.write_all(b"\n").await...?;
let result = stdin.flush().await;
...
drop(state);
inner.pending.lock().await.clear(); // wipes live RPCs from gen+1!
```

#### After
```rust
// Single-owner HostActor (0 Mutexes, 0 Atomics, 0 per-call forwarder spawns, 100% atomic framed writes!):
enum HostCmd {
    Call { method: String, params: Value, progress: Option<ProgressTx>, reply: oneshot::Sender<Result<Value, SourceError>> },
    LoadExtension { registration: ExtensionLoad, reply: oneshot::Sender<Result<Vec<SourceInfo>, SourceError>> },
    UnloadExtension { jar_path: String, source_ids: Vec<i64>, reply: oneshot::Sender<Result<(), SourceError>> },
    Shutdown { reply: oneshot::Sender<()> },
}
// Actor owns `proc: Option<RunningHost>`, `pending: HashMap<u64, PendingRpc>`, `progress_sinks: HashMap<u64, ProgressTx>`
// (direct O(1) progress routing — no broadcast lag, no per-call forwarder task!).
// Complete `line + "\n"` frames go to a dedicated `stdin` writer task (caller drop NEVER splits a JSON frame!).
// On Shutdown: drop stdin -> wait(2s) -> child.kill().await + child.wait().await (0 zombies!).
// Wrap temp scratch paths in `ScratchFileGuard(PathBuf)` with `tokio::fs::read` + `tokio::fs::remove_file`.
```

#### Concurrency Verification Harness
Using `from_spawner` + channel-controlled fake `HostIo`: (1) kill `gen=1` while issuing an RPC on `gen=2` and assert `gen=2`'s RPC completes cleanly; (2) cancel `call_with_progress` & `fetch_image` mid-flight and assert `pending.is_empty()` and 0 leaked `.tmp` files.

---

### #7. `WasmHost` Parallel Non-Blocking Cranelift Compile (`rayon`/`thread::scope`) & `WasmSource::set_preference` Generation-Corruption Fix
- **Pillar:** Safety + CPU Parallel | **Impact:** Critical | **Effort:** Medium | **Status:** Drop-in (`thread::scope` + `JoinSet` + `Mutex`) / `[ADR required]` (`rayon`) | **Related:** `OPTIMIZATIONS.md #3, #13`
- **Locations:** `rust/core/src/source/wasm.rs:88-137, 203-224, 415-448`, `rust/core/src/source/wasm_extensions.rs:55-87`

#### Failure Interleaving Trace & Parallelism Analysis
1. **Silent permanent preference reversion (`wasm.rs:425-446`):**
   - Task A (`set_preference(1, A)`) and Task B (`set_preference(2, B)`) both acquire `gen=0` instances (`inst1`, `inst2`).
   - Task A applies `(1, A)` to `inst1`, bumps `generation = 1`, clears pool, pushes `(1, inst1)`.
   - Task B applies `(2, B)` to `inst2`, bumps `generation = 2`, clears pool (dropping `inst1`!), and pushes **`(2, inst2)` — which NEVER had `(1, A)` applied!** Every future `acquire()` reuses `inst2` with preference 1 silently reverted!
2. **Serialized Cranelift JIT under `std::sync::Mutex` on Tokio threads (`wasm.rs:203-216`, `wasm_extensions.rs:63-86`):** 50 unique `.wasm` extensions × ~120 ms Cranelift JIT = **6.0 s** on 1 core blocking Tokio! Deduplicating unique `engines/<hash>.wasm` paths, compiling them in parallel across all cores via `rayon::into_par_iter()` (or `std::thread::scope` inside `spawn_blocking`) WITHOUT holding the cache lock, and instantiating manifests concurrently via `JoinSet` cuts cold boot to **~0.9–1.2 s (4–8× faster)**!

#### Before
```rust
// rust/core/src/source/wasm.rs:203-215 & 436-445
let mut components = self.components.lock().map_err(|_| other("component cache poisoned"))?;
if let Some(component) = components.get(path) { return Ok(component.clone()); }
let bytes = std::fs::read(path).map_err(other)?;
let component = Component::new(&self.engine, bytes).map_err(other)?; // JIT under std::sync::Mutex on Tokio!
...
// In set_preference:
let new_gen = { let mut state = self.extension.preferences.write().await; state.generation += 1; ... };
let mut pool = self.extension.pool.lock().await;
pool.clear();
pool.push((new_gen, instance)); // `instance` may be missing a concurrent Task A preference!
```

#### After
```rust
// 1. Serialize preference mutations BEFORE acquire() with `pref_write_lock: tokio::sync::Mutex<()>`
//    and store deduplicated `updates: IndexMap<(i64, usize), PrefValue>`:
let _write_guard = self.extension.pref_write_lock.lock().await;
let (_permit, acquired_gen, mut instance) = self.extension.acquire().await?;
// ... apply call_call on instance ...
let new_gen = {
    let mut state = self.extension.preferences.write().await;
    state.generation = state.generation.saturating_add(1);
    state.updates.insert((self.info.id, position), value);
    state.generation
};
let mut pool = self.extension.pool.lock().await;
pool.clear();
pool.push((new_gen, instance)); // guaranteed to contain ALL updates up to `new_gen`!

// 2. Parallel Cranelift compilation across all cores (outside Mutex!) in wasm_extensions.rs:
let compiled: Vec<(PathBuf, Result<Component, SourceError>)> = tokio::task::spawn_blocking(move || {
    unique_engines
        .into_par_iter() // or zero-dep std::thread::scope chunked by available_parallelism
        .map(|p| {
            let res = std::fs::read(&p)
                .map_err(other)
                .and_then(|bytes| Component::new(&engine, bytes).map_err(other));
            (p, res)
        })
        .collect()
}).await.map_err(other)?;
host.insert_compiled(compiled)?;
// Then instantiate & call_manifest concurrently via JoinSet!
```

#### Concurrency Verification Harness
Call `set_preference(0, "a")` and `set_preference(1, "b")` concurrently via `tokio::join!` and assert the next `preferences()` call observes **both** `"a"` and `"b"`; benchmark cold startup of 20 `.wasm` files on 8 cores (expected: 4–8× speedup).

---

## Tier 2 — Lock-Free Data Structures, Single-Flight Hardening & Async I/O Pipelining (Items #8–#15)

### #8. Wait-Free & Sharded Read-Heavy State (`ArcSwap` + `DashMap` + Atomics — Fixes Live WebUI Hot-Reload Bug!)
- **Pillar:** Lock-Free | **Impact:** High | **Effort:** Low–Medium | **Status:** `[ADR required]` (`arc-swap`, `dashmap`, `parking_lot`) | **Related:** `OPTIMIZATIONS.md #9, #27`, `OPTIMIZATIONS_DEEP.md #6`
- **Locations:**
  - `rust/core/src/config/mod.rs:150-216` (`ServerConfig` — global `Mutex` held across blocking `fs::write`!)
  - `rust/core/src/source/registry.rs:18-51` (`SourceRegistry` — `RwLock` read on every manga/page/search!)
  - `rust/core/src/server/session.rs:17-70` (`SessionStore` — global `Mutex` + O(N) `retain` on EVERY HTTP request!)
  - `rust/core/src/webui/manager.rs:42-50`, `rust/core/src/bootstrap.rs:295-301`, `rust/core/src/server/mod.rs:53` (`WebRoot` snapshotted ONCE at startup!)
  - `rust/core/src/track/preferences.rs:79-122` (`FileStore` — exclusive `Mutex` held across XML disk writes!)
  - `rust/core/src/source/host_http.rs:207-259` (`user_agents` `RwLock` + `inflight` `Mutex`), `rust/core/src/server/unmatched.rs:41-42` (`ASSET_CACHE`)

#### Diagnosis & Live Functional Bug
1. **Live WebUI Hot-Reload Bug (`bootstrap.rs:295-301`):** `bootstrap::start` snapshots `manager.served_root()` **once** into `ServerDeps::web_root: Option<Arc<WebRoot>>`. Updating WebUI via GraphQL (`start_download` → `serve()`) updates `WebInterface.served_root`, **but `server/unmatched.rs:55` never sees the new `WebRoot` until server restart!** Sharing `Arc<ArcSwapOption<WebRoot>>` between `WebInterface` and `ServerDeps` fixes hot-reload AND removes `served_root: Mutex<Option<String>>`.
2. **Hot-path lock contention across 6 read-heavy registries/caches:**
   - `ServerConfig`: `set()` holds `std::sync::Mutex` across blocking `fs::read_to_string` + `fs::write`, stalling ALL HTTP requests; every `get_json` allocates `format!("{PREFIX}{key}")` and converts `HoconValue -> Value`.
   - `SessionStore`: acquires a global `Mutex` and runs an O(N) `entries.retain(...)` on every single HTTP request.
   - `SourceRegistry`, `FileStore`, `HostHttp::user_agents`, `ASSET_CACHE`: 99.9%+ reads paying OS mutex/rwlock contention.

#### Before
```rust
// rust/core/src/bootstrap.rs:295-301 — snapshotted ONCE; live WebUI updates ignored!
let web_root = manager.served_root().map(|served| {
    let files = PathBuf::from(served);
    Arc::new(WebRoot { index: files.join("index.html"), files })
});
// rust/core/src/config/mod.rs:150-154
pub struct ServerConfig { file: PathBuf, props: HashMap<String, String>, values: Mutex<IndexMap<String, HoconValue>> }
// rust/core/src/server/session.rs:37-43
let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
entries.retain(|_, entry| entry.last_seen.elapsed() < timeout); // global Mutex + O(N) scan per HTTP req!
```

#### After
```rust
// 1. Wait-free ServerConfig (ArcSwap<ConfigSnapshot> + separate write serializer):
struct ConfigSnapshot { hocon: IndexMap<String, HoconValue>, json: HashMap<String, Value> }
pub struct ServerConfig {
    file: PathBuf,
    props: HashMap<String, HoconValue>,     // PREFIX stripped & pre-parsed once at open()
    snapshot: arc_swap::ArcSwap<ConfigSnapshot>,
    write_lock: parking_lot::Mutex<()>,     // readers NEVER block during disk writes!
}

// 2. Wait-free hot-reloading WebRoot shared by WebInterface & ServerDeps:
pub type SharedWebRoot = Arc<arc_swap::ArcSwapOption<WebRoot>>;
// WebInterface::serve() calls `self.state.web_root.store(Some(Arc::new(new_root)))` + clears ASSET_CACHE!

// 3. Sharded lock-free-touch SessionStore (DashMap + AtomicU64 last_seen):
struct Entry { attributes: HashMap<String, String>, last_seen_secs: AtomicU64 }
pub struct SessionStore { epoch: Instant, idle_timeout_secs: u64, entries: dashmap::DashMap<String, Entry> }
// `get()` takes ONLY a shard read guard & updates `last_seen_secs.store(now, Ordering::Relaxed)` — zero write lock!
// Periodic 60 s background sweep under CancellationToken handles expiry.

// 4. Same pattern for:
//    - SourceRegistry: `ArcSwap<HashMap<i64, Arc<dyn Source>>>` + write_lock
//    - FileStore: `ArcSwap<BTreeMap<String, String>>` + write_lock + batched `update_many`
//    - HostHttp: `has_user_agents: AtomicBool` fast-path + `DashMap<String, String>` / `DashMap<String, InflightEntry>`
//    - ASSET_CACHE: `DashMap<PathBuf, Arc<CachedAsset>>` (byte-budgeted)
```

#### Concurrency Stress Test Harness
Run 16 concurrent reader tasks hitting `ServerConfig::get_json` & `SessionStore::get` at 100k ops/s while 2 writer tasks call `ServerConfig::set` & `SessionStore::create` — assert zero lock stalls; trigger `WebInterface::serve()` with a new directory and assert `GET /` immediately serves the new `index.html`.

---

### #9. `WebInterface` Serialization Mutex + Monotonic Status Lock (Fixes Sampler Overwriting `Finished`/`Error` & Extract/Serve Races!)
- **Pillar:** Safety / Races | **Impact:** High | **Effort:** Medium | **Status:** Drop-in (`tokio::sync::Mutex`) / `[ADR required]` (`parking_lot`) | **Related:** `OPTIMIZATIONS.md #21`, `OPTIMIZATIONS_DEEP.md #3`
- **Locations:** `rust/core/src/webui/manager.rs:171-233, 269-287, 337-353, 469-477`, `rust/core/src/webui/client.rs:274-278`, `rust/core/src/webui/web_interface.rs:129-154`

#### Failure Interleaving Traces (Verified Live Bugs!)
1. **UI stuck on `Downloading 80%` forever (`webui/manager.rs:199-219`):**
   - Sampler task runs line 214: `let pending = lock(&state.pending).take()` (gets `Downloading 80%`), drops lock, yields before line 216.
   - Download finishes and calls `emit(ver, Finished, 100, true)`: clears `pending`, calls `status.send_replace(Finished)`.
   - Sampler resumes line 216: calls `state.status.send_replace(Downloading 80%)` — **permanently overwriting `Finished`!**
2. **Concurrent `start_download` / `setup_web_ui` / `serve` filesystem corruption:** Zero lock serializes `install_version` / `serve` — two concurrent calls collide on `{flavor}-{version}.zip`, delete `web_ui_root` mid-extract, and wipe `web_ui_serve` in-place while live HTTP requests read from it! Plus `update_served` holds `Mutex<Prefs>` across blocking `std::fs::write`.

#### Before
```rust
// rust/core/src/webui/manager.rs:199-219
if immediate {
    *lock(&self.state.pending) = None;
    self.state.status.send_replace(status);
    return;
}
...
tokio::spawn(async move {
    tokio::time::sleep(SAMPLE_INTERVAL).await;
    let pending = lock(&state.pending).take(); // lock dropped BEFORE send_replace!
    if let Some(status) = pending {
        state.status.send_replace(status); // overwrites newer Finished/Error!
    }
});
```

#### After
```rust
// 1. Hold the lightweight parking_lot::Mutex across O(1) non-blocking `watch::Sender::send_replace`!
if immediate {
    let mut pending = self.state.pending.lock();
    *pending = None;
    self.state.status.send_replace(status); // atomic with clearing pending!
    return;
}
// Inside sampler task:
{
    let mut pending = state.pending.lock();
    if let Some(status) = pending.take() {
        state.status.send_replace(status); // impossible to overwrite a newer immediate state!
    }
}

// 2. Add `update_lock: tokio::sync::Mutex<()>` on WebInterface::State (`try_lock()` in start_download),
//    use `tempfile::tempdir_in(&tmp_dir)` for validation & versioned serve dirs swapped via ArcSwapOption<WebRoot> (#8)!
```

#### Concurrency Verification Harness
Call `emit("r1", Downloading, 50, false)`, call `emit("r1", Finished, 100, true)` before `SAMPLE_INTERVAL`, sleep past `SAMPLE_INTERVAL`, assert `status().state == UpdateState::Finished`; invoke `start_download` concurrently twice and assert only one download runs.

---

### #10. Single-Flight Multi-Waiter Cancellation Hardening in `pages/cache.rs` & `source/host_http.rs`
- **Pillar:** Safety / Concurrency | **Impact:** High | **Effort:** Low–Medium | **Status:** Drop-in | **Related:** `OPTIMIZATIONS_DEEP.md #2, #6`
- **Locations:** `rust/core/src/pages/cache.rs:26-58, 122-148`, `rust/core/src/source/host_http.rs:87-101, 215, 302-396, 444-470, 541-553`

#### Failure Interleaving Traces (Verified Live Bugs!)
1. **Multi-waiter spurious 500s on leader disconnect (`pages/cache.rs:135-148`):** Leader L, Waiter W1, Waiter W2 request the same page. L disconnects → `InflightGuard::drop` sends `Failed` (and removes `self.key` unconditionally with no entry `id: u64` check!). W1 wakes and becomes new `Leader`. W2 wakes, calls `claim_inflight`, sees W1 (`InflightRole::Waiter`), and **immediately fails with `Err("concurrent image fetch failed")`** instead of waiting on W1!
2. **Leader disconnect kills ALL unrelated Cloudflare waiters (`source/host_http.rs:547-550`):** When Leader L disconnects mid-FlareSolverr, `rx.changed().await` returns `Err` → `wait_inflight` returns `InflightOutcome::Failed("Cloudflare bypass cancelled")` → **every unrelated waiter fails** instead of re-electing a leader!
3. **`NotDetected` causes N× serial 70 s FlareSolverr browser solves (`source/host_http.rs:333-341`):** When FlareSolverr returns `"not detected"`, all N waiters loop back into `enter_inflight` and each sequentially runs a fresh 70 s FlareSolverr solve behind global `solver_lock: AsyncMutex<()>`!

#### Before
```rust
// rust/core/src/pages/cache.rs:135-146
match claim_inflight(file_path.clone()) {
    InflightRole::Waiter(rx) => {
        if let InflightOutcome::Ready(image) = wait_inflight(rx).await { return Ok((*image).clone()); }
        match claim_inflight(file_path.clone()) {
            InflightRole::Leader(g) => g,
            InflightRole::Waiter(_) => return Err(Error::Io("concurrent image fetch failed".to_owned())), // kills W2+!
        }
    }
    InflightRole::Leader(g) => g,
}
// rust/core/src/source/host_http.rs:547-550
if rx.changed().await.is_err() {
    return InflightOutcome::Failed(SourceError::Other(format!("Cloudflare bypass cancelled for {host}")));
}
```

#### After
```rust
// 1. pages/cache.rs: tag entries with `id: u64`, distinguish `Cancelled` (on Drop) vs `Failed(String)` (real error),
//    and loop up to MAX_REELECT = 3 on `Cancelled` so W2..WN cleanly await the new Leader W1!
for _ in 0..3 {
    match claim_inflight(file_path.clone()) {
        InflightRole::Leader(guard) => return fetch_as_leader(guard, ...).await,
        InflightRole::Waiter(rx) => match wait_inflight(rx).await {
            InflightOutcome::Ready(image) => return Ok((*image).clone()),
            InflightOutcome::Cancelled => continue, // re-elect or join new leader!
            InflightOutcome::Failed(msg) => return Err(Error::Io(msg)),
        },
    }
}

// 2. source/host_http.rs: return `InflightOutcome::LeaderCancelled` on `rx.changed().is_err()` (loop to re-elect!),
//    break out on `NotDetected` (run single retry/fallback instead of N sequential 70 s browser solves!),
//    and replace global `solver_lock: AsyncMutex<()>` with configurable `Semaphore` (e.g. 2 permits).
```

#### Concurrency Verification Harness
Spawn 1 leader + 4 waiters against a barrier-blocked mock fetcher for both `cached_image` and `HostHttp::resolve_cloudflare`; abort the leader mid-flight and assert **all 4 waiters succeed via 1 re-elected leader**.

---

### #11. Bounded Concurrent Page Download Pipeline (`JoinSet` + `Semaphore(4)` + `spawn_blocking` CBZ) & Parallel `DownloadQueue::stop`
- **Pillar:** Async Pipeline | **Impact:** High (3–4× faster chapter downloads) | **Effort:** Medium | **Status:** `[ADR required]` (default page concurrency = 4); `spawn_blocking` CBZ & parallel `stop()` are **Drop-in** | **Related:** `OPTIMIZATIONS.md #7`
- **Locations:** `rust/core/src/download/provider.rs:165-252`, `rust/core/src/download/manager.rs:593-600`

#### Concurrency & Speedup Analysis
- `download_chapter_files` currently fetches **1 page at a time**: 40 pages × 250 ms HTTP RTT = **10.0 seconds** per chapter!
- Pipelining **4 concurrent pages per chapter** (`JoinSet` + `Semaphore(4)` after pre-loading `manga`, `chapter`, and `Vec<Page>` once so page tasks don't contend on `&Connection`, and offloading `save_image`/`create_cbz_from_dir`/`extract_cbz_file`/`hash_file` to `spawn_blocking`) cuts chapter download time to **~2.6–3.3 seconds (3–4× faster)**!
- `DownloadQueue::stop` (`manager.rs:593-600`) currently awaits `downloader.stop().await` sequentially instead of cancelling all downloaders first and joining concurrently via `JoinSet`.

#### Before
```rust
// rust/core/src/download/provider.rs:206-225
for page_num in 0..page_count {
    let (bytes, mime) = get_page_image(page_ctx, i64::from(manga_id), i64::from(chapter_id), page_num, None).await?;
    save_image(&target_base, &bytes, Some(&mime)).map_err(Error::Io)?;
    step(page_progress(page_num + 1, page_count), false).await?;
}
// rust/core/src/download/manager.rs:593-598
for downloader in downloaders {
    downloader.stop().await; // sequential stop!
}
```

#### After
```rust
// Bounded 4-page JoinSet pipeline in download/provider.rs (pre-loaded Page rows; abort_all() on cancel!):
const MAX_CONCURRENT_PAGES: usize = 4;
let sem = Arc::new(tokio::sync::Semaphore::new(MAX_CONCURRENT_PAGES));
let mut set = tokio::task::JoinSet::new();
for (page_num, page, file_name) in missing_pages {
    let permit = Arc::clone(&sem).acquire_owned().await.map_err(|e| Error::Io(e.to_string()))?;
    let source = Arc::clone(&source);
    let cache_dir = paths.cache_dir.clone();
    set.spawn(async move {
        let _permit = permit;
        let mut page = page;
        let resolved_url = if page.image_url.is_none() {
            Some((page_num, true_image_url(source.as_ref(), &mut page).await?))
        } else { None };
        let (bytes, mime) = cached_image(&cache_dir, &file_name, 0, || async {
            Ok(fetched_image(source.fetch_image(&page, None).await?))
        }).await?;
        let target_base = format!("{cache_dir}/{file_name}");
        tokio::task::spawn_blocking(move || save_image(&target_base, &bytes, Some(&mime)))
            .await.map_err(|e| Error::Io(e.to_string()))?.map_err(Error::Io)?;
        Ok::<_, Error>(resolved_url)
    });
    // Drain completed pages via set.try_join_next() -> update DB image_url + step() + set.abort_all() on cancel!
}
```

#### Benchmark & Verification Harness
Download a 40-page mock chapter with 100 ms per-page latency: assert sequential (~4.0 s) → pipelined (~1.1 s), and assert cancelling mid-chapter aborts in-flight page tasks within <50 ms.

---

### #12. Per-Source `governor` Rate-Limited Concurrency (`MAX_IN_FLIGHT_PER_SOURCE = 3`) in `Updater`
- **Pillar:** Async Pipeline | **Impact:** High (2.5–3.5× faster skewed library updates without HTTP 429 bans!) | **Effort:** Medium | **Status:** `[ADR required]` (`governor` crate + per-host rate policy) | **Related:** `OPTIMIZATIONS.md #5`
- **Locations:** `rust/core/src/update/updater.rs:509-573`

#### Concurrency & Speedup Analysis
`get_or_create_source_channel` spawns strictly **1 worker per `source_id`**. On a real 5,000-manga library where 2,000 manga live on one dominant source (e.g. MangaDex), 49 smaller sources finish in 20 s and then **19 of 20 global permits sit completely idle** while the dominant source crawls through 2,000 manga 1-by-1 (~16.7 min at 500 ms/manga)! Pairing a per-source `governor::RateLimiter` (e.g. 3 req/s, burst 3) with `MAX_IN_FLIGHT_PER_SOURCE = 3` cuts that tail from **~16.7 min → ~5–6 min (2.5–3.5× faster)** while staying politely rate-limited!

#### Before
```rust
// rust/core/src/update/updater.rs:525-531 — strictly 1 manga at a time per source!
while let Some(job) = rx.recv().await {
    let Ok(_permit) = worker_inner.semaphore.acquire().await else { break; };
    process_job(&worker_inner, job).await;
}
```

#### After
```rust
// Inside UpdaterActor (#3) or per-source worker: bounded 3-in-flight + governor GCRA rate limiter!
const MAX_IN_FLIGHT_PER_SOURCE: usize = 3;
let quota = governor::Quota::per_second(std::num::NonZeroU32::new(3).unwrap_or(std::num::NonZeroU32::MIN))
    .allow_burst(std::num::NonZeroU32::new(3).unwrap_or(std::num::NonZeroU32::MIN));
let limiter = Arc::new(governor::RateLimiter::direct(quota));
let source_sem = Arc::new(tokio::sync::Semaphore::new(MAX_IN_FLIGHT_PER_SOURCE));
let mut in_flight = tokio::task::JoinSet::new();
while let Some(job) = rx.recv().await {
    let Ok(src_permit) = Arc::clone(&source_sem).acquire_owned().await else { break };
    let Ok(global_permit) = Arc::clone(&worker_inner.semaphore).acquire_owned().await else { break };
    limiter.until_ready().await;
    let inner = Arc::clone(&worker_inner);
    in_flight.spawn(async move {
        let (_s, _g) = (src_permit, global_permit);
        process_job(&inner, job).await;
    });
}
```

#### Concurrency Verification Harness
Run a mock 60-manga single-source update with 100 ms RTT: verify concurrency reaches 3, throughput stays ≤ configured `governor` quota (0 bursts > 3), and wall time drops from ~6.0 s → ~2.1 s.

---

### #13. Bounded HTTP Fan-Out: KOReader Batch (`buffer_unordered(16)`, 14×), Multi-Tracker `track_chapter` (3–4×) & `KoreaderDebouncer` Actor
- **Pillar:** Actor + Async Pipeline | **Impact:** High (14× faster OPDS KOReader sync; 3–4× faster multi-tracker progress) | **Effort:** Low | **Status:** Drop-in (`async_graphql::futures_util` + `tokio`) | **Related:** `OPTIMIZATIONS.md #22`, `OPTIMIZATIONS_DEEP.md #5`
- **Locations:**
  - `rust/core/src/koreader/service.rs:182-205` (sequential 50-chapter HTTP pull loop!)
  - `rust/core/src/graphql/api_track/koreader_runtime.rs:57-116` & `rust/core/src/rest/chapter_page.rs:105-124` (bypasses 5 s debouncer!)
  - `rust/core/src/graphql/api_track/track_ops.rs:587-629` (`track_chapter` sequential multi-tracker refresh + update!)

#### Diagnosis & Speedup Analysis
1. **KOReader batch pull (`koreader/service.rs:195-203`):** 50 chapters per OPDS page × 100 ms RTT = **5.0 seconds** sequentially → `stream::iter(...).buffer_unordered(16)` cuts it to **~0.35 s (14× faster)**!
2. **Multi-tracker `track_chapter` (`track_ops.rs:599-628`):** 4 bound trackers (MAL + AniList + Kitsu + MangaUpdates) × 2 sequential RTTs (~600 ms each) = **2.4–3.2 s** → fanning out remote `(refresh, conditional update)` concurrently via `JoinSet` then applying DB upserts sequentially cuts latency to **~0.6–0.8 s (3–4× faster)**!
3. **`KoreaderDebouncer` Actor (`koreader_runtime.rs` + `rest/chapter_page.rs:110`):** Today `rest/chapter_page.rs:110` spawns un-debounced `tokio::spawn` tasks on every page turn, bypassing `KoreaderSyncRuntime` completely, and `koreader_runtime.rs:107` holds a `Mutex` across `tokio::spawn` while dropping pending pushes on shutdown. A single-owner debouncer actor (`HashMap<(i64, i32), Instant>` + bounded `JoinSet(4)`) eliminates spawn/abort churn, wires `RestDeps` through the same debouncer, and flushes pending pushes on `FlushAndShutdown`!

#### Before
```rust
// rust/core/src/koreader/service.rs:195-203
for chapter in store::chapters(self.conn, user_id, chapter_ids).await? {
    let Some(chapter_hash) = Self::known_hash(&settings, &chapter) else { continue; };
    let progress = self.fetch_progress(&settings, &chapter_hash).await; // 50x sequential RTT!
    if let Some(result) = resolve(&settings, &progress, &chapter.progress()) { results.insert(chapter.id, result); }
}
// rust/core/src/graphql/api_track/track_ops.rs:599-628
for record in records { // sequential across MAL, AniList, Kitsu, MangaUpdates!
    if tracker.refresh(user_id, &mut track).await.is_err() { continue; }
    ...
    if chapter_number > track.last_chapter_read { let _ = tracker.update(user_id, &mut track, true).await; }
}
```

#### After
```rust
// 1. koreader/service.rs::check_and_pull_progress_batch (uses existing async_graphql::futures_util!):
use async_graphql::futures_util::stream::{self, StreamExt};
let fetched: Vec<(i32, Option<SyncResult>)> = stream::iter(
    chapters.into_iter().filter_map(|ch| Self::known_hash(&settings, &ch).map(|h| (ch, h)))
)
.map(|(chapter, hash)| async move {
    let progress = self.fetch_progress(&settings, &hash).await;
    (chapter.id, resolve(&settings, &progress, &chapter.progress()))
})
.buffer_unordered(16)
.collect()
.await;

// 2. track_ops.rs::track_chapter — fan out remote HTTP across bound trackers via JoinSet, then upsert DB sequentially:
let mut set = tokio::task::JoinSet::new();
for (tracker, mut track) in logged_in_tracks {
    set.spawn(async move {
        if tracker.refresh(user_id, &mut track).await.is_err() { return None; }
        if chapter_number > track.last_chapter_read {
            track.last_chapter_read = chapter_number;
            let _ = tracker.update(user_id, &mut track, true).await;
        }
        Some(track)
    });
}
while let Some(Ok(Some(mut track))) = set.join_next().await {
    let _ = upsert_track_record(conn, user_id, &mut track).await;
}
```

#### Benchmark & Verification Harness
Mock 50 KOReader progress calls (50 ms RTT) → assert total < 250 ms; mock 4 trackers (150 ms RTT each) → assert `track_chapter` < 350 ms; send 20 rapid REST page-turn requests and assert KOReader debouncer collapses them to 1 HTTP push (and flushes on shutdown).

---

### #14. GraphQL WebSocket Structured Lifecycle (`Drop for SessionContext`, `AbortOnDrop` Writer, `operations` Cleanup Guard & Bounded Channel)
- **Pillar:** Safety + Structured Concurrency | **Impact:** High | **Effort:** Low–Medium | **Status:** Drop-in | **Related:** `OPTIMIZATIONS_DEEP.md #10`
- **Locations:** `rust/core/src/graphql/ws.rs:95-125, 175-226, 298-365`

#### Failure Interleaving Traces
1. **Cancellation detaches all subscription/keep-alive/writer tasks (`ws.rs:201-225`):** Neither `SessionContext` nor `writer` implements `Drop`! When `run_ws_session` is cancelled during shutdown, `session.terminate_all()` is skipped and `writer` + every active subscription + `keep_alive` run detached.
2. **False `4409` & memory leak (`ws.rs:309-364`):** Completed operations are never removed from `session.operations`, so validly reusing `id="1"` after `complete` closes the socket with `4409 Subscriber for 1 already exists`.
3. **Half-open writer / unbounded channel:** If `writer` exits on TCP send error, `ws_rx.next().await` stays stuck; `mpsc::unbounded_channel()` lets slow clients OOM the server.

#### Before
```rust
// rust/core/src/graphql/ws.rs:175, 223-225, 363
let (tx, mut rx) = mpsc::unbounded_channel::<OutboundEvent>();
...
session.terminate_all(); // skipped if run_ws_session future is dropped!
...
session.operations.insert(id, handle.abort_handle()); // never removed on stream completion!
```

#### After
```rust
// 1. Implement Drop for SessionContext & AbortOnDrop(JoinHandle<()>) for `writer`.
// 2. Share `ops: Arc<parking_lot::Mutex<HashMap<String, AbortHandle>>>` with an `OpCleanupGuard` inside each
//    spawned operation task so `ops.lock().remove(&op_id)` runs deterministically on finish OR abort!
// 3. Use bounded `mpsc::channel::<OutboundEvent>(256)` and multiplex `ws_rx.next()`, `http_token.cancelled()`,
//    and `writer` exit inside `tokio::select!` — sending Close(1001) on server shutdown!
```

#### Concurrency Verification Harness
Connect via `tokio-tungstenite`, run `id="1"` twice sequentially (assert 0 `4409` closes), drop `run_ws_session` mid-subscription and assert the subscription's `Drop` counter fires immediately.

---

### #15. Dedicated Bounded CPU Pool (`rayon::ThreadPool` / `Semaphore`) for Thumbnail Resizing & Parallel `bcrypt::verify` (6–8×)
- **Pillar:** CPU Parallel | **Impact:** High | **Effort:** Low | **Status:** Drop-in (`Semaphore` + `thread::scope`) / `[ADR required]` (`rayon`) | **Related:** `OPTIMIZATIONS.md #3`, `OPTIMIZATIONS_DEEP.md #4`
- **Locations:**
  - `rust/core/src/rest/media.rs:69-115` (`maybe_resize_thumbnail`)
  - `rust/core/src/user/code.rs:147, 179, 224, 345, 425-449` (`find_unconsumed_code` — sequential `bcrypt::verify` cost-12 loop on Tokio thread!), `rust/core/src/graphql/api_user/user_mutation.rs:222, 495, 498`

#### Concurrency & Speedup Analysis
1. **Thumbnail burst oversubscription (`rest/media.rs:87`):** Scrolling a 5,000-manga library fires 100+ simultaneous `spawn_blocking` image decode/resize/encode tasks into Tokio's 512-thread pool, thrashing 8 CPU cores, spiking RAM by 300–600+ MB, and starving fast `tokio::fs` calls! Gating behind a dedicated `rayon::ThreadPool` (size `min(cores - 1, 4)`) or `Semaphore` + re-checking disk cache after acquiring the permit cuts burst p99 latency **2–4×** and caps peak RAM by **10–25×**.
2. **Parallel `bcrypt::verify` (`user/code.rs:439-447`):** Cost-12 bcrypt takes ~200 ms CPU per code. 16 unconsumed codes take **3.2 seconds on 1 core blocking a Tokio worker**! Collecting `(id, user_id, hash)`, dropping `rows`, and running `candidates.into_par_iter().find_map_any(...)` on the CPU pool cuts worst-case redemption to **~0.4 s (6–8× faster)** with zero Tokio worker blocking!

#### Before
```rust
// rust/core/src/user/code.rs:439-447
while let Some(row) = rows.next().await? {
    let hash = row.get::<String>(2)?;
    if bcrypt::verify(&hash, code) { // ~200ms x N sequentially on Tokio worker!
        return Ok(Some(CodeMatch { id: row.get(0)?, user: row.get(1)? }));
    }
}
```

#### After
```rust
// Collect tiny rows first, drop DB cursor, verify across all cores on CpuPool (#22):
let candidates: Vec<(i64, Option<i64>, String)> = collect_rows(rows).await?;
let code = code.to_owned();
cpu_pool::run(move || {
    candidates.into_par_iter().find_map_any(|(id, user, hash)| {
        bcrypt::verify(&hash, &code).then_some(CodeMatch { id, user })
    })
}).await
```

#### Benchmark & Verification Harness
Seed 16 unconsumed recovery codes where the match is #16: verify sequential (~3.2 s) → parallel (~0.4 s on 8 cores) while a concurrent 5 ms Tokio heartbeat probe sees **< 10 ms max jitter**.

---

## Tier 3 — Multi-Core CPU Data Parallelism (`rayon`) & Secondary Actors (Items #16–#20)

### #16. `LocalSource` Parallel Directory/Archive Scanning (`rayon::par_iter`) + `spawn_blocking` Isolation (4–8× Faster)
- **Pillar:** CPU Parallel | **Impact:** High (for Local Source) | **Effort:** Medium | **Status:** Drop-in (`spawn_blocking` + dedup `search_dirs`) / `[ADR required]` (`rayon`) | **Related:** `OPTIMIZATIONS.md #12`
- **Locations:** `rust/core/src/local/catalogue.rs:11-91`, `rust/core/src/local/source.rs:120-145, 200-259, 535-544`

#### Concurrency & Speedup Analysis (8 Cores, 500–5,000 Local Manga)
`LocalSource` runs synchronous FS/ZIP/EPUB I/O directly on Tokio worker threads (`catalogue.rs:17-91`), calls `search_dirs` twice in `get_search_manga`, and scans 500–5,000 manga folders (opening EPUB/ZIP archives & extracting covers) sequentially on 1 core! Wrapping `LocalSource` trait methods in `spawn_blocking`, computing `dirs` once, and parallelizing per-dir metadata/cover preparation via `dirs.par_iter()` (threshold `>= 16`, preserving exact directory order!) plus `par_iter()` on `to_chapter` (`>= 64` chapters) and `par_sort_by` (`>= 512` chapters) gives **4–8× faster** local browse & refresh!

#### Before
```rust
// rust/core/src/local/source.rs:132-140
for dir in self.search_dirs(query, filters, last_modified_limit) {
    let mut manga = self.to_manga(&dir)?;
    self.load_manga_metadata(&mut manga)?;
}
let mangas: Vec<Manga> = self.search_dirs(query, filters, last_modified_limit)
    .iter().map(|dir| self.to_manga(dir)).collect::<Result<_, _>>()?;
```

#### After
```rust
let dirs = self.search_dirs(query, filters, last_modified_limit);
let load_one = |dir: &PathBuf| -> LocalResult<Manga> {
    let mut manga = self.to_manga(dir)?;
    self.load_manga_metadata(&mut manga)?;
    Ok(manga)
};
let mangas: Vec<Manga> = if dirs.len() >= 16 {
    dirs.par_iter().map(load_one).collect::<LocalResult<Vec<_>>>()?
} else {
    dirs.iter().map(load_one).collect::<LocalResult<Vec<_>>>()?
};
```

#### Benchmark & Verification Harness
Benchmark 500 synthetic local CBZ/EPUB manga folders on 8 cores (expected: 4–8× speedup, exact identical manga ordering); run `cargo test --manifest-path rust/core/Cargo.toml local`.

---

### #17. Parallel SyncYomi 3-Way Merge (`par_iter` ≥ 256 Keys) & Threshold-Gated `normalize_fetched_chapters` (≥ 512 Chapters)
- **Pillar:** CPU Parallel | **Impact:** Medium | **Effort:** Low | **Status:** `[ADR required]` (`rayon`) | **Related:** `OPTIMIZATIONS.md #22`, `OPTIMIZATIONS_DEEP.md #17`
- **Locations:** `rust/core/src/syncyomi/merge.rs:147-189, 213-237`, `rust/core/src/chapter/ops.rs:245-260`

#### Concurrency & Speedup Analysis (8 Cores)
1. **SyncYomi merge (`syncyomi/merge.rs:156-189`):** Every manga key is completely independent (read-only borrows of `local_map`, `remote_map`, category maps) and runs `merge_chapters` + `remap_categories`. Using `keys.par_iter().filter_map(...)` gated at `keys.len() >= 256` preserves **exact deterministic `IndexSet` order** (`IndexedParallelIterator`) and speeds up 5,000-manga / 50,000-chapter merges **4–6×** (~40–80 ms → ~8–15 ms).
2. **Chapter normalization (`chapter/ops.rs:245-260`):** Most manga have 20–150 chapters (<1 ms — **do NOT parallelize**!). For long-running 1,000–5,000-chapter series, gating `chapters.par_iter_mut()` at **`chapters.len() >= 512`** gives **4–6× speedup** with zero regression on small manga.

#### Before
```rust
// rust/core/src/syncyomi/merge.rs:162-164
let keys: IndexSet<String> = local_map.keys().chain(remote_map.keys()).cloned().collect();
keys.iter().filter_map(|key| ...).collect()
// rust/core/src/chapter/ops.rs:245-250
fn normalize_fetched_chapters(manga_title: &str, chapters: &mut [SChapter]) {
    for chapter in chapters { ... }
}
```

#### After
```rust
// 1. SyncYomi order-preserving parallel merge (zero-alloc `(i64, &str)` key):
let keys: Vec<(i64, &str)> = local_map.keys().chain(remote_map.keys()).copied()
    .collect::<IndexSet<_>>().into_iter().collect();
if keys.len() >= 256 {
    keys.par_iter().filter_map(merge_one).collect()
} else {
    keys.iter().filter_map(merge_one).collect()
}
// 2. Threshold-gated chapter normalization:
if chapters.len() >= 512 {
    chapters.par_iter_mut().for_each(|c| normalize_one(manga_title, c));
} else {
    chapters.iter_mut().for_each(|c| normalize_one(manga_title, c));
}
```

#### Benchmark & Verification Harness
Assert `merge_sync_data` parallel output equals sequential output byte-for-byte on 5,000 manga / 50,000 chapters; run `cargo test --manifest-path rust/core/Cargo.toml syncyomi chapter`.

---

### #18. Parallel WebUI MD5 Directory Hashing (`par_iter`) Overlapped With GitHub `fetch_md5` (`tokio::join!`)
- **Pillar:** CPU Parallel + Async Pipeline | **Impact:** Medium (startup) | **Effort:** Low | **Status:** Drop-in (`tokio::join!` + `spawn_blocking`) / `[ADR required]` (`rayon`) | **Related:** `OPTIMIZATIONS.md #21`, `OPTIMIZATIONS_DEEP.md #3`
- **Locations:** `rust/core/src/webui/web_interface.rs:63-72`, `rust/core/src/webui/client.rs:255-267`

#### Concurrency & Speedup Analysis
`is_local_web_ui_valid` hashes 200–400 JS/CSS/font files sequentially on a Tokio thread AND waits until all disk hashing completes before even starting the GitHub HTTPS `fetch_md5` request! Hashing in parallel across cores (`files.par_iter()` preserving sorted order) inside `spawn_blocking` AND overlapping `fetch_md5` via `tokio::join!` cuts local hash time **4–6×** while hiding network RTT completely!

#### Before
```rust
// rust/core/src/webui/client.rs:263-266
let local = local_md5_sum(path)?; // sequential blocking FS + MD5 on Tokio worker!
let expected = self.fetch_md5(flavor, &version).await.unwrap_or_default();
```

#### After
```rust
// web_interface.rs: parallel streaming MD5 preserving sorted filename order:
let digests: Vec<String> = files
    .par_iter()
    .map(|file| md5_file_streaming(file))
    .collect::<Result<Vec<_>, Error>>()?;
// client.rs: overlap local disk hashing with remote HTTP fetch:
let path_owned = path.to_path_buf();
let (local_res, expected_res) = tokio::join!(
    tokio::task::spawn_blocking(move || local_md5_sum(&path_owned)),
    self.fetch_md5(flavor, &version),
);
let local = local_res.map_err(|e| Error::Io(std::io::Error::other(e)))??;
Ok(expected_res.unwrap_or_default() == local)
```

#### Benchmark & Verification Harness
Verify `local_md5_sum` produces identical hex digest to sequential version across `webui/manager_tests.rs`.

---

### #19. `h2migrate` Bounded Producer/Consumer Pipeline & `BackupImporter` Single-Owner Actor
- **Pillar:** Actor + Pipeline | **Impact:** Medium | **Effort:** Low–Medium | **Status:** Drop-in (`tokio` channels) | **Related:** `OPTIMIZATIONS.md #22`, `OPTIMIZATIONS_DEEP.md #6`
- **Locations:** `rust/core/src/h2migrate/import.rs:135-161`, `rust/core/src/backup/import.rs:43-87`, `rust/core/src/graphql/api_jobs/backup_mutation.rs:114-142`

#### Concurrency Analysis
1. **`h2migrate/import.rs:135-161`:** Decouple synchronous `csv::Reader` + UTF-8 sentinel scanning (running on `spawn_blocking`) from the single async SQLite writer via a bounded `tokio::sync::mpsc::channel(8)` of 1,024-row batches + prepared `conn.prepare(&sql)` statement → overlaps disk/CSV CPU with SQLite B-tree writes (**1.5–2.5× faster**, zero Tokio blocking, zero SQLite lock contention).
2. **`BackupImporter` (`backup/import.rs:43-87`, `backup_mutation.rs:114-142`):** Today combines `tokio::sync::Mutex<()>`, `std::sync::RwLock<HashMap<String, BackupRestoreState>>` (unbounded leak + `.ok()` poison swallowing!), a global `broadcast::Sender<()>` waking ALL waiters on every manga tick, and a detached `tokio::spawn` polled for up to 10 s! Replacing with a single-owner `BackupActor` (sequential queue eliminates `Mutex<()>`, `oneshot` `started_tx` eliminates the 10 s poll loop, per-job `watch::Sender<BackupRestoreState>` with 32-entry/1h TTL eviction eliminates the leak, and checks `CancellationToken` between manga items on shutdown!) makes restore concurrency clean and leak-free.

#### Before
```rust
// rust/core/src/backup/import.rs:43-47
pub struct BackupImporter {
    mutex: Mutex<()>,
    states: RwLock<HashMap<String, BackupRestoreState>>,
    notify: broadcast::Sender<()>,
}
```

#### After
```rust
// BackupActor owns the restore queue & bounded history map (0 Mutexes, 0 10s poll, clean shutdown between manga!):
enum BackupCmd {
    StartRestore {
        id: String, user_id: i32, source: BackupSource, flags: BackupFlags, sync_mode: SyncRestoreMode,
        started_tx: oneshot::Sender<BackupRestoreState>,
        done_tx: Option<oneshot::Sender<ValidationResult>>,
    },
    Shutdown { reply: oneshot::Sender<()> },
}
// h2migrate: bounded mpsc::channel::<Result<(Vec<Vec<Value>>, usize), Error>>(8) from spawn_blocking CSV reader
// -> single async SQLite writer holding `let mut stmt = conn.prepare(&sql).await?;`.
```

#### Benchmark & Verification Harness
Run `cargo test --manifest-path rust/core/Cargo.toml h2migrate backup` and test mid-restore `CancellationToken` cancellation verifying clean rollback of the in-flight manga and clean actor exit.

---

### #20. Replace `std::sync::Mutex` Poison-Swallowing With `parking_lot::{Mutex, RwLock}` & Striped `CHAPTER_MUTEXES`
- **Pillar:** Lock-Free / Ergonomics | **Impact:** Medium | **Effort:** Low | **Status:** `[ADR required]` (`parking_lot`) | **Related:** `OPTIMIZATIONS.md #27`
- **Locations:** 52 `std::sync::Mutex` + 15 `std::sync::RwLock` sites across `rust/core/src/`; `rust/core/src/chapter/download_ready.rs:14-26` (`CHAPTER_MUTEXES`)

#### Diagnosis
1. Across `rust/core/src/`, 67 `std::sync` locks scatter `.lock().ok()?` (silently turning panics into `None`!) and `.unwrap_or_else(PoisonError::into_inner)` boilerplate, use heavier OS mutex structs (40 B on Linux / SRWLOCK+poison bool on Windows), and suffer writer starvation on `std::sync::RwLock`. Replacing all remaining non-actor short-held locks with `parking_lot::{Mutex, RwLock}` gives 1-word uncontended user-space locks, fair writer queuing, and zero `PoisonError` noise.
2. `CHAPTER_MUTEXES` (`chapter/download_ready.rs:14-26`) leaks an `Arc<AsyncMutex<()>>` for every chapter ID ever accessed. Replacing with a fixed 64-stripe array `static CHAPTER_LOCKS: LazyLock<[tokio::sync::Mutex<()>; 64]>` indexed by `(chapter_id as usize) & 63` eliminates **both** the outer `StdMutex<HashMap>` AND the unbounded memory leak with O(1) zero-allocation lookup!

#### Before
```rust
// rust/core/src/chapter/download_ready.rs:14-26
static CHAPTER_MUTEXES: OnceLock<StdMutex<HashMap<i32, Arc<AsyncMutex<()>>>>> = OnceLock::new();
```

#### After
```rust
// Zero-allocation, zero-leak, zero-outer-mutex 64-way striped lock:
static CHAPTER_LOCKS: std::sync::LazyLock<[tokio::sync::Mutex<()>; 64]> =
    std::sync::LazyLock::new(|| std::array::from_fn(|_| tokio::sync::Mutex::new(())));

fn chapter_lock(chapter_id: i32) -> &'static tokio::sync::Mutex<()> {
    &CHAPTER_LOCKS[usize::from(chapter_id.unsigned_abs() as u16) & 63]
}
```

#### Benchmark & Verification Harness
Run 100k concurrent `chapter_lock(id)` acquisitions across 50,000 distinct chapter IDs: verify constant ~2.5 KB memory (0 heap allocations) and zero deadlocks.

---

## Tier 4 — Anti-Pattern Guardrails & Crate Ecosystem Blueprint (Items #21–#22)

### #21. Explicit "Where NOT to Parallelize" Anti-Pattern Guardrails
Fearless concurrency is NOT "slap `par_iter()` and `tokio::spawn` everywhere." Verified places in `rust/core/src/` where adding concurrency would **HURT** latency or correctness:
1. **Do NOT parallelize SQLite/Turso writes:** Turso WAL is single-writer. Spawning parallel DB writers (`h2migrate`, `backup/import`, `update/updater`) causes `SQLITE_BUSY` storms and transaction interleaving (#1). Always feed a single `DbWriter` actor or batch into one transaction!
2. **Do NOT parallelize `add_categories_to_update_queue` (`update/updater.rs:294-301`) with `JoinSet`:** It queries local SQLite categories; coalesce into one `WHERE category IN (...)` SQL query instead (`OPTIMIZATIONS.md #5`).
3. **Do NOT use `rayon` below threshold:**
   - `chapter/ops.rs::normalize_fetched_chapters` on typical 20–150 chapter manga (<1 ms sequential; gate at `>= 512`).
   - `local/source.rs` on `< 16` manga dirs or `< 64` chapters.
   - `syncyomi/merge.rs` on `< 256` manga keys.
   - `backup/mod.rs::validate` (fast linear pointer chase; keep single-threaded on `spawn_blocking`).
4. **Never call `rayon::par_iter()` directly inside an `async fn`:** It blocks a Tokio worker thread until the parallel join completes! Always bridge `rayon` work onto a dedicated `CpuPool` via `tokio::sync::oneshot` (#22).
5. **Do NOT use `tokio::sync::Mutex` for pure in-memory data structures:** Only use `tokio::sync::Mutex` when a lock MUST be held across an `.await` (and even then, prefer an actor or `Semaphore`). For everything else, use `ArcSwap`, `DashMap`, or `parking_lot::Mutex`.

---

### #22. `[ADR required]` Concurrency Crate Adoption Plan & Shared `CpuPool` Bridge
```toml
# Recommended vetted, zero-unsafe-in-caller-code concurrency crates for rust/Cargo.toml [workspace.dependencies]:
tokio-util  = { version = "0.7", features = ["rt"] } # TaskTracker + CancellationToken (#4)
rayon       = "1.10"                                  # Dedicated CPU work-stealing pool (#7, #15-#18)
arc-swap    = "1.7"                                   # Wait-free snapshots: Config, Registry, FileStore, WebRoot (#8)
dashmap     = "6.1"                                   # Sharded maps: SessionStore, HostHttp, ASSET_CACHE (#8)
parking_lot = "0.12"                                  # Fast non-poisoning Mutex/RwLock (#8, #9, #20)
governor    = "0.8"                                   # GCRA per-source rate limiter in Updater (#12)
tempfile    = "3.19"                                  # Atomic NamedTempFile + tempdir_in (#5, #9)
```

#### Shared `CpuPool` Bridge Pattern (`rust/core/src/cpu_pool.rs`)
Instead of using `rayon`'s global pool (which oversubscribes alongside Tokio's worker threads!), create ONE bounded `rayon::ThreadPool` (`cores.saturating_sub(1).clamp(2, 8)`) bridged cleanly to async callers via `tokio::sync::oneshot`:
```rust
use std::sync::LazyLock;
use tokio::sync::oneshot;

static CPU_POOL: LazyLock<rayon::ThreadPool> = LazyLock::new(|| {
    let threads = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(4)
        .saturating_sub(1)
        .clamp(2, 8);
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name(|i| format!("suwayomi-cpu-{i}"))
        .build()
        .unwrap_or_else(|_| rayon::ThreadPoolBuilder::new().build().expect("rayon pool"))
});

/// Runs a CPU-bound closure (which may internally use `rayon::par_iter`) on the dedicated
/// CPU pool without ever blocking a Tokio worker thread or starving `tokio::fs`!
pub async fn run<F, R>(work: F) -> Result<R, oneshot::error::RecvError>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let (tx, rx) = oneshot::channel();
    CPU_POOL.spawn(move || {
        let _ = tx.send(work());
    });
    rx.await
}
```
*(Note: Keep `unwrap_used`/`expect_used` = deny clean by handling `rayon::ThreadPoolBuilder::build()` via `Result` returned during `bootstrap::start` instead of `LazyLock::expect`!)*

---

## Unified Fearless-Concurrency Verification & Stress-Test Harness

> [!CAUTION]
> **Standing Safety Rule (`rust/AGENTS.md`):** NEVER run tests or server stress loops against `%LOCALAPPDATA%\Tachidesk`. Always use `tempfile::tempdir()` or `-Dsuwayomi.tachidesk.config.server.rootDir=<scratch>`.

### 1. Deterministic Interleaving & Cancellation Tests (Run in `cargo test`)
Add a `rust/core/tests/concurrency_safety.rs` integration suite covering every Critical & High bug found in this audit:
1. **`db_writer_concurrent_and_cancelled_tx` (#1):** 20 concurrent writers + mid-tx caller abort → 0 `SQLITE_BUSY`, 0 `no such savepoint`, `is_autocommit() == true`.
2. **`downloader_start_stop_enqueue_stress` (#2):** 8-thread stress loop asserting per-source active count `<= 1`, total active sources `<= max_parallel`, 0 downloads after `stop()`, 0 dropped `subscribe_updates()` chapter IDs.
3. **`updater_auto_vs_manual_and_arc_cycle` (#3):** Barrier-paused `list_user_ids` + manual update + `reset()` → manual update survives, 0 post-reset enqueues, `Arc::strong_count == 0` on drop.
4. **`graceful_shutdown_drains_ws_and_flushes` (#4):** Open WS receives `Close(1001)` in <500 ms, KOReader mock receives flushed push, `<db>-wal` == 0 B, temp dir deleted.
5. **`atomic_file_and_pins_stress` (#5):** 16 writer + 8 reader OS threads on `write_atomic`/`save_image`/`pin_store` → 0 `ENOENT`, 0 corrupt JPEGs, 0 lost pins.
6. **`host_client_gen_isolation_and_cancel` (#6):** Kill `gen=1` during `gen=2` RPC → `gen=2` succeeds; cancel `call_with_progress` → `pending.is_empty()` & 0 leaked `.tmp` files.
7. **`wasm_concurrent_set_preference` (#7):** Concurrent `set_preference(0, "a")` + `set_preference(1, "b")` → both present on next `acquire()`.
8. **`singleflight_leader_cancel_reelection` (#10):** Abort leader with 4 waiters on `cached_image` & `HostHttp` → all 4 waiters succeed.
9. **`ws_id_reuse_and_drop_cleanup` (#14):** Reuse `id="1"` after `complete` (0 `4409`), drop session mid-subscription (immediate stream `Drop`).

### 2. Exhaustive State-Machine Model Checking With `loom` (Optional Dev-Dependency)
For the small lock-free/state-machine kernels (`InflightGuard` leader re-election in #10, `Downloader` start/stop transitions in #2, `SessionStore` lazy expiry in #8), add `#[cfg(loom)]` tests under `RUSTFLAGS="--cfg loom" cargo test --release --test loom_models` to exhaustively explore every thread interleaving.

### 3. Mandatory Verification Gates (`rust/AGENTS.md`)
```powershell
cargo fmt --all -- --check --manifest-path rust/core/Cargo.toml
cargo clippy --manifest-path rust/core/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path rust/core/Cargo.toml
cargo build --release --manifest-path rust/app/Cargo.toml
# Git Bash: MSYS_NO_PATHCONV=1 rust-anything app replay . --build "cmd /c record-server-rust.cmd"
```
