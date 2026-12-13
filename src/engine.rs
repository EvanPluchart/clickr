//! Moteur de clic : un thread dédié, endormi tant qu'il n'y a rien à faire.
//!
//! Le cadencement repose sur un timer Windows haute résolution
//! (`CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`) et sur des échéances absolues :
//! l'intervalle ne dérive pas dans le temps et le thread ne consomme
//! quasiment aucun CPU entre deux clics (pas d'attente active).

use crate::config::{Button, ClickKind, Config, MIN_INTERVAL, Position, Repeat};
use std::{
    mem::size_of,
    ptr::null,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
    System::Threading::{
        CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateEventW, CreateWaitableTimerExW,
        GetCurrentThread, INFINITE, ResetEvent, SetEvent, SetThreadPriority, SetWaitableTimer,
        THREAD_PRIORITY_HIGHEST, TIMER_ALL_ACCESS, WaitForMultipleObjects, WaitForSingleObject,
    },
    UI::{
        Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
            MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN,
            MOUSEEVENTF_RIGHTUP, MOUSEINPUT, SendInput,
        },
        WindowsAndMessaging::SetCursorPos,
    },
};

/// Marque posée sur nos clics synthétiques (champ `dwExtraInfo`).
pub const CLICKR_TAG: usize = 0xC11C_C11C;

/// Événements envoyés à l'interface.
#[derive(Debug, Clone)]
pub enum EngineEvent {
    /// Démarrage différé : le premier clic aura lieu dans `delay`.
    Arming(Duration),
    Started,
    Stopped,
    /// Résultat de la sélection d'une position à l'écran.
    Picked(Option<(i32, i32)>),
    /// Résultat de l'enregistrement du raccourci global.
    HotkeyRegistered(bool),
}

/// Handle Win32 partagé entre threads (les events et timers kernel sont thread-safe).
struct Handle(HANDLE);
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

struct Inner {
    running: AtomicBool,
    clicks: AtomicU64,
    settings: Mutex<Config>,
    stop: Handle,
    start_tx: mpsc::Sender<Duration>,
    events: flume::Sender<EngineEvent>,
}

#[derive(Clone)]
pub struct Engine(Arc<Inner>);

impl Engine {
    pub fn new(settings: Config, events: flume::Sender<EngineEvent>) -> Self {
        // Event à réinitialisation manuelle : signalé = « arrête-toi ».
        let stop = Handle(unsafe { CreateEventW(null(), 1, 0, null()) });
        let (start_tx, start_rx) = mpsc::channel();
        let engine = Engine(Arc::new(Inner {
            running: AtomicBool::new(false),
            clicks: AtomicU64::new(0),
            settings: Mutex::new(settings),
            stop,
            start_tx,
            events,
        }));
        let worker = engine.clone();
        thread::Builder::new()
            .name("clickr-engine".into())
            .stack_size(64 * 1024)
            .spawn(move || worker.worker(start_rx))
            .expect("impossible de créer le thread de clic");
        engine
    }

    pub fn events(&self) -> &flume::Sender<EngineEvent> {
        &self.0.events
    }

    pub fn is_running(&self) -> bool {
        self.0.running.load(Ordering::Acquire)
    }

    pub fn clicks(&self) -> u64 {
        self.0.clicks.load(Ordering::Relaxed)
    }

    pub fn set_settings(&self, settings: Config) {
        *self.0.settings.lock().unwrap() = settings;
    }

    /// Démarre les clics après `delay` (annulable à tout moment).
    pub fn start(&self, delay: Duration) {
        if self.0.running.swap(true, Ordering::AcqRel) {
            return;
        }
        unsafe { ResetEvent(self.0.stop.0) };
        self.0.clicks.store(0, Ordering::Relaxed);
        let _ = self.0.start_tx.send(delay);
    }

    pub fn stop(&self) {
        if self.is_running() {
            unsafe { SetEvent(self.0.stop.0) };
        }
    }

    pub fn toggle(&self, delay: Duration) {
        if self.is_running() {
            self.stop();
        } else {
            self.start(delay);
        }
    }

    fn worker(self, start_rx: mpsc::Receiver<Duration>) {
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
        let timer = unsafe {
            let t = CreateWaitableTimerExW(
                null(),
                null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS,
            );
            // Repli pour les très vieux Windows 10 sans timer haute résolution.
            if t.is_null() {
                CreateWaitableTimerExW(null(), null(), 0, TIMER_ALL_ACCESS)
            } else {
                t
            }
        };
        let timer = Handle(timer);
        let mut rng = Rng::seeded();

        // Bloqué ici (0 % CPU) jusqu'à la prochaine demande de démarrage.
        while let Ok(delay) = start_rx.recv() {
            let cfg = self.0.settings.lock().unwrap().clone();
            let mut cancelled = false;
            if !delay.is_zero() {
                let _ = self.0.events.send(EngineEvent::Arming(delay));
                cancelled = self.wait(timer.0, delay);
            }
            if !cancelled {
                let _ = self.0.events.send(EngineEvent::Started);
                self.run(&cfg, timer.0, &mut rng);
            }
            self.0.running.store(false, Ordering::Release);
            let _ = self.0.events.send(EngineEvent::Stopped);
        }
    }

    /// Attend `duration`, ou moins si un arrêt est demandé. Renvoie `true` si arrêté.
    fn wait(&self, timer: HANDLE, duration: Duration) -> bool {
        // Temps relatif en unités de 100 ns (valeur négative = relatif).
        let due: i64 = -((duration.as_nanos() / 100).max(1) as i64);
        unsafe {
            SetWaitableTimer(timer, &due, 0, None, null(), 0);
            let handles = [self.0.stop.0, timer];
            WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) == WAIT_OBJECT_0
        }
    }

    fn stop_requested(&self) -> bool {
        unsafe { WaitForSingleObject(self.0.stop.0, 0) == WAIT_OBJECT_0 }
    }

    fn run(&self, cfg: &Config, timer: HANDLE, rng: &mut Rng) {
        let interval = cfg.interval();
        let jitter = Duration::from_millis(cfg.jitter_ms as u64);
        let limit = (cfg.repeat == Repeat::Count).then(|| cfg.repeat_count.max(1) as u64);
        let pos = (cfg.position == Position::Fixed).then_some((cfg.x, cfg.y));
        let inputs = build_inputs(cfg.button, cfg.kind);
        // Le compteur affiché compte chaque clic réel (un double-clic = 2).
        let clicks_per_action = inputs.len as u64 / 2;

        let mut deadline = Instant::now();
        let mut done = 0u64;
        loop {
            if self.stop_requested() {
                break;
            }
            send_click(&inputs, pos);
            done += 1;
            self.0
                .clicks
                .fetch_add(clicks_per_action, Ordering::Relaxed);
            if limit.is_some_and(|l| done >= l) {
                break;
            }

            // Échéance absolue : pas de dérive cumulée.
            deadline += next_interval(interval, jitter, rng);
            let now = Instant::now();
            if deadline <= now {
                // En retard (PC surchargé) : on se recale au lieu de rafaler.
                if now - deadline > interval {
                    deadline = now;
                }
                continue;
            }
            if self.wait(timer, deadline - now) {
                break;
            }
        }
    }
}

fn next_interval(base: Duration, jitter: Duration, rng: &mut Rng) -> Duration {
    if jitter.is_zero() {
        return base;
    }
    let j = jitter.as_micros() as i64;
    let offset = rng.range(-j, j);
    let micros = (base.as_micros() as i64 + offset).max(MIN_INTERVAL.as_micros() as i64);
    Duration::from_micros(micros as u64)
}

fn mouse_input(flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: CLICKR_TAG,
            },
        },
    }
}

/// Séquence d'entrées pré-calculée : rien n'est alloué pendant les clics.
struct Inputs {
    buf: [INPUT; 4],
    len: u32,
}

fn build_inputs(button: Button, kind: ClickKind) -> Inputs {
    let (down, up) = match button {
        Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
    };
    let (d, u) = (mouse_input(down), mouse_input(up));
    Inputs {
        buf: [d, u, d, u],
        len: if kind == ClickKind::Double { 4 } else { 2 },
    }
}

fn send_click(inputs: &Inputs, pos: Option<(i32, i32)>) {
    unsafe {
        if let Some((x, y)) = pos {
            SetCursorPos(x, y);
        }
        SendInput(inputs.len, inputs.buf.as_ptr(), size_of::<INPUT>() as i32);
    }
}

/// Petit générateur xorshift64* : largement suffisant pour de la variation de timing.
struct Rng(u64);

impl Rng {
    fn seeded() -> Self {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Rng(t | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Entier uniforme dans `[lo, hi]`.
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        let span = (hi - lo + 1) as u64;
        lo + (self.next() % span) as i64
    }
}
