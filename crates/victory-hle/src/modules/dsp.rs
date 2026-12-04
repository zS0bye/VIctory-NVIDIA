//! The console's audio DSP (`chad.dll`): streams that convolve blocks of
//! float samples with an impulse response (reverb), or run other block
//! transforms, on a coprocessor.
//!
//! A title connects once with a memory block for the DSP, activates
//! streams, and submits one command per block (gains, an input and an
//! output buffer). Activation hands back a status block whose second word is
//! the ticket of the last completed command and whose fourth is its result;
//! the title checks it one block later and treats a late command as an
//! overrun. Convolution commands run on our own threads and complete there
//! (`VICTORY_DSP_ASYNC`, on unless `0`; `VICTORY_DSP_THREADS`, by default a
//! quarter of the logical processors and 1 to 2), as on the console's DSP
//! beside its CPU; others complete when submitted. Measured 12/03 on GTA6
//! (xperf): convolving inside `XDspSubmitCommand` was about a tenth of the
//! title's audio thread once Opus had moved off it. A stream's blocks run
//! on one thread in order, the output written before `completed` names its
//! ticket; the input is copied at submit, since it may be the output block.
//! (From ReTerryDavis/ReVIctory 04d9ff3.)
//!
//! Mono convolutions of 1024-frame blocks, the only kind the title has been
//! seen to use, are computed here ([`convolve`]): reverb, and the speakers in
//! the world (TVs, phone calls), whose sound goes through the DSP alone.
//! `VICTORY_DSP_CONVOLVE=0` turns that off.
// shortcut: stereo and 512-frame convolutions and the other block transforms
// are not computed; their outputs are zeros.
#![allow(non_snake_case)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};

use super::xasync::E_INVALIDARG;
use super::xgameruntime::{HRESULT, S_OK};
use crate::{HleModule, hle_export};

mod convolve;

/// Whether mono convolutions are computed (`VICTORY_DSP_CONVOLVE=0`: not).
fn convolve_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_DSP_CONVOLVE").is_none_or(|v| v != "0"))
}

/// What the computed convolutions are scaled by: `VICTORY_DSP_GAIN`, else 2.
/// The hardware's own scaling is not known. With the textbook 1/2048 of the
/// inverse FFT, TVs and phone calls sounded quiet next to the rest of the
/// mix; twice that sounded right by ear.
const GAIN: f32 = 2.0;

fn gain() -> f32 {
    static GAIN_SET: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *GAIN_SET.get_or_init(|| {
        std::env::var("VICTORY_DSP_GAIN").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(GAIN)
    })
}

const E_POINTER: HRESULT = 0x8000_4003_u32 as i32;
const E_OUTOFMEMORY: HRESULT = 0x8007_000E_u32 as i32;

const CONVOLUTION: u32 = 1;
/// Option bits that need a stereo stream, and one convolution refuses.
const STEREO_OPTIONS: u32 = 2 | 8;
const NOT_FOR_CONVOLUTION: u32 = 4;

pub struct Dsp {
    max_streams: u32,
    active: Mutex<u32>,
}

/// What activation describes.
#[repr(C, packed)]
pub struct StreamDesc {
    kind: u32,
    options: u32,
    frames: u32,
    channels: u32,
    ir_floats: u32,
    ir: *const f32,
}

/// The status block a stream's owner polls.
#[repr(C)]
pub struct Status {
    submitted: AtomicU32,
    completed: AtomicU32,
    reserved: AtomicU32,
    result: AtomicI32,
}

const _: () = {
    assert!(size_of::<Status>() == 16);
    assert!(align_of::<Status>() == 4);
    assert!(std::mem::offset_of!(Status, submitted) == 0);
    assert!(std::mem::offset_of!(Status, completed) == 4);
    assert!(std::mem::offset_of!(Status, reserved) == 8);
    assert!(std::mem::offset_of!(Status, result) == 12);
};

struct SubmitState {
    last: u32,
}

pub struct Stream {
    dsp: *mut Dsp,
    frames: u32,
    channels: u32,
    /// Serializes submissions so tickets advance monotonically and blocks
    /// reach whoever runs them in ticket order.
    submit: Mutex<SubmitState>,
    /// Set for a stream whose convolution is computed; one block at a time,
    /// each output finished before `status.completed` publishes it.
    convolver: Mutex<Option<convolve::Convolver>>,
    status: Box<Status>,
    /// Its activation number: which of our threads runs its commands.
    id: u32,
    /// Commands run on our threads ([`asynchronous`]: computed convolutions).
    asynchronous: bool,
    /// Commands sent to our threads and not yet completed.
    in_flight: AtomicU32,
    /// Input blocks to reuse (no heap allocation per block).
    spare: Mutex<Vec<Vec<f32>>>,
}

/// Activations so far, for [`Stream::id`].
static ACTIVATIONS: AtomicU32 = AtomicU32::new(0);

/// Commands a title submitted while the stream's one before was still
/// running on our threads (the title sees those as late: an overrun).
static LATE: AtomicU64 = AtomicU64::new(0);

/// `VICTORY_DSP_ASYNC` (on unless `0`): convolution blocks run on our own
/// threads, as on the console's DSP beside its CPU, instead of on the
/// title's mixer thread. The title submits a block and reads its status
/// one block later (21 ms at 1024 frames). Never in unit tests, which drive
/// the synchronous way unless they ask.
fn asynchronous() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = !cfg!(test) && std::env::var("VICTORY_DSP_ASYNC").map_or(true, |v| v.trim() != "0");
        tracing::info!(on, threads = threads(), "audio DSP: convolution on our own threads (VICTORY_DSP_ASYNC)");
        on
    })
}

/// `VICTORY_DSP_THREADS` (1 to 8, never more than the logical processors);
/// by default a quarter of the logical processors, 1 to 2: the threads run
/// above the title's, so a modest CPU keeps cores for it.
fn threads() -> usize {
    let cpus = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::env::var("VICTORY_DSP_THREADS")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .map_or((cpus / 4).clamp(1, 2), |n| n.clamp(1, 8).min(cpus))
}

/// One submitted block, as one of our threads runs it.
struct Job {
    stream: *const Stream,
    /// The input block, copied (`None`: no input).
    input: Option<Vec<f32>>,
    gains: [f32; 2],
    output: *mut f32,
    ticket: u32,
}

// SAFETY: the stream outlives its commands in flight (`XDspDeactivate`
// waits for them); the output block is the title's, untouched by it until
// the command completes, as on the console.
unsafe impl Send for Job {}

/// The DSP threads, made at the first asynchronous stream; a stream's
/// commands go to thread `id % threads`, so they run in order. None made:
/// commands run when submitted.
fn workers() -> &'static [Mutex<Sender<Job>>] {
    static WORKERS: OnceLock<Vec<Mutex<Sender<Job>>>> = OnceLock::new();
    WORKERS.get_or_init(|| {
        (0..threads())
            .filter_map(|i| {
                let (tx, rx) = channel::<Job>();
                let spawned = std::thread::Builder::new().name(format!("victory-dsp-{i}")).spawn(move || {
                    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
                    // SAFETY: our own thread's pseudo handle.
                    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
                    while let Ok(job) = rx.recv() {
                        // SAFETY: see `Job`.
                        let s = unsafe { &*job.stream };
                        complete(s, job.input.as_deref(), job.gains, job.output, job.ticket);
                        if let Some(block) = job.input {
                            s.spare.lock().unwrap_or_else(|e| e.into_inner()).push(block);
                        }
                        s.in_flight.fetch_sub(1, Ordering::Release);
                    }
                });
                match spawned {
                    Ok(_) => Some(Mutex::new(tx)),
                    Err(e) => {
                        tracing::warn!(error = %e, "audio DSP: no DSP thread");
                        None
                    }
                }
            })
            .collect()
    })
}

/// One block of work.
#[repr(C)]
pub struct Command {
    gains: [f32; 2],
    input: *const f32,
    output: *mut f32,
    reserved: u64,
}

pub extern "system" fn XDspConnectWithMaximumStreamLimit(
    base: *mut c_void,
    base_length: u32,
    ir_seconds: u32,
    max_streams: u32,
    max_channels: u32,
    out: *mut *mut Dsp,
) -> HRESULT {
    if base.is_null()
        || !(0x1_0000..=0x1F40_0000).contains(&base_length)
        || ir_seconds > 0x80
        || max_streams > 0x100
        || max_channels > 2
    {
        return E_INVALIDARG;
    }
    if out.is_null() {
        return E_POINTER;
    }
    tracing::info!(
        base_length,
        ir_seconds,
        max_streams,
        max_channels,
        "audio DSP connected"
    );
    let dsp = Box::new(Dsp {
        max_streams,
        active: Mutex::new(0),
    });
    // SAFETY: checked non-null.
    unsafe { out.write(Box::into_raw(dsp)) };
    S_OK
}

pub extern "system" fn XDspDisconnect(dsp: *mut Dsp) -> HRESULT {
    if dsp.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: made by `XDspConnectWithMaximumStreamLimit`; disconnected
    // once, after its streams.
    drop(unsafe { Box::from_raw(dsp) });
    S_OK
}

fn valid(desc: &StreamDesc) -> bool {
    let (kind, options, frames, channels) = (desc.kind, desc.options, desc.frames, desc.channels);
    let shape = if kind == CONVOLUTION {
        (1..=2).contains(&channels)
            && matches!(frames, 0x200 | 0x400)
            && options & NOT_FOR_CONVOLUTION == 0
    } else {
        channels == 1 && matches!(frames, 0x200 | 0x400 | 0x800)
    };
    shape && (options & STEREO_OPTIONS == 0 || channels == 2)
}

pub extern "system" fn XDspActivate(
    dsp: *mut Dsp,
    desc: *const StreamDesc,
    status: *mut *const Status,
    stream: *mut *mut Stream,
) -> HRESULT {
    if status.is_null() || stream.is_null() {
        return E_POINTER;
    }
    if dsp.is_null() || desc.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: checked non-null; the title passes its description.
    let desc = unsafe { &*desc };
    if !valid(desc) {
        return E_INVALIDARG;
    }
    let (kind, options, frames, channels) = (desc.kind, desc.options, desc.frames, desc.channels);
    let (ir, ir_floats) = (desc.ir, desc.ir_floats);
    let convolver = if convolve_on() && kind == CONVOLUTION && channels == 1 && frames == 0x400 && !ir.is_null() {
        // SAFETY: the title's description says the impulse response holds this many floats.
        convolve::Convolver::new(unsafe { std::slice::from_raw_parts(ir, ir_floats as usize) })
    } else {
        None
    };
    let on_our_threads = convolver.is_some() && asynchronous();
    tracing::debug!(
        kind,
        options,
        frames,
        channels,
        ir_floats,
        computed = convolver.is_some(),
        on_our_threads,
        "audio DSP stream activated"
    );
    {
        // SAFETY: a connection from `XDspConnectWithMaximumStreamLimit`.
        let dsp = unsafe { &*dsp };
        let mut active = dsp.active.lock().unwrap_or_else(|e| e.into_inner());
        if *active >= dsp.max_streams {
            return E_OUTOFMEMORY;
        }
        *active += 1;
    }
    let new = Box::new(Stream {
        dsp,
        frames: desc.frames,
        channels: desc.channels,
        submit: Mutex::new(SubmitState { last: 0 }),
        convolver: Mutex::new(convolver),
        status: Box::new(Status {
            submitted: AtomicU32::new(0),
            completed: AtomicU32::new(0),
            reserved: AtomicU32::new(0),
            result: AtomicI32::new(S_OK),
        }),
        id: ACTIVATIONS.fetch_add(1, Ordering::Relaxed),
        asynchronous: on_our_threads,
        in_flight: AtomicU32::new(0),
        spare: Mutex::new(Vec::new()),
    });
    let raw = Box::into_raw(new);
    // SAFETY: checked non-null; `raw` stays heap-allocated until
    // `XDspDeactivate`, and `status` is derived from `raw` after releasing
    // `Box` ownership so concurrent reads never alias a unique borrow.
    unsafe {
        status.write(std::ptr::from_ref(&*(*raw).status));
        stream.write(raw);
    }
    S_OK
}

pub extern "system" fn XDspDeactivate(stream: *mut Stream) -> HRESULT {
    if stream.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: made by `XDspActivate`; deactivated once.
    let in_flight = unsafe { &(*stream).in_flight };
    let since = std::time::Instant::now();
    while in_flight.load(Ordering::Acquire) != 0 {
        if since.elapsed() > std::time::Duration::from_secs(5) {
            tracing::warn!("audio DSP: a stream's commands still running after 5 s; the stream is left in place");
            return S_OK;
        }
        std::thread::yield_now();
    }
    // SAFETY: as above; no command of it runs any more.
    let stream = unsafe { Box::from_raw(stream) };
    // SAFETY: the connection outlives its streams.
    let dsp = unsafe { &*stream.dsp };
    *dsp.active.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
    S_OK
}

/// `XDspCommand`'s scales: frame `i` of the block is multiplied by
/// `begin + i * (end - begin) / frames` (both 1.0: unchanged).
fn ramp(output: &mut [f32], frames: u32, channels: u32, [begin, end]: [f32; 2]) {
    if (begin, end) == (1.0, 1.0) || frames == 0 {
        return;
    }
    let step = (end - begin) / frames as f32;
    let channels = channels.max(1) as usize;
    for (i, frame) in output.chunks_mut(channels).enumerate() {
        let scale = begin + i as f32 * step;
        frame.iter_mut().for_each(|s| *s *= scale);
    }
}

/// The command's block: its output is the convolution where it is
/// computed, silence otherwise. Computed convolutions run on our threads
/// ([`asynchronous`]) and complete there; others complete at once.
pub extern "system" fn XDspSubmitCommand(
    stream: *mut Stream,
    command: *const Command,
    ticket: *mut u32,
) -> HRESULT {
    if stream.is_null() || command.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: a stream from `XDspActivate`, the title's command; a shared
    // borrow avoids aliasing the `Status` block polled on other threads, and
    // our threads may be running the stream's command before this one.
    let (stream, command) = unsafe { (&*stream, &*command) };
    let mut submit = stream.submit.lock().unwrap_or_else(|e| e.into_inner());
    let next = submit.last.wrapping_add(1);
    submit.last = next;
    stream.status.submitted.store(next, Ordering::Release);
    let samples = (stream.frames * stream.channels) as usize;
    // Copied now: it may be the output block, and the title reuses it.
    let input = (!command.output.is_null() && !command.input.is_null()).then(|| {
        // SAFETY: the title's input buffer holds one block of the stream.
        let raw = unsafe { std::slice::from_raw_parts(command.input, samples) };
        let mut block = stream.spare.lock().unwrap_or_else(|e| e.into_inner()).pop().unwrap_or_default();
        block.clear();
        block.extend_from_slice(raw);
        block
    });
    let workers = if stream.asynchronous { workers() } else { &[] };
    if workers.is_empty() {
        complete(stream, input.as_deref(), command.gains, command.output, next);
        if let Some(block) = input {
            stream.spare.lock().unwrap_or_else(|e| e.into_inner()).push(block);
        }
    } else {
        if stream.in_flight.fetch_add(1, Ordering::AcqRel) != 0 {
            let late = LATE.fetch_add(1, Ordering::Relaxed);
            if late < 5 {
                tracing::warn!(
                    ticket = next,
                    "audio DSP: a block submitted while the stream's one before still runs on our threads (the title sees it late)"
                );
            }
        }
        let job = Job { stream, input, gains: command.gains, output: command.output, ticket: next };
        // Sent under the submit lock, so blocks reach the thread in ticket order.
        let sent = workers[stream.id as usize % workers.len()].lock().unwrap_or_else(|e| e.into_inner()).send(job);
        if let Err(std::sync::mpsc::SendError(job)) = sent {
            complete(stream, job.input.as_deref(), job.gains, job.output, job.ticket);
            stream.in_flight.fetch_sub(1, Ordering::Release);
        }
    }
    drop(submit);
    if !ticket.is_null() {
        // SAFETY: optional out parameter.
        unsafe { ticket.write(next) };
    }
    S_OK
}

/// Runs one block of a stream and completes its command: the output is
/// written before `completed` names `ticket`.
fn complete(stream: &Stream, input: Option<&[f32]>, gains: [f32; 2], output: *mut f32, ticket: u32) {
    let samples = (stream.frames * stream.channels) as usize;
    if !output.is_null() {
        let mut convolver = stream.convolver.lock().unwrap_or_else(|e| e.into_inner());
        if let (Some(input), Some(convolver)) = (input, convolver.as_mut()) {
            // SAFETY: the title's output buffer holds one block of the stream,
            // untouched by the title until the command completes.
            let output = unsafe { std::slice::from_raw_parts_mut(output, samples) };
            convolver.process(input, output, gain());
            ramp(output, stream.frames, stream.channels, gains);
        } else {
            // SAFETY: the title's output buffer holds one block of the stream.
            unsafe { std::ptr::write_bytes(output, 0, samples) };
        }
    }
    stream.status.result.store(S_OK, Ordering::Relaxed);
    // Release-pairs with title threads polling `completed` so the output
    // block and `result` are visible before `ticket` is observed.
    stream.status.completed.store(ticket, Ordering::Release);
}

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "dsp",
        dlls: &["chad.dll"],
        exports: vec![
            hle_export!(XDspConnectWithMaximumStreamLimit),
            hle_export!(XDspDisconnect),
            hle_export!(XDspActivate),
            hle_export!(XDspDeactivate),
            hle_export!(XDspSubmitCommand),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn convolution_stream_as_the_title_drives_it() {
        let mut base = vec![0u8; 0x10_0000];
        let mut dsp = std::ptr::null_mut();
        assert_eq!(
            XDspConnectWithMaximumStreamLimit(
                base.as_mut_ptr().cast(),
                0x10_0000,
                24,
                0x80,
                1,
                &mut dsp
            ),
            S_OK
        );
        let ir = vec![0f32; 0x800];
        // Stereo convolution with option 2, as the title asks for.
        let desc = StreamDesc {
            kind: CONVOLUTION,
            options: 2,
            frames: 0x400,
            channels: 2,
            ir_floats: 0x800,
            ir: ir.as_ptr(),
        };
        let (mut status, mut stream) = (std::ptr::null(), std::ptr::null_mut());
        assert_eq!(XDspActivate(dsp, &desc, &mut status, &mut stream), S_OK);
        let mut output = vec![1f32; 0x800];
        let input = vec![0.5f32; 0x800];
        let command = Command {
            gains: [1.0, 1.0],
            input: input.as_ptr(),
            output: output.as_mut_ptr(),
            reserved: 0,
        };
        let mut ticket = 0;
        assert_eq!(XDspSubmitCommand(stream, &command, &mut ticket), S_OK);
        // SAFETY: the stream's status block.
        let (completed, result) = unsafe {
            (
                (*status).completed.load(Ordering::Acquire),
                (*status).result.load(Ordering::Acquire),
            )
        };
        assert_eq!((completed, result), (ticket, S_OK));
        assert!(output.iter().all(|&s| s == 0.0));
        assert_eq!(XDspDeactivate(stream), S_OK);

        // Mono streams refuse stereo options; transforms are mono only.
        let bad = StreamDesc {
            channels: 1,
            ..desc
        };
        assert_eq!(
            XDspActivate(dsp, &bad, &mut status, &mut stream),
            E_INVALIDARG
        );
        let transform = StreamDesc {
            kind: 2,
            options: 0,
            channels: 1,
            ir_floats: 0,
            ir: std::ptr::null(),
            ..desc
        };
        assert_eq!(
            XDspActivate(dsp, &transform, &mut status, &mut stream),
            S_OK
        );
        assert_eq!(XDspDeactivate(stream), S_OK);
        assert_eq!(XDspDisconnect(dsp), S_OK);
    }

    #[test]
    fn a_mono_convolution_is_computed() {
        let mut base = vec![0u8; 0x10_0000];
        let mut dsp = std::ptr::null_mut();
        assert_eq!(XDspConnectWithMaximumStreamLimit(base.as_mut_ptr().cast(), 0x10_0000, 24, 0x80, 1, &mut dsp), S_OK);
        // a response of one sample, 0.5, two samples late
        let ir = convolve::layout(&[0.0, 0.0, 0.5]);
        let desc = StreamDesc {
            kind: CONVOLUTION,
            options: 0,
            frames: 0x400,
            channels: 1,
            ir_floats: ir.len() as u32,
            ir: ir.as_ptr(),
        };
        let (mut status, mut stream) = (std::ptr::null(), std::ptr::null_mut());
        assert_eq!(XDspActivate(dsp, &desc, &mut status, &mut stream), S_OK);
        let input: Vec<f32> = (0..0x400).map(|i| (i % 7) as f32 / 7.0).collect();
        let mut output = vec![0f32; 0x400];
        let command = Command { gains: [1.0, 1.0], input: input.as_ptr(), output: output.as_mut_ptr(), reserved: 0 };
        let mut ticket = 0;
        assert_eq!(XDspSubmitCommand(stream, &command, &mut ticket), S_OK);
        for n in 2..0x400 {
            let want = input[n - 2] * 0.5 * gain();
            assert!((output[n] - want).abs() < 1e-4, "sample {n}: {} vs {want}", output[n]);
        }
        // A scale from 1.0 down to 0.0 across the next block.
        let command = Command { gains: [1.0, 0.0], ..command };
        assert_eq!(XDspSubmitCommand(stream, &command, &mut ticket), S_OK);
        for n in 0..0x400 {
            let earlier = if n < 2 { input[0x400 - 2 + n] } else { input[n - 2] };
            let want = earlier * 0.5 * gain() * (1.0 - n as f32 / 0x400 as f32);
            // The FFT leaves noise of about 1e-4 across the block boundary.
            assert!((output[n] - want).abs() < 1e-3, "sample {n}: {} vs {want}", output[n]);
        }
        assert_eq!(XDspDeactivate(stream), S_OK);
        assert_eq!(XDspDisconnect(dsp), S_OK);
    }

    /// Blocks convolved on our threads come out bit for bit as at once, in
    /// order, each complete when its ticket is, in place as the title's
    /// submix gives them. (From ReTerryDavis/ReVIctory 04d9ff3.)
    #[test]
    fn convolves_on_our_threads_as_at_once() {
        let mut base = vec![0u8; 0x10_0000];
        let mut dsp = std::ptr::null_mut();
        assert_eq!(XDspConnectWithMaximumStreamLimit(base.as_mut_ptr().cast(), 0x10_0000, 24, 8, 1, &mut dsp), S_OK);
        // A long decaying response: several partitions.
        let taps: Vec<f32> = (0..8 * 0x400)
            .map(|i| ((i * 37 % 101) as f32 / 101.0 - 0.5) * (-(i as f32) / 2000.0).exp())
            .collect();
        let ir = convolve::layout(&taps);
        let desc = StreamDesc {
            kind: CONVOLUTION,
            options: 0,
            frames: 0x400,
            channels: 1,
            ir_floats: ir.len() as u32,
            ir: ir.as_ptr(),
        };
        let mut outputs = Vec::new();
        for on_threads in [false, true] {
            let (mut status, mut stream) = (std::ptr::null(), std::ptr::null_mut());
            assert_eq!(XDspActivate(dsp, &desc, &mut status, &mut stream), S_OK);
            // SAFETY: the stream just made, before any command.
            unsafe { (*stream).asynchronous = on_threads };
            // SAFETY: as above.
            assert!(unsafe { &*stream }.convolver.lock().unwrap().is_some(), "not convolved");
            let mut all = Vec::new();
            for b in 0..40usize {
                let mut block: Vec<f32> = (0..0x400)
                    .map(|i| (((i + 13 * b) * 7919 % 211) as f32 / 211.0 - 0.5) * if b % 9 == 4 { 0.0 } else { 1.0 })
                    .collect();
                let command = Command {
                    gains: [(b % 3) as f32 / 2.0, ((b + 1) % 3) as f32 / 2.0],
                    input: block.as_ptr(),
                    output: block.as_mut_ptr(),
                    reserved: 0,
                };
                let mut ticket = 0;
                assert_eq!(XDspSubmitCommand(stream, &command, &mut ticket), S_OK);
                assert_eq!(ticket, b as u32 + 1);
                let since = std::time::Instant::now();
                // SAFETY: the stream's status block.
                while unsafe { &*status }.completed.load(Ordering::Acquire) != ticket {
                    assert!(since.elapsed().as_secs() < 10, "block {b} never completed");
                    std::thread::yield_now();
                }
                all.extend_from_slice(&block);
            }
            assert_eq!(XDspDeactivate(stream), S_OK);
            assert!(all.iter().any(|v| v.abs() > 1e-3), "silent");
            outputs.push(all);
        }
        assert!(
            outputs[0].iter().map(|v| v.to_bits()).eq(outputs[1].iter().map(|v| v.to_bits())),
            "differs on our threads"
        );
        assert_eq!(XDspDisconnect(dsp), S_OK);
    }

    #[test]
    fn concurrent_submit_commands_issue_unique_monotonic_tickets() {
        use std::sync::Barrier;

        const THREADS: usize = 8;
        const ITERS: usize = 4_000;
        const TOTAL: u32 = (THREADS * ITERS) as u32;

        let mut base = vec![0u8; 0x10_0000];
        let mut dsp = std::ptr::null_mut();
        assert_eq!(
            XDspConnectWithMaximumStreamLimit(
                base.as_mut_ptr().cast(),
                0x10_0000,
                24,
                4,
                2,
                &mut dsp
            ),
            S_OK
        );
        let desc = StreamDesc {
            kind: 2,
            options: 0,
            frames: 0x200,
            channels: 1,
            ir_floats: 0,
            ir: std::ptr::null(),
        };
        let (mut status, mut stream) = (std::ptr::null(), std::ptr::null_mut());
        assert_eq!(XDspActivate(dsp, &desc, &mut status, &mut stream), S_OK);

        let stream_addr = stream as usize;
        let start = Barrier::new(THREADS);
        let mut all_tickets = Vec::with_capacity(TOTAL as usize);
        std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(THREADS);
            for _ in 0..THREADS {
                let start = &start;
                handles.push(scope.spawn(move || {
                    let command = Command {
                        gains: [1.0, 1.0],
                        input: std::ptr::null(),
                        output: std::ptr::null_mut(),
                        reserved: 0,
                    };
                    let mut tickets = Vec::with_capacity(ITERS);
                    start.wait();
                    for _ in 0..ITERS {
                        let mut ticket = 0;
                        let hr =
                            XDspSubmitCommand(stream_addr as *mut Stream, &command, &mut ticket);
                        assert_eq!(hr, S_OK);
                        tickets.push(ticket);
                    }
                    tickets
                }));
            }
            for h in handles {
                all_tickets.extend(h.join().unwrap());
            }
        });

        // SAFETY: `status` stays alive until `XDspDeactivate` below.
        let status = unsafe { &*status };
        assert_eq!(status.submitted.load(Ordering::Acquire), TOTAL);
        assert_eq!(status.completed.load(Ordering::Acquire), TOTAL);
        assert_eq!(status.result.load(Ordering::Acquire), S_OK);

        all_tickets.sort_unstable();
        let expected: Vec<u32> = (1..=TOTAL).collect();
        assert_eq!(all_tickets, expected);

        assert_eq!(XDspDeactivate(stream), S_OK);
        assert_eq!(XDspDisconnect(dsp), S_OK);
    }

    #[test]
    fn status_poller_observes_monotonic_completion_and_zeroed_output() {
        use std::sync::Barrier;
        use std::sync::atomic::AtomicUsize;

        const SUBMITTERS: usize = 4;
        const ITERS: usize = 2_000;
        const TOTAL: u32 = (SUBMITTERS * ITERS) as u32;
        const FRAMES: usize = 0x200;

        let mut base = vec![0u8; 0x10_0000];
        let mut dsp = std::ptr::null_mut();
        assert_eq!(
            XDspConnectWithMaximumStreamLimit(
                base.as_mut_ptr().cast(),
                0x10_0000,
                24,
                4,
                2,
                &mut dsp
            ),
            S_OK
        );
        let desc = StreamDesc {
            kind: 2,
            options: 0,
            frames: FRAMES as u32,
            channels: 1,
            ir_floats: 0,
            ir: std::ptr::null(),
        };

        let (mut status, mut stream) = (std::ptr::null(), std::ptr::null_mut());
        assert_eq!(XDspActivate(dsp, &desc, &mut status, &mut stream), S_OK);
        let stream_addr = stream as usize;
        let status_addr = status as usize;
        let start = Barrier::new(SUBMITTERS + 1);
        let finished = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            let start_ref = &start;
            let finished_ref = &finished;
            let poller = scope.spawn(move || {
                // SAFETY: `status` stays alive until `XDspDeactivate` after this scope joins.
                let status = unsafe { &*(status_addr as *const Status) };
                let mut prev = 0u32;
                start_ref.wait();
                loop {
                    let c = status.completed.load(Ordering::Acquire);
                    let r = status.result.load(Ordering::Relaxed);
                    let s = status.submitted.load(Ordering::Acquire);
                    assert!(c >= prev, "completed regressed from {prev} to {c}");
                    assert!(s >= c, "completed {c} exceeded submitted {s}");
                    assert_eq!(r, S_OK);
                    prev = c;
                    if finished_ref.load(Ordering::Acquire) == SUBMITTERS {
                        let c = status.completed.load(Ordering::Acquire);
                        let s = status.submitted.load(Ordering::Acquire);
                        assert!(c >= prev, "completed regressed from {prev} to {c}");
                        assert_eq!(c, TOTAL, "lost completed tickets");
                        assert_eq!(s, TOTAL, "lost submitted tickets");
                        break;
                    }
                    std::hint::spin_loop();
                }
            });
            for _ in 0..SUBMITTERS {
                let start_ref = &start;
                let finished_ref = &finished;
                scope.spawn(move || {
                    let mut output = vec![1.0f32; FRAMES];
                    start_ref.wait();
                    for _ in 0..ITERS {
                        output.fill(1.0);
                        let command = Command {
                            gains: [1.0, 1.0],
                            input: std::ptr::null(),
                            output: output.as_mut_ptr(),
                            reserved: 0,
                        };
                        let mut ticket = 0;
                        assert_eq!(
                            XDspSubmitCommand(stream_addr as *mut Stream, &command, &mut ticket),
                            S_OK
                        );
                        assert!(output.iter().all(|&s| s == 0.0));
                    }
                    finished_ref.fetch_add(1, Ordering::Release);
                });
            }
            poller.join().unwrap();
        });
        assert_eq!(XDspDeactivate(stream), S_OK);

        const BLOCKS: usize = 256;
        let (mut status, mut stream) = (std::ptr::null(), std::ptr::null_mut());
        assert_eq!(XDspActivate(dsp, &desc, &mut status, &mut stream), S_OK);
        let mut buffers: Vec<Vec<f32>> = (0..BLOCKS).map(|_| vec![1.0f32; FRAMES]).collect();
        let ptrs: Vec<usize> = buffers
            .iter_mut()
            .map(|b| b.as_mut_ptr() as usize)
            .collect();
        let stream_addr = stream as usize;
        let status_addr = status as usize;
        let pair_start = Barrier::new(2);
        std::thread::scope(|scope| {
            let pair_start = &pair_start;
            let ptrs = &ptrs;
            let submitter = scope.spawn(move || {
                pair_start.wait();
                for (i, &buf) in ptrs.iter().enumerate() {
                    let command = Command {
                        gains: [1.0, 1.0],
                        input: std::ptr::null(),
                        output: buf as *mut f32,
                        reserved: 0,
                    };
                    let mut ticket = 0;
                    assert_eq!(
                        XDspSubmitCommand(stream_addr as *mut Stream, &command, &mut ticket),
                        S_OK
                    );
                    assert_eq!(ticket, (i + 1) as u32);
                }
            });
            // SAFETY: `status` stays alive until `XDspDeactivate` after this scope joins.
            let status = unsafe { &*(status_addr as *const Status) };
            pair_start.wait();
            let mut checked = 0u32;
            while checked < BLOCKS as u32 {
                let c = status.completed.load(Ordering::Acquire);
                assert!(c >= checked, "completed regressed from {checked} to {c}");
                assert_eq!(status.result.load(Ordering::Relaxed), S_OK);
                while checked < c {
                    let idx = checked as usize;
                    // SAFETY: submitter stopped writing `buffers[idx]` before publishing `c`.
                    let slice =
                        unsafe { std::slice::from_raw_parts(ptrs[idx] as *const f32, FRAMES) };
                    assert!(
                        slice.iter().all(|&s| s == 0.0),
                        "ticket {} output not zeroed when completed reached {c}",
                        idx + 1
                    );
                    checked += 1;
                }
                std::hint::spin_loop();
            }
            submitter.join().unwrap();
        });
        assert_eq!(XDspDeactivate(stream), S_OK);
        assert_eq!(XDspDisconnect(dsp), S_OK);
    }

    #[test]
    fn status_abi_layout_and_ticket_wraparound() {
        assert_eq!(size_of::<Status>(), 16);
        assert_eq!(align_of::<Status>(), 4);
        assert_eq!(std::mem::offset_of!(Status, submitted), 0);
        assert_eq!(std::mem::offset_of!(Status, completed), 4);
        assert_eq!(std::mem::offset_of!(Status, reserved), 8);
        assert_eq!(std::mem::offset_of!(Status, result), 12);

        let mut base = vec![0u8; 0x10_0000];
        let mut dsp = std::ptr::null_mut();
        assert_eq!(
            XDspConnectWithMaximumStreamLimit(
                base.as_mut_ptr().cast(),
                0x10_0000,
                24,
                4,
                2,
                &mut dsp
            ),
            S_OK
        );
        let desc = StreamDesc {
            kind: 2,
            options: 0,
            frames: 0x200,
            channels: 1,
            ir_floats: 0,
            ir: std::ptr::null(),
        };
        let (mut status, mut stream) = (std::ptr::null(), std::ptr::null_mut());
        assert_eq!(XDspActivate(dsp, &desc, &mut status, &mut stream), S_OK);
        // SAFETY: our active stream, no other thread accesses it here.
        unsafe { &*stream }.submit.lock().unwrap().last = u32::MAX - 1;
        let command = Command {
            gains: [1.0, 1.0],
            input: std::ptr::null(),
            output: std::ptr::null_mut(),
            reserved: 0,
        };
        // SAFETY: `status` stays alive until `XDspDeactivate` below.
        let status = unsafe { &*status };
        for expected in [u32::MAX, 0, 1] {
            let mut ticket = 123;
            assert_eq!(XDspSubmitCommand(stream, &command, &mut ticket), S_OK);
            assert_eq!(ticket, expected);
            assert_eq!(status.submitted.load(Ordering::Acquire), expected);
            assert_eq!(status.completed.load(Ordering::Acquire), expected);
            assert_eq!(status.result.load(Ordering::Acquire), S_OK);
        }
        assert_eq!(XDspDeactivate(stream), S_OK);
        assert_eq!(XDspDisconnect(dsp), S_OK);
    }
}

/// Sizes and offsets as the console lays them out.
#[cfg(test)]
mod abi {
    use super::*;

    #[test]
    fn layouts_match_the_console() {
        assert_layout!(StreamDesc, 28, {
            kind: 0, options: 4, frames: 8, channels: 12, ir_floats: 16, ir: 20,
        });
        assert_layout!(Status, 16, { submitted: 0, completed: 4, reserved: 8, result: 12 });
        assert_layout!(Command, 32, { gains: 0, input: 8, output: 16, reserved: 24 });
    }
}
