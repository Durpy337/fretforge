//! Hears the embedded player, and nothing else, on a thread of its own.
//!
//! Windows shares the sound of one process tree on request. The samples go straight to
//! [`Intake`], which describes and drops them. No audio is kept or written.
use std::{
    collections::VecDeque,
    mem::ManuallyDrop,
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, Sender, TryRecvError, channel, sync_channel},
    },
    thread,
    time::Instant,
};

use eframe::egui::Context;
use fretforge::recording::align::{Intake, Moment, Take};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        Media::Audio::{
            AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
            AUDCLNT_STREAMFLAGS_LOOPBACK, AUDIOCLIENT_ACTIVATION_PARAMS,
            AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, ActivateAudioInterfaceAsync,
            IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler,
            IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient,
            PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, WAVEFORMATEX,
        },
        System::{
            Com::{
                BLOB, COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize, IAgileObject,
                IAgileObject_Impl, StructuredStorage::PROPVARIANT,
            },
            Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
            Threading::{CreateEventW, SetEvent, WaitForSingleObject},
            Variant::VT_BLOB,
        },
    },
    core::{HRESULT, Interface, Ref, Result, implement},
};

const RATE: u32 = 44_100;
const CHANNELS: u16 = 2;
/// 100 ns units: a fifth of a second.
const BUFFER: i64 = 2_000_000;
/// Samples below this are silence.
const AUDIBLE: f32 = 0.0005;
/// Reports of the player that decide the delay of its messages.
const DELAYS: usize = 240;

/// One accepted report of the player.
#[derive(Clone, Copy)]
pub(super) struct Report {
    pub received: Instant,
    /// The page's own clock when it asked the player.
    pub browser_us: Option<u64>,
    pub position_ms: u64,
    pub duration_ms: u64,
    /// The video plays at normal speed and can be heard.
    pub playing: bool,
}

pub(super) enum Message {
    Report(Report),
    Finish,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Progress {
    /// Whether Windows shares the sound.
    pub open: bool,
    pub reached: f64,
    /// The video plays beyond a part that was not heard yet.
    pub ahead: bool,
    /// Seconds of the video since something was last heard.
    pub quiet: f64,
}

pub(super) struct Capture {
    messages: Sender<Message>,
    progress: Arc<Mutex<Progress>>,
    result: Receiver<std::result::Result<Take, String>>,
}

impl Capture {
    /// Listens to a process and the ones it started. `duration_ms` identifies the video among
    /// advertisements.
    pub(super) fn start(process: u32, duration_ms: u64, context: Context) -> std::io::Result<Self> {
        let (messages, reports) = channel();
        let (send, result) = sync_channel(1);
        let progress = Arc::new(Mutex::new(Progress::default()));
        let shared = progress.clone();
        thread::Builder::new()
            .name("listen to video".into())
            .spawn(move || {
                let outcome = Apartment::enter()
                    .and_then(|_apartment| listen(process, duration_ms, &reports, &shared));
                let outcome = match outcome {
                    Ok(Some(take)) => Ok(take),
                    // The panel stopped listening.
                    Ok(None) => return,
                    Err(error) => Err(error.message()),
                };
                let _ = send.send(outcome);
                context.request_repaint();
            })?;
        Ok(Self {
            messages,
            progress,
            result,
        })
    }

    pub(super) fn sender(&self) -> Sender<Message> {
        self.messages.clone()
    }

    pub(super) fn progress(&self) -> Progress {
        self.progress
            .lock()
            .map(|progress| *progress)
            .unwrap_or_default()
    }

    pub(super) fn finish(&self) {
        let _ = self.messages.send(Message::Finish);
    }

    /// What was heard, or why listening failed. `None` while it goes on.
    pub(super) fn result(&self) -> Option<std::result::Result<Take, String>> {
        match self.result.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("Listening ended unexpectedly.".into())),
        }
    }
}

struct Apartment;

impl Apartment {
    fn enter() -> Result<Self> {
        // SAFETY: balanced by Drop on the same thread.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: balances the successful CoInitializeEx of this thread.
        unsafe { CoUninitialize() }
    }
}

/// An automatically resetting event that is closed with its last owner.
struct Signal(HANDLE);

// SAFETY: an event handle may be used and closed from any thread.
unsafe impl Send for Signal {}
// SAFETY: as above. Setting and waiting are synchronized by Windows.
unsafe impl Sync for Signal {}

impl Signal {
    fn new() -> Result<Arc<Self>> {
        // SAFETY: creates an unnamed event with default security.
        unsafe { CreateEventW(None, false, false, None) }.map(|handle| Arc::new(Self(handle)))
    }

    fn wait(&self, milliseconds: u32) {
        // SAFETY: the handle is open for as long as self.
        unsafe { WaitForSingleObject(self.0, milliseconds) };
    }
}

impl Drop for Signal {
    fn drop(&mut self) {
        // SAFETY: the last owner closes the handle once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

// Windows calls the handler from another thread, so it has to be agile.
#[implement(IActivateAudioInterfaceCompletionHandler, IAgileObject)]
struct Activated(Arc<Signal>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        // SAFETY: the handler shares ownership of the open event.
        unsafe { SetEvent(self.0.0) }
    }
}

impl IAgileObject_Impl for Activated_Impl {}

/// Asks Windows for the sound of one process tree.
fn open(process: u32) -> Result<IAudioClient> {
    let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: process,
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            },
        },
    };
    let done = Signal::new()?;
    let handler: IActivateAudioInterfaceCompletionHandler = Activated(done.clone()).into();
    // SAFETY: the variant only borrows `params`, which outlives the activation. It is never
    // dropped, because dropping it would free that borrowed memory. The outputs are valid slots.
    unsafe {
        let mut property = ManuallyDrop::new(PROPVARIANT::default());
        let inner = &mut *property.Anonymous.Anonymous;
        inner.vt = VT_BLOB;
        inner.Anonymous.blob = BLOB {
            cbSize: size_of_val(&params) as u32,
            pBlobData: (&raw mut params).cast(),
        };
        let operation = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&*property as *const _),
            &handler,
        )?;
        // Always completes. Leaving earlier would free memory that Windows still reads.
        done.wait(u32::MAX);
        let (mut outcome, mut client) = (HRESULT(0), None);
        operation.GetActivateResult(&mut outcome, &mut client)?;
        outcome.ok()?;
        client
            .ok_or_else(windows::core::Error::empty)?
            .cast::<IAudioClient>()
    }
}

/// Seconds on the clock that times the sound.
fn clock() -> f64 {
    let (mut count, mut second) = (0, 1);
    // SAFETY: both calls only write to the given slots and always succeed since Windows XP.
    unsafe {
        let _ = QueryPerformanceCounter(&mut count);
        let _ = QueryPerformanceFrequency(&mut second);
    }
    count as f64 / second as f64
}

/// Turns reports into moments on the clock of the sound.
struct Reports {
    delays: VecDeque<f64>,
    duration_ms: u64,
}

impl Reports {
    fn moment(&mut self, report: Report, received: f64) -> Moment {
        let mut at = received;
        if let Some(browser) = report.browser_us.map(|us| us as f64 / 1e6) {
            // A busy window reads its messages late. The quickest one shows the real difference.
            self.delays.push_back(received - browser);
            if self.delays.len() > DELAYS {
                self.delays.pop_front();
            }
            at = browser + self.delays.iter().copied().fold(f64::INFINITY, f64::min);
        }
        Moment {
            at,
            position: report.position_ms as f64 / 1000.0,
            // An advertisement reports its own length.
            playing: report.playing && report.duration_ms.abs_diff(self.duration_ms) < 3000,
        }
    }
}

/// Returns `None` once nobody waits for the result.
fn listen(
    process: u32,
    duration_ms: u64,
    messages: &Receiver<Message>,
    progress: &Mutex<Progress>,
) -> Result<Option<Take>> {
    let client = open(process)?;
    let format = WAVEFORMATEX {
        // Floating point, so a player with a low volume keeps its detail.
        wFormatTag: 3,
        nChannels: CHANNELS,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * u32::from(CHANNELS) * 4,
        nBlockAlign: CHANNELS * 4,
        wBitsPerSample: 32,
        cbSize: 0,
    };
    let ready = Signal::new()?;
    // SAFETY: the format is valid for the call, and the event outlives the client's stream.
    let capture: IAudioCaptureClient = unsafe {
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK
                | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
            BUFFER,
            0,
            &format,
            None,
        )?;
        client.SetEventHandle(ready.0)?;
        client.GetService()?
    };
    // SAFETY: the client is initialized.
    unsafe { client.Start()? };
    let mut intake = Intake::new(RATE);
    let mut reports = Reports {
        delays: VecDeque::new(),
        duration_ms,
    };
    let mut heard_at = 0.0;
    let take = loop {
        ready.wait(50);
        if packets(&capture, &mut intake)? {
            heard_at = intake.reached();
        }
        let now = clock();
        let mut finish = false;
        loop {
            match messages.try_recv() {
                Ok(Message::Report(report)) => {
                    let received = now - report.received.elapsed().as_secs_f64();
                    intake.report(reports.moment(report, received));
                }
                Ok(Message::Finish) => finish = true,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    // SAFETY: the client is started.
                    let _ = unsafe { client.Stop() };
                    return Ok(None);
                }
            }
        }
        if finish {
            break intake.finish();
        }
        intake.advance(now);
        if let Ok(mut progress) = progress.lock() {
            *progress = Progress {
                open: true,
                reached: intake.reached(),
                ahead: intake.ahead(),
                quiet: intake.reached() - heard_at,
            };
        }
    };
    // SAFETY: the client is started.
    let _ = unsafe { client.Stop() };
    Ok(Some(take))
}

/// Passes on the waiting packets. Returns whether one of them could be heard.
fn packets(capture: &IAudioCaptureClient, intake: &mut Intake) -> Result<bool> {
    let mut audible = false;
    // SAFETY: Windows owns each buffer between GetBuffer and ReleaseBuffer. It holds `frames`
    // frames of the requested format and is only read in between.
    unsafe {
        while capture.GetNextPacketSize()? > 0 {
            let (mut data, mut frames, mut flags, mut at) = (std::ptr::null_mut(), 0, 0, 0);
            capture.GetBuffer(&mut data, &mut frames, &mut flags, None, Some(&mut at))?;
            let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
            // 100 ns units.
            let at = at as f64 / 1e7;
            if silent {
                intake.sound(at, std::iter::repeat_n(0.0, frames as usize));
            } else {
                let count = frames as usize * usize::from(CHANNELS);
                let samples = std::slice::from_raw_parts(data.cast::<f32>(), count);
                audible |= samples.iter().any(|sample| sample.abs() > AUDIBLE);
                let mono = samples.chunks_exact(usize::from(CHANNELS));
                intake.sound(at, mono.map(|frame| (frame[0] + frame[1]) / 2.0));
            }
            capture.ReleaseBuffer(frames)?;
        }
    }
    Ok(audible)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_messages_and_advertisements_are_recognized() {
        let mut reports = Reports {
            delays: VecDeque::new(),
            duration_ms: 200_000,
        };
        let mut moment = |browser_ms: u64, late_ms: u64, duration_ms| {
            let report = Report {
                received: Instant::now(),
                browser_us: Some(browser_ms * 1000),
                position_ms: browser_ms,
                duration_ms,
                playing: true,
            };
            // The page's clock is 5 s behind.
            reports.moment(report, 5.0 + (browser_ms + late_ms) as f64 / 1000.0)
        };
        let first = moment(0, 2, 200_010);
        let late = moment(250, 400, 200_010);
        assert!(first.playing && late.playing);
        assert!((late.at - first.at - 0.25).abs() < 1e-6);
        assert!(!moment(500, 2, 15_000).playing);
    }
}
