//! Qué se dibuja y dónde se puede pulsar, en píxeles independientes de la escala.
use crate::model::*;
use swap_core::{AgentState, Ms};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Box2 {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Box2 {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

const fn bx(x: f32, y: f32, w: f32, h: f32) -> Box2 {
    Box2 { x, y, w, h }
}

/// `0xAARRGGBB`
pub type Color = u32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Font {
    Text,
    Bold,
    Icon,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Rect { at: Box2, radius: f32, color: Color },
    Dot { x: f32, y: f32, r: f32, color: Color, hollow: bool },
    /// Grados desde arriba, en el sentido del reloj.
    Arc { x: f32, y: f32, r: f32, width: f32, start: f32, sweep: f32, color: Color },
    Text { at: Box2, text: String, size: f32, color: Color, font: Font, align: Align, wrap: bool },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub w: f32,
    pub h: f32,
    pub items: Vec<Item>,
    pub hits: Vec<(Box2, Action)>,
}

const BG: Color = 0xFF17191E;
const LINE: Color = 0xFF2A2E36;
const BUTTON: Color = 0xFF2D323C;
const ACCENT: Color = 0xFF2F6FDB;
const INK: Color = 0xFFECEEF1;
const DIM: Color = 0xFFA2A9B4;
const AMBER: Color = 0xFFFFB224;
const GREEN: Color = 0xFF3CCB7F;
const BLUE: Color = 0xFF5AA7FF;
const RED: Color = 0xFFF2635F;
const GREY: Color = 0xFF727A87;

const I_SHIELD: &str = "\u{EA18}";
const I_GAME: &str = "\u{E7FC}";
const I_CHECK: &str = "\u{E73E}";
const I_CLOSE: &str = "\u{E711}";
const I_PLAY: &str = "\u{E768}";
const I_PAUSE: &str = "\u{E769}";
const I_FOLD: &str = "\u{E70E}";
const I_UNFOLD: &str = "\u{E70D}";
const I_FOLDER: &str = "\u{E838}";
const I_GEAR: &str = "\u{E713}";
const I_INFO: &str = "\u{E946}";

const W: f32 = 340.0;
const PAD: f32 = 12.0;
/// Más filas taparían la terminal; el resto se resume.
const MAX_ROWS: usize = 6;
/// Separación de las señales en la píldora.
const ROW: f32 = 34.0;
const STEP: f32 = 21.0;

impl Scene {
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        self.hits.iter().rposition(|(b, _)| b.contains(x, y))
    }

    fn rect(&mut self, at: Box2, radius: f32, color: Color) {
        self.items.push(Item::Rect { at, radius, color });
    }

    fn text(&mut self, at: Box2, text: impl Into<String>, size: f32, color: Color, font: Font, align: Align) {
        self.items.push(Item::Text { at, text: text.into(), size, color, font, align, wrap: false });
    }

    fn icon(&mut self, at: Box2, glyph: &str, size: f32, color: Color, action: Option<Action>) {
        self.text(at, glyph, size, color, Font::Icon, Align::Center);
        if let Some(a) = action {
            self.hits.push((at, a));
        }
    }

    fn button(&mut self, at: Box2, label: &str, color: Color, action: Action) {
        self.rect(at, 6.0, color);
        self.text(at, label, 12.0, INK, Font::Bold, Align::Center);
        self.hits.push((at, action));
    }

    fn bar(&mut self, y: f32, left: f32, color: Color) {
        self.rect(bx(PAD, y, self.w - 2.0 * PAD, 4.0), 2.0, LINE);
        self.rect(bx(PAD, y, (self.w - 2.0 * PAD) * left.clamp(0.0, 1.0), 4.0), 2.0, color);
    }

    /// Fondo del tamaño final, por debajo de todo.
    fn finish(mut self, h: f32) -> Scene {
        self.h = h;
        self.items.insert(0, Item::Rect { at: bx(0.0, 0.0, self.w, h), radius: 12.0, color: LINE });
        self.items.insert(1, Item::Rect { at: bx(1.0, 1.0, self.w - 2.0, h - 2.0), radius: 11.0, color: BG });
        self
    }
}

fn color(a: &AgentRow) -> Color {
    match a.state {
        AgentState::Idle => GREY,
        _ if a.stale => GREY,
        AgentState::Busy | AgentState::BusyProvisional => BLUE,
        AgentState::WaitingApproval => AMBER,
        AgentState::DoneUnread if a.failed => RED,
        AgentState::DoneUnread => GREEN,
    }
}

fn status(a: &AgentRow, now: Ms) -> String {
    let word = match a.state {
        AgentState::Idle => "en reposo",
        AgentState::Busy if a.stale => "sin señal",
        AgentState::Busy => "",
        AgentState::BusyProvisional => "¿sigue?",
        AgentState::WaitingApproval => "pide permiso",
        AgentState::DoneUnread if a.failed => "error",
        AgentState::DoneUnread => "listo",
    };
    let word = match (a.located, a.on_target) {
        (false, _) => "sin localizar",
        (_, false) => "otro monitor",
        _ => word,
    };
    let word = match (a.state, a.share(), a.progress) {
        (AgentState::Busy, Some(_), Some((done, total))) if word.is_empty() => format!("{}/{total}", done.min(total)),
        _ => word.into(),
    };
    if timed(a.state) { format!("{word} {}", clock(now.saturating_sub(a.since))).trim().into() } else { word }
}

const MARK: f32 = 7.0;

fn faded(c: Color, alpha: u32) -> Color {
    (c & 0x00FF_FFFF) | alpha << 24
}

/// Señal de estado. Cada uno tiene forma propia, no solo color: se distinguen también sin verlo.
fn mark(s: &mut Scene, x: f32, y: f32, a: &AgentRow, now: Ms, animate: bool) {
    let c = color(a);
    let arc = |start, sweep, color| Item::Arc { x, y, r: MARK - 1.0, width: 2.4, start, sweep, color };
    let sign = |s: &mut Scene, glyph: &str, font, size| {
        s.items.push(Item::Dot { x, y, r: MARK, color: c, hollow: false });
        s.text(bx(x - MARK, y - MARK, 2.0 * MARK, 2.0 * MARK), glyph, size, BG, font, Align::Center);
    };
    match a.state {
        AgentState::Idle => s.items.push(Item::Dot { x, y, r: 4.0, color: c, hollow: false }),
        // Sin confirmar o sin señal: anillo quieto.
        AgentState::BusyProvisional => s.items.push(arc(0.0, 360.0, c)),
        AgentState::Busy if a.stale => s.items.push(arc(0.0, 360.0, c)),
        AgentState::Busy => {
            s.items.push(arc(0.0, 360.0, faded(c, 0x38)));
            match a.share() {
                Some(done) => s.items.push(arc(0.0, 360.0 * done, c)),
                None => {
                    let turn = if animate { (now % 1_000) as f32 * 0.36 } else { 0.0 };
                    s.items.push(arc(turn, 100.0, c));
                }
            }
        }
        AgentState::WaitingApproval => {
            // Un latido suave cada 1,2 s.
            let beat = if animate { 0.5 - 0.5 * ((now % 1_200) as f32 / 1_200.0 * std::f32::consts::TAU).cos() } else { 0.6 };
            s.items.push(Item::Dot { x, y, r: MARK + 3.0 * beat, color: faded(c, 0x60), hollow: false });
            sign(s, "!", Font::Bold, 11.0);
        }
        AgentState::DoneUnread if a.failed => sign(s, I_CLOSE, Font::Icon, 7.0),
        AgentState::DoneUnread => sign(s, I_CHECK, Font::Icon, 9.0),
    }
}

pub fn hud(h: &HudState, now: Ms, animate: bool) -> Scene {
    match &h.phase {
        PhaseView::Prewarn { who, asks, until, total, keys } => prewarn(who, *asks, now, *until, *total, keys),
        _ if h.collapsed => pill(h, now, animate),
        _ => full(h, now, animate),
    }
}

fn fraction(now: Ms, until: Ms, total: Ms) -> f32 {
    until.saturating_sub(now) as f32 / total.max(1) as f32
}

fn prewarn(who: &str, asks: bool, now: Ms, until: Ms, total: Ms, keys: &[String; 2]) -> Scene {
    let mut s = Scene { w: 400.0, ..Scene::default() };
    let (what, c) = if asks { ("pide permiso", AMBER) } else { ("ha terminado", GREEN) };
    s.items.push(Item::Dot { x: 22.0, y: 25.0, r: 6.0, color: c, hollow: false });
    s.text(bx(38.0, 12.0, 350.0, 26.0), format!("{who} {what}"), 15.0, INK, Font::Bold, Align::Left);
    s.text(bx(38.0, 36.0, 350.0, 20.0), "Vuelvo a su ventana en un momento", 12.0, DIM, Font::Text, Align::Left);
    s.bar(64.0, fraction(now, until, total), c);
    s.button(bx(PAD, 78.0, 184.0, 32.0), &format!("Posponer  ({})", keys[0]), BUTTON, Action::Postpone);
    s.button(bx(204.0, 78.0, 184.0, 32.0), &format!("Sin pausar  ({})", keys[1]), BUTTON, Action::ReturnNoPause);
    s.finish(122.0)
}

fn grace(s: &mut Scene, y: f32, now: Ms, until: Ms, total: Ms) -> f32 {
    let half = (s.w - 2.0 * PAD - 8.0) / 2.0;
    s.bar(y, fraction(now, until, total), ACCENT);
    s.button(bx(PAD, y + 12.0, half, 28.0), "Cancelar", BUTTON, Action::CancelGrace);
    s.button(bx(PAD + half + 8.0, y + 12.0, half, 28.0), "Saltar ya", ACCENT, Action::JumpNow);
    y + 50.0
}

fn pill(h: &HudState, now: Ms, animate: bool) -> Scene {
    let shown = h.agents.len().min(MAX_ROWS);
    let warn = h.admin_warning().is_some();
    let waiting = h.finished() + h.asking();
    let mut w = 40.0 + STEP * shown.max(1) as f32 + 30.0;
    w += if warn { 22.0 } else { 0.0 } + if waiting > 0 { 24.0 } else { 0.0 };
    let in_grace = matches!(h.phase, PhaseView::Grace { .. });
    let mut s = Scene { w: if in_grace { w.max(220.0) } else { w }, ..Scene::default() };
    let (glyph, c) = if h.enabled { (I_PLAY, GREEN) } else { (I_PAUSE, GREY) };
    s.icon(bx(6.0, 4.0, 28.0, 28.0), glyph, 13.0, c, Some(Action::ToggleEnabled));
    let mut x = 44.0;
    for a in &h.agents[..shown] {
        mark(&mut s, x, 18.0, a, now, animate);
        s.hits.push((bx(x - 9.0, 6.0, 18.0, 24.0), Action::GoTo(a.id.clone())));
        x += STEP;
    }
    if shown == 0 {
        s.items.push(Item::Dot { x, y: 18.0, r: 3.0, color: LINE, hollow: false });
        x += 18.0;
    }
    if waiting > 0 {
        s.text(bx(x - 8.0, 6.0, 22.0, 24.0), waiting.to_string(), 13.0, INK, Font::Bold, Align::Center);
        x += 24.0;
    }
    if warn {
        s.icon(bx(x - 9.0, 6.0, 22.0, 24.0), I_SHIELD, 14.0, AMBER, Some(Action::ToggleCollapsed));
    }
    s.icon(bx(s.w - 32.0, 4.0, 28.0, 28.0), I_UNFOLD, 10.0, DIM, Some(Action::ToggleCollapsed));
    let mut y = 36.0;
    if let PhaseView::Grace { until, total } = h.phase {
        y = grace(&mut s, y + 2.0, now, until, total);
    }
    s.finish(y)
}

fn full(h: &HudState, now: Ms, animate: bool) -> Scene {
    let mut s = Scene { w: W, ..Scene::default() };
    let (glyph, c, word) = if h.enabled { (I_PLAY, GREEN, "Activo") } else { (I_PAUSE, GREY, "En pausa") };
    s.icon(bx(8.0, 7.0, 26.0, 26.0), glyph, 13.0, c, None);
    s.text(bx(36.0, 7.0, 74.0, 26.0), word, 13.0, INK, Font::Bold, Align::Left);
    s.hits.push((bx(8.0, 7.0, 102.0, 26.0), Action::ToggleEnabled));
    s.button(bx(116.0, 8.0, 104.0, 24.0), mode_name(h.mode), BUTTON, Action::CycleMode);
    s.icon(bx(W - 70.0, 6.0, 28.0, 28.0), I_GEAR, 13.0, DIM, Some(Action::OpenSettings));
    s.icon(bx(W - 38.0, 6.0, 28.0, 28.0), I_FOLD, 10.0, DIM, Some(Action::ToggleCollapsed));
    s.rect(bx(1.0, 40.0, W - 2.0, 1.0), 0.0, LINE);
    let mut y = 46.0;

    s.icon(bx(8.0, y, 26.0, 26.0), I_GAME, 14.0, if h.game.is_some() { INK } else { GREY }, None);
    let (name, ink) = match (&h.game, &h.launching) {
        (Some(g), _) if !g.on_target => (format!("{} (otro monitor)", g.name), AMBER),
        (Some(g), _) => (g.name.clone(), INK),
        (None, Some(n)) => (format!("Abriendo {n}…"), DIM),
        _ => ("Sin juego".into(), DIM),
    };
    s.text(bx(36.0, y, 176.0, 26.0), name, 13.0, ink, Font::Text, Align::Left);
    s.button(bx(W - 96.0, y + 1.0, 84.0, 24.0), if h.game.is_some() { "Cambiar" } else { "Lanzar" }, BUTTON, Action::OpenLauncher);
    y += 30.0;
    if let Some(g) = &h.game {
        let on = if g.resume { ACCENT } else { BUTTON };
        s.rect(bx(38.0, y + 3.0, 26.0, 14.0), 7.0, on);
        s.items.push(Item::Dot { x: if g.resume { 57.0 } else { 45.0 }, y: y + 10.0, r: 5.0, color: INK, hollow: false });
        s.text(bx(72.0, y, 230.0, 20.0), "Quitar la pausa al volver", 12.0, DIM, Font::Text, Align::Left);
        s.hits.push((bx(36.0, y, 268.0, 20.0), Action::ToggleResume));
        y += 26.0;
    }
    if h.game.as_ref().is_some_and(|g| g.frozen) {
        s.text(bx(38.0, y, 150.0, 22.0), "Juego congelado", 12.0, BLUE, Font::Text, Align::Left);
        s.button(bx(W - 96.0, y, 84.0, 22.0), "Reanudar", BUTTON, Action::ThawGame);
        y += 28.0;
    }
    if let Some(text) = h.admin_warning() {
        s.rect(bx(8.0, y, W - 16.0, 62.0), 8.0, 0xFF3A2E12);
        s.icon(bx(12.0, y + 6.0, 28.0, 28.0), I_SHIELD, 17.0, AMBER, None);
        s.items.push(Item::Text {
            at: bx(42.0, y + 5.0, W - 60.0, 34.0), text, size: 11.5, color: INK, font: Font::Text, align: Align::Left, wrap: true,
        });
        let link = bx(42.0, y + 40.0, 200.0, 18.0);
        s.text(link, "Reiniciar como administrador", 11.5, AMBER, Font::Bold, Align::Left);
        s.hits.push((link, Action::RestartAsAdmin));
        y += 68.0;
    }
    if let Some(n) = &h.notice {
        s.rect(bx(8.0, y, W - 16.0, 44.0), 8.0, LINE);
        s.icon(bx(12.0, y + 8.0, 28.0, 28.0), I_INFO, 15.0, BLUE, None);
        s.items.push(Item::Text {
            at: bx(42.0, y + 5.0, W - 84.0, 34.0), text: n.clone(), size: 11.5, color: INK, font: Font::Text, align: Align::Left, wrap: true,
        });
        s.icon(bx(W - 38.0, y + 8.0, 26.0, 28.0), I_CLOSE, 10.0, DIM, Some(Action::DismissNotice));
        y += 50.0;
    }
    s.rect(bx(1.0, y, W - 2.0, 1.0), 0.0, LINE);
    y += 5.0;
    if h.agents.is_empty() {
        s.text(bx(PAD, y, W - 24.0, 26.0), "Sin agentes: aparecerán con su próximo prompt", 12.0, DIM, Font::Text, Align::Left);
        y += 28.0;
    }
    for a in h.agents.iter().take(MAX_ROWS) {
        mark(&mut s, 20.0, y + 17.0, a, now, animate);
        let live = a.located && a.on_target;
        let main = if live { INK } else { DIM };
        match &a.title {
            Some(t) => {
                s.text(bx(36.0, y, 168.0, 20.0), t.clone(), 13.0, main, Font::Text, Align::Left);
                s.text(bx(36.0, y + 17.0, 168.0, 16.0), a.label.clone(), 11.0, DIM, Font::Text, Align::Left);
            }
            None => s.text(bx(36.0, y, 168.0, ROW), a.label.clone(), 13.0, main, Font::Text, Align::Left),
        }
        let ink = if a.state == AgentState::WaitingApproval { AMBER } else { DIM };
        s.text(bx(206.0, y, W - 206.0 - PAD, ROW), status(a, now), 12.0, ink, Font::Text, Align::Right);
        if a.located {
            s.hits.push((bx(4.0, y, W - 8.0, ROW), Action::GoTo(a.id.clone())));
        }
        y += ROW + 2.0;
    }
    if h.agents.len() > MAX_ROWS {
        let rest = h.agents.len() - MAX_ROWS;
        s.text(bx(36.0, y, 240.0, 20.0), format!("y {rest} más"), 12.0, DIM, Font::Text, Align::Left);
        y += 22.0;
    }
    if h.finished() > 0 {
        let n = h.finished();
        let label = if n == 1 { "1 listo: marcar como leído".into() } else { format!("{n} listos: marcar como leídos") };
        let at = bx(8.0, y + 2.0, W - 16.0, 26.0);
        s.rect(at, 6.0, 0xFF1D3A2B);
        s.icon(bx(14.0, y + 2.0, 26.0, 26.0), I_CHECK, 12.0, GREEN, None);
        s.text(bx(42.0, y + 2.0, 240.0, 26.0), label, 12.0, INK, Font::Bold, Align::Left);
        s.hits.push((at, Action::MarkRead));
        y += 32.0;
    }
    if let PhaseView::Grace { until, total } = h.phase {
        y = grace(&mut s, y + 4.0, now, until, total);
    }
    s.finish(y + 5.0)
}

pub fn picker(recent: &[Recent], hover: Option<usize>) -> Scene {
    let mut s = Scene { w: 420.0, ..Scene::default() };
    let inner = s.w - 32.0;
    s.text(bx(16.0, 14.0, inner, 26.0), "¿A qué vas a jugar?", 18.0, INK, Font::Bold, Align::Left);
    let sub = if recent.is_empty() { "Elige un juego o un acceso directo" } else { "Recientes" };
    s.text(bx(16.0, 42.0, inner, 20.0), sub, 12.0, DIM, Font::Text, Align::Left);
    let mut y = 70.0;
    for r in recent.iter().take(MAX_ROWS) {
        let at = bx(16.0, y, inner, 38.0);
        s.rect(at, 8.0, if hover == Some(s.hits.len()) { 0xFF3B4250 } else { 0xFF22252C });
        s.text(bx(24.0, y, 30.0, 38.0), I_GAME, 16.0, BLUE, Font::Icon, Align::Center);
        s.text(bx(62.0, y, inner - 60.0, 38.0), r.name.clone(), 14.0, INK, Font::Text, Align::Left);
        s.hits.push((at, Action::Launch(r.path.clone())));
        y += 44.0;
    }
    let half = (inner - 8.0) / 2.0;
    let choice = |s: &mut Scene, x: f32, base: Color, icon: &str, label: &str, action| {
        let at = bx(x, y + 6.0, half, 36.0);
        let lit = hover == Some(s.hits.len());
        s.rect(at, 8.0, if lit { 0xFF3B4250 } else { base });
        s.text(bx(x + 8.0, y + 6.0, 28.0, 36.0), icon, 14.0, INK, Font::Icon, Align::Center);
        s.text(bx(x + 40.0, y + 6.0, half - 44.0, 36.0), label, 13.0, INK, Font::Bold, Align::Left);
        s.hits.push((at, action));
    };
    choice(&mut s, 16.0, ACCENT, I_FOLDER, "Elegir juego…", Action::Browse);
    choice(&mut s, 24.0 + half, BUTTON, I_CLOSE, "Ahora no", Action::CloseLauncher);
    s.finish(y + 58.0)
}

/// Icono de 32×32 para la bandeja: verde activo, gris en pausa, ámbar con algo pendiente.
pub fn tray(state: TrayIcon) -> Scene {
    let c = match state {
        TrayIcon::Active => GREEN,
        TrayIcon::Paused => GREY,
        TrayIcon::Pending => AMBER,
    };
    let mut s = Scene { w: 32.0, h: 32.0, ..Scene::default() };
    s.rect(bx(1.0, 3.0, 30.0, 26.0), 7.0, c);
    s.rect(bx(4.0, 6.0, 24.0, 20.0), 4.0, BG);
    if state == TrayIcon::Paused {
        s.rect(bx(11.0, 10.0, 3.5, 12.0), 1.0, c);
        s.rect(bx(17.5, 10.0, 3.5, 12.0), 1.0, c);
    } else {
        s.rect(bx(7.0, 9.0, 8.0, 14.0), 2.0, c);
        s.rect(bx(17.0, 9.0, 8.0, 14.0), 2.0, (c & 0x00FF_FFFF) | 0x7000_0000);
    }
    s
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayIcon {
    Active,
    Paused,
    Pending,
}

#[cfg(test)]
mod tests {
    use super::*;
    use swap_core::AgentId;

    fn agent(n: usize, state: AgentState) -> AgentRow {
        AgentRow {
            id: AgentId(format!("claude-code:{n}")),
            label: format!("agente {n}"),
            title: (n % 2 == 0).then(|| "una tarea de título bastante largo que no cabe".into()),
            state,
            since: 1_000,
            failed: false,
            stale: false,
            located: true,
            on_target: true,
            blocked: false,
            progress: None,
        }
    }

    fn game() -> GameView {
        GameView { name: "Sim".into(), on_target: true, blocked: false, resume: false, frozen: false }
    }

    fn actions(s: &Scene) -> Vec<&Action> {
        s.hits.iter().map(|(_, a)| a).collect()
    }

    fn texts(s: &Scene) -> String {
        s.items.iter().filter_map(|i| if let Item::Text { text, .. } = i { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join("|")
    }

    #[test]
    fn everything_fits_inside() {
        for n in [0, 1, 12] {
            for collapsed in [false, true] {
                for phase in [PhaseView::None, PhaseView::Grace { until: 3_000, total: 3_000 }] {
                    let mut g = game();
                    g.blocked = n == 1;
                    g.frozen = true;
                    let h = HudState {
                        agents: (0..n).map(|i| agent(i, AgentState::DoneUnread)).collect(),
                        game: Some(g), collapsed, phase, notice: Some("aviso".into()), ..HudState::default()
                    };
                    let s = hud(&h, 0, false);
                    for b in s.hits.iter().map(|h| h.0).chain(s.items.iter().map(|i| match i {
                        Item::Rect { at, .. } | Item::Text { at, .. } => *at,
                        Item::Dot { x, y, r, .. } | Item::Arc { x, y, r, .. } => bx(x - r, y - r, 2.0 * r, 2.0 * r),
                    })) {
                        assert!(b.x >= 0.0 && b.y >= 0.0 && b.x + b.w <= s.w + 0.1 && b.y + b.h <= s.h + 0.1, "{n} {collapsed} {b:?} en {}x{}", s.w, s.h);
                    }
                    assert!(s.h < 560.0);
                }
            }
        }
    }

    #[test]
    fn grace_offers_cancel_and_jump_even_when_collapsed() {
        for collapsed in [false, true] {
            let h = HudState { collapsed, phase: PhaseView::Grace { until: 9, total: 9 }, ..HudState::default() };
            let s = hud(&h, 0, false);
            assert!(actions(&s).contains(&&Action::CancelGrace) && actions(&s).contains(&&Action::JumpNow));
        }
    }

    #[test]
    fn prewarn_shows_only_its_two_buttons() {
        let phase = PhaseView::Prewarn { who: "claude".into(), asks: true, until: 9, total: 9, keys: ["F1".into(), "F2".into()] };
        let s = hud(&HudState { phase, collapsed: true, ..HudState::default() }, 0, false);
        assert_eq!(actions(&s), [&Action::Postpone, &Action::ReturnNoPause]);
        assert!(texts(&s).contains("pide permiso") && texts(&s).contains("(F2)"));
    }

    #[test]
    fn admin_warning_for_game_or_agent() {
        let mut h = HudState { game: Some(game()), agents: vec![agent(1, AgentState::Busy)], ..HudState::default() };
        assert_eq!(h.admin_warning(), None);
        h.agents[0].blocked = true;
        assert!(h.admin_warning().unwrap().contains("agente 1"));
        h.game.as_mut().unwrap().blocked = true;
        assert!(h.admin_warning().unwrap().contains("Sim"));
        assert!(actions(&hud(&h, 0, false)).contains(&&Action::RestartAsAdmin));
        h.collapsed = true;
        assert!(texts(&hud(&h, 0, false)).contains(I_SHIELD));
    }

    #[test]
    fn animates_only_while_someone_works_or_waits() {
        let with = |s| HudState { agents: vec![agent(1, s)], ..HudState::default() };
        for still in [AgentState::Idle, AgentState::DoneUnread] {
            assert_eq!(with(still).refresh_ms(true), None, "{still:?}");
        }
        assert_eq!(HudState::default().refresh_ms(true), None);
        for moving in [AgentState::Busy, AgentState::WaitingApproval] {
            assert_eq!(with(moving).refresh_ms(true), Some(FRAME_MS));
            assert_eq!(with(moving).refresh_ms(false), Some(1_000), "solo el cronómetro");
            assert_eq!(HudState { collapsed: true, ..with(moving) }.refresh_ms(false), None);
        }
        // Sin confirmar, sin señal o con progreso contable no gira nada.
        assert_eq!(with(AgentState::BusyProvisional).refresh_ms(true), Some(1_000));
        let mut h = with(AgentState::Busy);
        h.agents[0].stale = true;
        assert_eq!(h.refresh_ms(true), Some(1_000));
        h.agents[0].stale = false;
        h.agents[0].progress = Some((1, 4));
        assert_eq!(h.refresh_ms(true), Some(1_000));
    }

    #[test]
    fn ring_fills_with_real_progress_only() {
        let arcs = |a: AgentRow, now| -> Vec<(f32, f32)> {
            let s = hud(&HudState { agents: vec![a], ..HudState::default() }, now, true);
            s.items.iter().filter_map(|i| if let Item::Arc { start, sweep, .. } = i { Some((*start, *sweep)) } else { None }).collect()
        };
        let with = |progress| AgentRow { progress, ..agent(1, AgentState::Busy) };
        assert_eq!(arcs(with(Some((1, 4))), 0)[1], (0.0, 90.0));
        assert_eq!(arcs(with(Some((9, 4))), 0)[1], (0.0, 360.0), "nunca más del 100 %");
        assert_eq!(arcs(with(Some((0, 1))), 250)[1], (90.0, 100.0), "una sola tarea: gira");
        assert_ne!(arcs(with(None), 0)[1], arcs(with(None), 500)[1]);
        let s = hud(&HudState { agents: vec![with(Some((3, 7)))], ..HudState::default() }, 61_000, true);
        assert!(texts(&s).contains("3/7 1:00"));
    }

    #[test]
    fn each_state_has_its_own_shape() {
        let look = |state| {
            let s = hud(&HudState { agents: vec![agent(1, state)], collapsed: true, ..HudState::default() }, 0, true);
            (texts(&s).contains(I_CHECK), texts(&s).contains('!'), s.items.iter().any(|i| matches!(i, Item::Arc { .. })))
        };
        assert_eq!(look(AgentState::DoneUnread), (true, false, false));
        assert_eq!(look(AgentState::WaitingApproval), (false, true, false));
        assert_eq!(look(AgentState::Busy), (false, false, true));
        assert_eq!(look(AgentState::Idle), (false, false, false));
    }

    #[test]
    fn timer_and_queue_are_visible() {
        let h = HudState { agents: vec![agent(1, AgentState::Busy), agent(2, AgentState::DoneUnread), agent(3, AgentState::DoneUnread)], ..HudState::default() };
        let t = texts(&hud(&h, 84_000, false));
        assert!(t.contains("1:23") && t.contains("2 listos"), "{t}");
        assert_eq!(clock(3_723_000), "1 h 02");
    }

    #[test]
    fn unlocated_agent_cannot_be_clicked() {
        let mut a = agent(1, AgentState::Busy);
        a.located = false;
        let s = hud(&HudState { agents: vec![a], ..HudState::default() }, 0, false);
        assert!(!actions(&s).iter().any(|a| matches!(a, Action::GoTo(_))));
    }

    #[test]
    fn picker_lists_recents_then_choices() {
        let r = [Recent { name: "Liftoff".into(), path: "a.lnk".into() }];
        let s = picker(&r, None);
        assert_eq!(actions(&s), [&Action::Launch("a.lnk".into()), &Action::Browse, &Action::CloseLauncher]);
    }
}
