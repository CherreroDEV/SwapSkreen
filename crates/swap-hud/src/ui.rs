//! Hilo propio de la interfaz: un menú o un diálogo abiertos no detienen el motor.
use crate::model::{Action, HudState, PhaseView, Recent};
use crate::paint::Painter;
use crate::place::{Placement, snap};
use crate::scene::{self, Scene};
use crate::tray::{self, Tray, WM_TRAY};
use std::cell::RefCell;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::Instant;
use swap_win32::monitor::{self, Rect};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Result, w};

const WM_VIEW: u32 = WM_APP + 21;
const WM_PICK: u32 = WM_APP + 22;
const WM_BROWSE: u32 = WM_APP + 23;
const TICK: usize = 1;

#[derive(Clone, Debug, PartialEq)]
pub enum UiEvent {
    Action(Action),
    /// El HUD se ha soltado en otro sitio (0 a 1 dentro del espacio libre de ese monitor).
    Moved { monitor: String, x: f32, y: f32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub hud: HudState,
    pub placement: Placement,
    /// Porcentaje.
    pub opacity: u8,
}

#[derive(Default)]
struct Inbox {
    view: Option<View>,
    pick: Option<(Vec<Recent>, Rect)>,
}

pub struct Ui {
    hwnd: isize,
    inbox: Arc<Mutex<Inbox>>,
    last: Option<View>,
    thread: Option<JoinHandle<()>>,
}

impl Ui {
    /// `epoch`: instante del motor y su equivalente, para calcular los cronómetros.
    pub fn start(epoch: (u64, Instant), emit: impl Fn(UiEvent) + Send + 'static) -> std::result::Result<Ui, String> {
        let inbox = Arc::new(Mutex::new(Inbox::default()));
        let (tx, rx) = mpsc::channel();
        let shared = inbox.clone();
        let thread = std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            match State::new(epoch, shared, Box::new(emit)) {
                Ok(s) => {
                    let _ = tx.send(Ok(s.hud.hwnd.0 as isize));
                    STATE.set(Some(s));
                    pump();
                    // Retira el icono de la bandeja.
                    STATE.set(None);
                }
                Err(e) => {
                    let _ = tx.send(Err(e.message()));
                }
            }
        });
        let hwnd = rx.recv().map_err(|e| e.to_string())??;
        Ok(Ui { hwnd, inbox, last: None, thread: Some(thread) })
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd
    }

    pub fn update(&mut self, view: View) {
        if self.last.as_ref() != Some(&view) {
            self.last = Some(view.clone());
            self.inbox.lock().unwrap().view = Some(view);
            self.post(WM_VIEW);
        }
    }

    pub fn open_picker(&self, recent: Vec<Recent>, area: Rect) {
        self.inbox.lock().unwrap().pick = Some((recent, area));
        self.post(WM_PICK);
    }

    fn post(&self, msg: u32) {
        unsafe {
            let _ = PostMessageW(Some(HWND(self.hwnd as _)), msg, WPARAM(0), LPARAM(0));
        }
    }
}

impl Drop for Ui {
    fn drop(&mut self) {
        self.post(WM_CLOSE);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Panel {
    hwnd: HWND,
    scene: Scene,
    scale: f32,
    at: (i32, i32),
    visible: bool,
}

struct Press {
    cursor: POINT,
    origin: (i32, i32),
    hit: Option<usize>,
    dragging: bool,
}

struct State {
    hud: Panel,
    picker: Panel,
    recent: Vec<Recent>,
    hover: Option<usize>,
    view: View,
    press: Option<Press>,
    painter: Painter,
    tray: Tray,
    tick: Option<u32>,
    epoch: (u64, Instant),
    inbox: Arc<Mutex<Inbox>>,
    emit: Box<dyn Fn(UiEvent)>,
    taskbar_created: u32,
    animate: bool,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// `None` si Windows nos llama mientras ya estábamos trabajando.
fn with<T>(f: impl FnOnce(&mut State) -> T) -> Option<T> {
    STATE.with(|s| s.try_borrow_mut().ok()?.as_mut().map(f))
}

fn pump() {
    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn scale_of(area: &Rect) -> f32 {
    let (mut x, mut y) = (96, 96);
    unsafe {
        let r = RECT { left: area.left, top: area.top, right: area.right, bottom: area.bottom };
        let _ = GetDpiForMonitor(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &mut x, &mut y);
    }
    x as f32 / 96.0
}

/// Preferencia de Windows: Accesibilidad → Efectos visuales → Efectos de animación.
fn animations_on() -> bool {
    let mut on = BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), Default::default());
    }
    on.as_bool()
}

fn cursor() -> POINT {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    p
}

impl Panel {
    fn new(ex: WINDOW_EX_STYLE, title: windows::core::PCWSTR) -> Result<Panel> {
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | ex,
                w!("SwapSkreenHud"), title, WS_POPUP, 0, 0, 1, 1, None, None, Some(instance), None,
            )?;
            Ok(Panel { hwnd, scene: Scene::default(), scale: 1.0, at: (0, 0), visible: false })
        }
    }

    fn size(&self) -> (i32, i32) {
        ((self.scene.w * self.scale).ceil() as i32, (self.scene.h * self.scale).ceil() as i32)
    }

    fn show(&mut self, painter: &mut Painter, opacity: u8) -> Result<()> {
        let canvas = painter.draw(&self.scene, self.scale)?;
        unsafe {
            UpdateLayeredWindow(
                self.hwnd, None, Some(&POINT { x: self.at.0, y: self.at.1 }), Some(&SIZE { cx: canvas.w, cy: canvas.h }),
                Some(canvas.dc), Some(&POINT::default()), COLORREF(0),
                Some(&BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    SourceConstantAlpha: (opacity as u32 * 255 / 100) as u8,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                    ..Default::default()
                }),
                ULW_ALPHA,
            )?;
            if !self.visible {
                self.visible = true;
                let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
                SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags)?;
            }
        }
        Ok(())
    }

    fn hide(&mut self) {
        if std::mem::take(&mut self.visible) {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }

    fn hit(&self, lp: LPARAM) -> Option<usize> {
        let (x, y) = (lp.0 as i16 as f32, (lp.0 >> 16) as i16 as f32);
        self.scene.hit(x / self.scale, y / self.scale)
    }
}

impl State {
    fn new(epoch: (u64, Instant), inbox: Arc<Mutex<Inbox>>, emit: Box<dyn Fn(UiEvent)>) -> Result<State> {
        unsafe {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: GetModuleHandleW(None)?.into(),
                lpszClassName: w!("SwapSkreenHud"),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..Default::default()
            });
        }
        let hud = Panel::new(WS_EX_NOACTIVATE, w!("SwapSkreen HUD"))?;
        let picker = Panel::new(WINDOW_EX_STYLE(0), w!("SwapSkreen: elegir juego"))?;
        let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        unsafe {
            // Como administrador, Windows filtraría el aviso del Explorador.
            let _ = ChangeWindowMessageFilterEx(hud.hwnd, taskbar_created, MSGFLT_ALLOW, None);
        }
        Ok(State {
            tray: Tray::new(hud.hwnd),
            hud,
            picker,
            recent: Vec::new(),
            hover: None,
            view: View { hud: HudState::default(), placement: Placement::Hidden, opacity: 95 },
            press: None,
            painter: Painter::new()?,
            tick: None,
            epoch,
            inbox,
            emit,
            taskbar_created,
            animate: animations_on(),
        })
    }

    fn now(&self) -> u64 {
        self.epoch.0 + self.epoch.1.elapsed().as_millis() as u64
    }

    fn apply(&mut self) {
        let Some(view) = self.inbox.lock().unwrap().view.take() else { return };
        self.view = view;
        self.tray.update(&self.view.hud, &mut self.painter);
        let passive = matches!(self.view.placement, Placement::Passive { .. });
        unsafe {
            let ex = GetWindowLongPtrW(self.hud.hwnd, GWL_EXSTYLE);
            let bit = WS_EX_TRANSPARENT.0 as isize;
            let want = if passive { ex | bit } else { ex & !bit };
            if want != ex {
                SetWindowLongPtrW(self.hud.hwnd, GWL_EXSTYLE, want);
            }
        }
        self.redraw();
    }

    fn redraw(&mut self) {
        let area = match &self.view.placement {
            Placement::Hidden => None,
            Placement::Floating { area, .. } | Placement::Alert { area } | Placement::Passive { area, .. } => Some(*area),
        };
        let Some(area) = area else {
            self.press = None;
            self.hud.hide();
            return self.set_tick(None);
        };
        let now = self.now();
        self.hud.scene = scene::hud(&self.view.hud, now, self.animate);
        self.hud.scale = scale_of(&area);
        let (w, h) = self.hud.size();
        // Mientras se arrastra manda el ratón.
        if !self.press.as_ref().is_some_and(|p| p.dragging) {
            self.hud.at = self.view.placement.origin(w, h).expect("visible");
        }
        let solid = self.view.hud.phase != PhaseView::None;
        if let Err(e) = self.hud.show(&mut self.painter, if solid { 100 } else { self.view.opacity }) {
            eprintln!("no se pudo dibujar el HUD: {}", e.message());
        }
        self.set_tick(self.view.hud.refresh_ms(self.animate));
    }

    fn set_tick(&mut self, every: Option<u32>) {
        if every == self.tick {
            return;
        }
        self.tick = every;
        unsafe {
            match every {
                Some(ms) => _ = SetTimer(Some(self.hud.hwnd), TICK, ms, None),
                None => _ = KillTimer(Some(self.hud.hwnd), TICK),
            }
        }
    }

    fn open_picker(&mut self) -> Option<HWND> {
        let (recent, area) = self.inbox.lock().unwrap().pick.take()?;
        self.recent = recent;
        self.hover = Some(0);
        self.picker.scale = scale_of(&area);
        self.picker.scene = scene::picker(&self.recent, self.hover);
        let (w, h) = self.picker.size();
        self.picker.at = (area.left + (area.width() - w) / 2, area.top + (area.height() - h) / 2);
        self.draw_picker();
        Some(self.picker.hwnd)
    }

    fn draw_picker(&mut self) {
        self.picker.scene = scene::picker(&self.recent, self.hover);
        if let Err(e) = self.picker.show(&mut self.painter, 100) {
            eprintln!("no se pudo dibujar el selector: {}", e.message());
        }
    }

    fn picker_action(&mut self, index: usize) {
        let Some((_, action)) = self.picker.scene.hits.get(index).cloned() else { return };
        match action {
            Action::Browse => unsafe {
                let _ = PostMessageW(Some(self.picker.hwnd), WM_BROWSE, WPARAM(0), LPARAM(0));
            },
            Action::CloseLauncher => self.picker.hide(),
            a => {
                self.picker.hide();
                (self.emit)(UiEvent::Action(a));
            }
        }
    }

    fn picker_key(&mut self, vk: u16) {
        let n = self.picker.scene.hits.len();
        let at = self.hover.unwrap_or(0);
        match VIRTUAL_KEY(vk) {
            VK_ESCAPE => return self.picker.hide(),
            VK_RETURN | VK_SPACE => return self.picker_action(at),
            VK_DOWN | VK_RIGHT | VK_TAB => self.hover = Some((at + 1) % n),
            VK_UP | VK_LEFT => self.hover = Some((at + n - 1) % n),
            _ => return,
        }
        self.draw_picker();
    }

    fn down(&mut self, on_hud: bool, lp: LPARAM) {
        let panel = if on_hud { &self.hud } else { &self.picker };
        self.press = Some(Press { cursor: cursor(), origin: panel.at, hit: panel.hit(lp), dragging: false });
        unsafe { SetCapture(panel.hwnd) };
    }

    fn moved(&mut self, on_hud: bool, lp: LPARAM) {
        if !on_hud {
            let hover = self.picker.hit(lp);
            if hover.is_some() && hover != self.hover {
                self.hover = hover;
                self.draw_picker();
            }
            return;
        }
        let floating = matches!(self.view.placement, Placement::Floating { .. });
        let Some(p) = self.press.as_mut().filter(|_| floating) else { return };
        let now = cursor();
        let (dx, dy) = (now.x - p.cursor.x, now.y - p.cursor.y);
        if !p.dragging && dx.abs().max(dy.abs()) < 6 {
            return;
        }
        p.dragging = true;
        self.hud.at = (p.origin.0 + dx, p.origin.1 + dy);
        unsafe {
            let _ = SetWindowPos(
                self.hud.hwnd, None, self.hud.at.0, self.hud.at.1, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    fn up(&mut self, on_hud: bool, lp: LPARAM) {
        let Some(p) = self.press.take() else { return };
        unsafe {
            let _ = ReleaseCapture();
        }
        if !on_hud {
            if let Some(i) = self.picker.hit(lp).filter(|i| Some(*i) == p.hit) {
                self.picker_action(i);
            }
            return;
        }
        if p.dragging {
            if let Placement::Floating { area, x, y } = &mut self.view.placement {
                // Se queda en el monitor donde está el puntero, sea cual sea.
                let at = cursor();
                let all = monitor::enumerate().unwrap_or_default();
                if let Some(m) = all.iter().find(|m| m.rect.contains(at.x, at.y)) {
                    // Con otra escala cambia de tamaño: se conserva el punto por el que se sujetaba.
                    let (w, h) = self.hud.size();
                    let k = scale_of(&m.work) / self.hud.scale;
                    let hold = |cursor: i32, edge: i32| cursor - ((cursor - edge) as f32 * k) as i32;
                    let (left, top) = (hold(at.x, self.hud.at.0), hold(at.y, self.hud.at.1));
                    let size = |n: i32| (n as f32 * k).ceil() as i32;
                    *area = m.work;
                    (*x, *y) = snap(left, top, size(w), size(h), area);
                    (self.emit)(UiEvent::Moved { monitor: m.device_id.clone(), x: *x, y: *y });
                }
            }
            self.redraw();
        } else if let Some(i) = self.hud.hit(lp).filter(|i| Some(*i) == p.hit) {
            (self.emit)(UiEvent::Action(self.hud.scene.hits[i].1.clone()));
        }
    }
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let on_hud = with(|s| s.hud.hwnd == h).unwrap_or(false);
    match msg {
        WM_VIEW => _ = with(State::apply),
        WM_TIMER if wp.0 == TICK => _ = with(State::redraw),
        WM_PICK => {
            if let Some(picker) = with(State::open_picker).flatten() {
                // Se ha pedido abrirlo: merece el teclado aunque la última pulsación fuera de otro programa.
                if let Err(e) = swap_win32::focus::bring_to_front(picker.0 as isize, false) {
                    eprintln!("el selector no obtuvo el teclado: {e}");
                }
            }
        }
        WM_BROWSE => {
            // Fuera del estado: el diálogo tiene su propio bucle y el HUD debe seguir vivo.
            if let Some(path) = crate::dialog::pick_game(h) {
                with(|s| {
                    s.picker.hide();
                    (s.emit)(UiEvent::Action(Action::Launch(path)));
                });
            }
        }
        WM_TRAY if matches!(lp.0 as u32 & 0xffff, WM_LBUTTONUP | WM_RBUTTONUP) => {
            if let Some(state) = with(|s| s.view.hud.clone())
                && let Some(action) = tray::menu(h, &state)
            {
                with(|s| (s.emit)(UiEvent::Action(action)));
            }
        }
        WM_LBUTTONDOWN => _ = with(|s| s.down(on_hud, lp)),
        WM_MOUSEMOVE => _ = with(|s| s.moved(on_hud, lp)),
        WM_LBUTTONUP => _ = with(|s| s.up(on_hud, lp)),
        WM_CAPTURECHANGED => _ = with(|s| s.press = None),
        WM_KEYDOWN if !on_hud => _ = with(|s| s.picker_key(wp.0 as u16)),
        WM_MOUSEACTIVATE if on_hud => return LRESULT(MA_NOACTIVATE as isize),
        WM_DISPLAYCHANGE | WM_DPICHANGED if on_hud => _ = with(State::redraw),
        WM_SETTINGCHANGE if on_hud => {
            with(|s| {
                s.animate = animations_on();
                s.redraw();
            });
        }
        WM_CLOSE if on_hud => unsafe { PostQuitMessage(0) },
        WM_CLOSE => _ = with(|s| s.picker.hide()),
        _ if on_hud && with(|s| s.taskbar_created) == Some(msg) => _ = with(|s| s.tray.show()),
        _ => return unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
    LRESULT(0)
}
