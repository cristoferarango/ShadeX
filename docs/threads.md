# The threads of each part of the translation

Every part of the layer translates something the console does into something
the PC does, and each part has threads of its own to keep that off the title's
frame. A thread is a risk the layer takes on purpose: the frame is spread over
it, so a thread that ends ends a wait on the other side too. This page is the
inventory — what each thread owns, who waits on it, and what the layer does if
it cannot do its work — and the rule that came out of it.

## The rule: a thread that fails must not strand a wait

Nothing on a worker thread may panic its way out of the thread. A panic on the
top of a thread ends it, and every other thread waiting on what it was going to
finish waits for ever: the title keeps its last frame, or stops inside a load,
with no crash dialog and nothing to report. That is the failure mode this
workspace treats as its worst, because it looks like the title's own bug.

Work that runs on a thread someone waits on is run inside
`shadex_core::threads::guarded`:

```rust
shadex_core::threads::guarded("the thread that lands flights", || {
    host.relay_land(items, &mut fetch);
});
```

`guarded` catches the panic, says it once per site (then every 64th time, so a
thread that panics in a loop cannot flood the log), counts it under the site's
name (`threads::panics_at`), and returns `None`. The caller then settles what
the panic left — a line let go, a request finished as failed, a block completed
with `E_FAIL` — and goes on to the next unit of work. `threads::caught` is the
same thing for a caller that only needs to know.

A count that a frame waits on is a value type with `Drop`, not a statement
after the call: `shadow::Left` falls when the job is dropped, so a job that
panics is still counted as done and the frame that spread the work comes back.

## Loader and start-up

| Thread | Owns | Waited on by |
| --- | --- | --- |
| `title-main` | The title's entry point, on the stack size it asks for (`shadex-loader/src/windows.rs`). | The process. |

## Console API translation (`shadex-hle`)

| Thread | Owns | If it fails |
| --- | --- | --- |
| `dstorage {i}` | DirectStorage requests: decompression, staging, status and completion. | Finished as failed: `execute` is guarded, so the title's read returns an error instead of never completing. |
| `dstorage store` | Reading the store's files at start-up. | The store reports not ready; nothing waits on the thread. |
| `xasync: worker`, `xasync: serialized port` | The title's tasks in a queue of its own. | The task is said and dropped; the port keeps running the tasks behind it. |
| `xasync: asynchronous work` | One piece of the title's async work per thread. | The block completes with `E_FAIL`, so `XAsyncGetStatus(wait=true)` returns instead of waiting for ever. |
| `xasync: delayed callback`, `xasync: terminated callback`, `xasync: cancel pending` | One callback or one batch of them, on a thread that ends with it. | The callback is said and let go; the thread is spent anyway. |
| `shadex XMA decoder` | Decoding XMA voices into the mixer (`modules/audio.rs`). | Guarded per pump; every voice would fall silent if the thread ended. |
| `shadex timing probe` | Measuring `Sleep(1)`'s granularity for audio timing. | Nothing waits; the last measurement stands. |
| `shadex cpu sampler` | Per-thread CPU time for the panel. | Nothing waits. |
| `shadex-haptics` | The pad's vibration player. | Nothing waits; the pads stay still. |
| `PlayStation pad reader` | Reading DualSense reports on a handle of its own. | The pad is marked disconnected. |
| `shadex-raw-mouse` | A message-only window with `RIDEV_INPUTSINK`, feeding deltas to the camera (`rawmouse.rs`). | The camera falls back to the title's own pump. |
| `shadex: title suspend routines` (+ its deadline thread) | Running the title's suspend routines away from its window thread. | The deadline thread says it did not finish in time. |

## Graphics translation (`shadex-gpu`)

| Thread | Owns | If it fails |
| --- | --- | --- |
| `shadex-relay` | Landing the submissions sent ahead: card copies back, declared ranges, signals (`host.rs`). | The line is let go (`landing_left`): every settle that waited is woken, and the next flight lands. |
| `shadex-land` | Resetting the host lists of landed flights for reuse. | Guarded per landing; the lists it could not reset stay for the run, the next landings go on. |
| `shadex-late-wait` | Looking at what queues hold once something landed away from a queue's own calls. | Guarded per pass; the next poke looks again. |
| `shadex-value-wait` | Reading the memory value a queue stands at, and looking at the queues once it is stored (`queue.rs`). | Guarded per pass; a queue standing at a value would otherwise never be looked at again. |
| `shadex-reaper` | Releasing what waited for submissions, below normal priority. | Guarded per batch; its bounded channel would fill and block a landing if the thread ended. |
| `shadex-wide-{i}` | Kept threads for a submission's refreshes and the compares of declared ranges (`shadow::wide`). | `guarded` per job, and `Left` counts the job as done however it ends, so the frame that spread the work never waits for a count that cannot fall. |
| `shadex-pipelines-{i}` | Making the title's pipelines: shader translation, DXIL, pipeline state (`pipeline/make.rs`). | Guarded per pipeline; a worker lost per bad pipeline would end with the queue made on the title's own thread. |
| `shadex-watchdog-feed` | Feeding the title's own watchdog while pipelines are made. | Guarded per pass; a dead feeder ends with the title closing itself 30 s later. |
| `shadex-pipeline-blobs` | Reading and writing pipeline blobs on disk. | Best effort; a pipeline is compiled again. |
| `shadex-textures-{i}` | Xbox→PC texture translation: detiling and reading the bytes a submit would otherwise read in line (`texevents.rs`). | Guarded per texture; a texture sent to a worker that is gone is read on the submitting thread instead. |
| `shadex-mips-textures` | Making host textures ahead of the drain that records their upload (`mips.rs`), on a bounded channel. | A full or stopped channel leaves the making to the drain. |
| `shadex-frame-pacer` | Presenting generated frames at their step (`dlssfg.rs`). | Frame generation gives up for the run; the title's own frames are presented. |
| `shadex-card-clock-{queue}`, `-held` | The card's idle and held time per queue, for the frame-rate line. | The times stay 0. |
| `shadex-pipelines-listed`, `shadex-pipelines-progress`, `shadex-known-shaders` | Warm-up and reporting of what is queued, loaded and made. | Reporting only; nothing waits on them. |
| `shadex-stall` | Watching a frame that lasts too long and writing what its thread waits on. | The stall report is lost; the frame is not held by it. |

## Title-specific work (`shadex-game`, `apps/shadex`)

| Thread | Owns | If it fails |
| --- | --- | --- |
| `shadex-lod` | Holding the object detail distance while the title's own start-up would reset it. | Guarded per hold; the setting would stop being held otherwise. |
| Diagnostics: `shadex-caption`, `shadex-perf-panel`, `shadex-stall`, `shadex-memory-map`, `pass recorder`, `shadex-window`, `shadex-show-export`, `shadex-import-dialog`, `shadex-watchdog-off` | Overlay text, the panel, stall notes, the memory map, the pass recorder's files, the window a headless run draws into, Explorer and the file dialog, the quiet watchdog. | Nothing of the title's waits on any of them; each says so and stops. |

## What to do with a new thread

1. Ask what waits on it. If the answer is a title thread, a frame or a settle,
   the work goes inside `guarded` and the caller settles what a panic left.
2. Give it a name (`shadex-…`): a stall report and a crash dump both name
   threads, and an unnamed one costs the person reading them the case.
3. Prefer a bounded channel and a picked-up queue to a thread per unit of work.
4. If a counter says how much is left to do, make it fall in `Drop`.
