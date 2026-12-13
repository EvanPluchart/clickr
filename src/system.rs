//! Intégration Windows : raccourci global, sélection d'une position à l'écran
//! et correspondance entre noms de touches et codes virtuels.

use crate::engine::{Engine, EngineEvent};
use std::{
    mem::zeroed,
    ptr::null_mut,
    sync::{
        atomic::{AtomicI32, AtomicU8, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey, VK_ESCAPE,
        },
        WindowsAndMessaging::{
            CallNextHookEx, GetMessageW, KillTimer, LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT,
            PM_NOREMOVE, PeekMessageW, PostQuitMessage, PostThreadMessageW, SetTimer,
            SetWindowsHookExW, UnhookWindowsHookEx, WH_MOUSE_LL, WM_APP, WM_HOTKEY, WM_LBUTTONDOWN,
            WM_LBUTTONUP, WM_TIMER, WM_USER,
        },
    },
};

// ───────────────────────────── Raccourci global ─────────────────────────────

const HOTKEY_ID: i32 = 1;
const WM_SET_HOTKEY: u32 = WM_APP + 1;

/// Thread qui possède le raccourci global (via `RegisterHotKey`, sans hook clavier :
/// Windows ne nous réveille que quand la touche est pressée).
pub struct Hotkey {
    thread_id: u32,
}

impl Hotkey {
    pub fn spawn(engine: Engine, vk: u32) -> Self {
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("clickr-hotkey".into())
            .stack_size(64 * 1024)
            .spawn(move || unsafe {
                let mut msg: MSG = zeroed();
                // Force la création de la file de messages avant d'annoncer le thread.
                PeekMessageW(&mut msg, null_mut(), WM_USER, WM_USER, PM_NOREMOVE);
                let _ = tx.send(GetCurrentThreadId());

                let mut registered = register(vk);
                let _ = engine
                    .events()
                    .send(EngineEvent::HotkeyRegistered(registered));

                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                    match msg.message {
                        WM_HOTKEY => engine.toggle(Duration::ZERO),
                        WM_SET_HOTKEY => {
                            if registered {
                                UnregisterHotKey(null_mut(), HOTKEY_ID);
                            }
                            let vk = msg.wParam as u32;
                            registered = vk != 0 && register(vk);
                            if vk != 0 {
                                let _ = engine
                                    .events()
                                    .send(EngineEvent::HotkeyRegistered(registered));
                            }
                        }
                        _ => {}
                    }
                }
            })
            .expect("impossible de créer le thread du raccourci");
        Hotkey {
            thread_id: rx.recv().unwrap_or(0),
        }
    }

    /// Change la touche ; `0` désactive temporairement le raccourci.
    pub fn set(&self, vk: u32) {
        unsafe { PostThreadMessageW(self.thread_id, WM_SET_HOTKEY, vk as WPARAM, 0) };
    }
}

unsafe fn register(vk: u32) -> bool {
    unsafe { RegisterHotKey(null_mut(), HOTKEY_ID, MOD_NOREPEAT, vk) != 0 }
}

// ──────────────────────────── Sélection de position ─────────────────────────

const PICK_WAITING: u8 = 0;
const PICK_PRESSED: u8 = 1;
const PICK_DONE: u8 = 2;

static PICK_STATE: AtomicU8 = AtomicU8::new(PICK_WAITING);
static PICK_X: AtomicI32 = AtomicI32::new(0);
static PICK_Y: AtomicI32 = AtomicI32::new(0);

const PICK_TIMEOUT: Duration = Duration::from_secs(20);

/// Attend le prochain clic gauche n'importe où à l'écran et renvoie sa position.
/// Le clic est « avalé » : il n'atteint pas la fenêtre en dessous (ex. le jeu).
/// Échap ou 20 s d'inactivité annulent.
pub fn pick_position(events: flume::Sender<EngineEvent>) {
    thread::Builder::new()
        .name("clickr-picker".into())
        .stack_size(64 * 1024)
        .spawn(move || unsafe {
            PICK_STATE.store(PICK_WAITING, Ordering::SeqCst);
            let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(pick_hook), null_mut(), 0);
            if hook.is_null() {
                let _ = events.send(EngineEvent::Picked(None));
                return;
            }
            let timer = SetTimer(null_mut(), 0, 30, None);
            let started = Instant::now();
            let mut msg: MSG = zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                if msg.message == WM_TIMER {
                    let esc = (GetAsyncKeyState(VK_ESCAPE as i32) as u16 & 0x8000) != 0;
                    if esc || started.elapsed() > PICK_TIMEOUT {
                        break;
                    }
                }
            }
            KillTimer(null_mut(), timer);
            UnhookWindowsHookEx(hook);

            let result = (PICK_STATE.load(Ordering::SeqCst) == PICK_DONE)
                .then(|| (PICK_X.load(Ordering::SeqCst), PICK_Y.load(Ordering::SeqCst)));
            let _ = events.send(EngineEvent::Picked(result));
        })
        .expect("impossible de créer le thread de sélection");
}

unsafe extern "system" fn pick_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code >= 0 {
            let info = &*(lparam as *const MSLLHOOKSTRUCT);
            let injected = info.flags & LLMHF_INJECTED != 0;
            match wparam as u32 {
                WM_LBUTTONDOWN
                    if !injected && PICK_STATE.load(Ordering::SeqCst) == PICK_WAITING =>
                {
                    PICK_X.store(info.pt.x, Ordering::SeqCst);
                    PICK_Y.store(info.pt.y, Ordering::SeqCst);
                    PICK_STATE.store(PICK_PRESSED, Ordering::SeqCst);
                    return 1;
                }
                WM_LBUTTONUP if PICK_STATE.load(Ordering::SeqCst) == PICK_PRESSED => {
                    PICK_STATE.store(PICK_DONE, Ordering::SeqCst);
                    PostQuitMessage(0);
                    return 1;
                }
                _ => {}
            }
        }
        CallNextHookEx(null_mut(), code, wparam, lparam)
    }
}

// ─────────────────────────────── Noms de touches ────────────────────────────

/// Convertit un nom de touche GPUI (`"f6"`, `"a"`, `"5"`…) en code virtuel Windows.
pub fn vk_from_key(key: &str) -> Option<u32> {
    let k = key.to_ascii_lowercase();
    if let Some(n) = k.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=24).contains(&n).then(|| 0x70 + n - 1);
    }
    let mut chars = k.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_ascii_lowercase() {
            return Some(c.to_ascii_uppercase() as u32);
        }
        if c.is_ascii_digit() {
            return Some(c as u32);
        }
    }
    Some(match k.as_str() {
        "insert" => 0x2D,
        "delete" => 0x2E,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "space" => 0x20,
        _ => return None,
    })
}

/// Nom lisible d'un code virtuel, pour l'affichage.
pub fn vk_name(vk: u32) -> String {
    match vk {
        0x70..=0x87 => format!("F{}", vk - 0x70 + 1),
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(vk).unwrap_or('?').to_string(),
        0x2D => "Inser".into(),
        0x2E => "Suppr".into(),
        0x24 => "Début".into(),
        0x23 => "Fin".into(),
        0x21 => "Pg↑".into(),
        0x22 => "Pg↓".into(),
        0x20 => "Espace".into(),
        _ => format!("0x{vk:02X}"),
    }
}
