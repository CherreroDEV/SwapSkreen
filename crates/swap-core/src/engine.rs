use crate::agent::{Agent, AgentState, AgentView};
use crate::types::*;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub enum Phase {
    Idle,
    Grace { until: Ms },
    Prewarn { agent: AgentId, until: Ms },
    ToGame,
    /// `expected`: se vuelve a un agente pendiente, no porque el usuario quisiera salir.
    ToDev { agent: AgentId, expected: bool },
}

/// Cuándo volver a intentar un salto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Intent {
    None,
    /// En cuanto nada lo impida.
    Now,
    /// Tras un rato sin actividad en ventanas dev.
    AfterQuiet,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Snapshot {
    pub enabled: bool,
    pub locked: bool,
    pub mode: Mode,
    pub place: Place,
    pub game_available: bool,
    #[serde(flatten)]
    pub phase: Phase,
    pub agents: Vec<AgentView>,
    /// Pendientes en el orden en que se visitarán.
    pub ready: Vec<AgentId>,
}

pub struct Engine {
    settings: Settings,
    /// Aviso propio del juego actual.
    prewarn_ms: Option<Ms>,
    agents: Vec<Agent>,
    now: Ms,
    phase: Phase,
    place: Place,
    focused: Option<Surface>,
    visible: Vec<Surface>,
    game: bool,
    enabled: bool,
    locked: bool,
    intent: Intent,
    /// Último agente que pasó a ocupado, para el modo Inmediato.
    armed: Option<AgentId>,
    /// El usuario volvió o canceló a mano: ningún salto hasta el siguiente agente ocupado.
    suppressed: bool,
    last_dev_activity: Ms,
    last_input: Ms,
    typing_until: Ms,
    typing_on: Option<Surface>,
    snooze_until: Ms,
    last_visited: Option<AgentId>,
    last_active: Option<AgentId>,
}

impl Engine {
    pub fn new(settings: Settings, now: Ms) -> Self {
        Engine {
            settings,
            prewarn_ms: None,
            agents: Vec::new(),
            now,
            phase: Phase::Idle,
            place: Place::Away,
            focused: None,
            visible: Vec::new(),
            game: false,
            enabled: true,
            locked: false,
            intent: Intent::None,
            armed: None,
            suppressed: false,
            last_dev_activity: now,
            last_input: now,
            typing_until: 0,
            typing_on: None,
            snooze_until: 0,
            last_visited: None,
            last_active: None,
        }
    }

    pub fn handle(&mut self, now: Ms, event: Event) -> Vec<Effect> {
        let now = now.max(self.now);
        let mut out = Vec::new();
        self.credit_reading(now);
        self.now = now;
        self.apply(event, &mut out);
        self.evaluate_return(&mut out);
        self.evaluate_jump(&mut out);
        out
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Cambia los ajustes en marcha. Una cuenta atrás ya empezada conserva su final, salvo que cambie el modo.
    pub fn apply_settings(&mut self, now: Ms, settings: Settings) -> Vec<Effect> {
        let mode = settings.mode;
        let changed = mode != self.settings.mode;
        self.settings = settings;
        if changed { self.handle(now, Event::Command(Command::SetMode { mode })) } else { self.handle(now, Event::Tick) }
    }

    /// `None`: el general. Vale desde el próximo aviso.
    pub fn set_prewarn(&mut self, ms: Option<Ms>) {
        self.prewarn_ms = ms;
    }

    pub fn prewarn(&self) -> Ms {
        self.prewarn_ms.unwrap_or(self.settings.prewarn_ms)
    }

    // ---- Entrada de eventos ----

    fn apply(&mut self, event: Event, out: &mut Vec<Effect>) {
        let now = self.now;
        match event {
            Event::Tick => {}
            Event::Signal { agent, layer, sent_at, signal } => self.signal(agent, layer, sent_at, signal),
            Event::Bound { agent, surface } => {
                if let Some(a) = self.find(&agent) {
                    a.surface = Some(surface);
                }
            }
            Event::OnTarget { agent, yes } => {
                if let Some(a) = self.find(&agent) {
                    a.on_target = yes;
                }
            }
            Event::Context { place, focused, visible } => self.context(place, focused, visible, out),
            Event::Key(kind) if self.place == Place::Dev => self.key(kind),
            Event::Pointer { over } if self.place == Place::Dev => {
                for a in &mut self.agents {
                    if over.is_some() && a.surface == over {
                        a.read_ms = 0;
                    }
                }
                if over.is_some() && over != self.focused {
                    self.postpone_jump();
                }
                self.last_dev_activity = now;
            }
            Event::Key(_) | Event::Pointer { .. } => {}
            Event::UserInput { at } => self.last_input = self.last_input.max(at.min(now)),
            Event::GameAvailable(yes) => {
                self.game = yes;
                if !yes {
                    self.stop_prewarn(out);
                    self.postpone_jump();
                }
            }
            Event::Locked(locked) => {
                self.locked = locked;
                self.pause_automation(out);
            }
            Event::SwitchDone { ok } => match std::mem::replace(&mut self.phase, Phase::Idle) {
                Phase::ToGame => self.suppressed = !ok,
                Phase::ToDev { agent, expected } => {
                    self.suppressed = !(ok && expected);
                    self.intent = Intent::AfterQuiet;
                    self.last_dev_activity = now;
                    if let Some(a) = self.find(&agent) {
                        if ok {
                            a.shown_at = now;
                        } else {
                            a.notified = true;
                        }
                    }
                }
                other => self.phase = other,
            },
            Event::Command(c) => self.command(c, out),
        }
    }

    fn signal(&mut self, id: AgentId, layer: Layer, sent_at: Ms, signal: Signal) {
        use AgentState::*;
        let now = self.now;
        // Mientras una capa fiable siga la sesión, las demás no opinan.
        if self.find(&id).is_some_and(|a| a.layer > layer) {
            return;
        }
        if signal == Signal::SessionEnded {
            self.agents.retain(|a| a.id != id);
            return;
        }
        let new = self.find(&id).is_none();
        if new {
            self.agents.push(Agent::new(id.clone(), layer, now));
        }
        let had_pending = self.has_pending();
        let typing_on = self.typing_on.clone();
        let a = self.find(&id).expect("recién añadido");
        if sent_at < a.last_sent {
            return; // llegó tarde: ya se aplicó algo posterior
        }
        a.layer = layer;
        a.last_sent = sent_at;
        a.last_event = now;
        let mut confirmed = false;
        match signal {
            Signal::SessionStarted => a.set(Idle, now),
            Signal::SessionEnded => unreachable!(),
            Signal::PromptSubmitted => {
                a.set(Busy, now);
                a.shown_at = now;
                confirmed = true;
                if a.surface.is_none() || a.surface == typing_on {
                    self.typing_until = 0;
                }
            }
            Signal::NeedsApproval { request } => {
                // Un aviso genérico no añade nada si ya se sabe que espera.
                if !(request.is_none() && a.state == WaitingApproval) && !a.requests.contains(&request) {
                    a.requests.push(request);
                }
                a.set(WaitingApproval, now);
            }
            Signal::ToolFinished { request, started_at } => match a.state {
                WaitingApproval => {
                    let before = a.requests.len();
                    a.requests.retain(|r| r.is_none() || *r != request);
                    if a.requests.is_empty() && before > 0 {
                        a.set(Busy, now);
                        confirmed = true;
                    }
                }
                BusyProvisional => {
                    let was_answered = request.as_ref().is_some_and(|r| a.answered.contains(r));
                    // Empezó después de la respuesta: el agente siguió adelante.
                    if was_answered || started_at.is_some_and(|t| t > a.answered_at) {
                        a.set(Busy, now);
                        confirmed = true;
                    }
                }
                // Trabaja sin que se viera su prompt: ya estaba en marcha o se reanudó solo.
                // Se refleja, pero no provoca un salto que nadie ha pedido.
                Idle | DoneUnread if new || started_at.is_some_and(|t| t > a.since) => a.set(Busy, now),
                _ => {}
            },
            Signal::TurnCompleted { background_agents: 0 } => a.set(DoneUnread, now),
            Signal::TurnCompleted { .. } => a.set(Busy, now),
            Signal::TurnFailed => {
                a.set(DoneUnread, now);
                a.failed = true;
            }
            Signal::Interrupted => a.set(Idle, now),
        }
        if confirmed {
            self.intent = Intent::Now;
            self.armed = Some(id);
            self.suppressed = false;
            self.stop_grace();
        } else if had_pending && !self.has_pending() {
            self.intent = Intent::Now;
        }
    }

    fn context(&mut self, place: Place, focused: Option<Surface>, visible: Vec<Surface>, out: &mut Vec<Effect>) {
        let (old_place, old_focus) = (self.place, self.focused.take());
        self.place = place;
        self.focused = focused;
        self.visible = visible;
        if let Some(id) = self.active_agent() {
            self.last_active = Some(id);
        }
        if place != old_place {
            if place == Place::Game && self.phase != Phase::ToGame {
                self.acknowledge_all();
            }
            if old_place == Place::Game && !matches!(self.phase, Phase::ToDev { .. }) {
                self.stop_prewarn(out);
                self.suppressed = true;
            }
            self.postpone_jump();
        } else if place == Place::Dev && old_focus != self.focused && old_focus.is_some() {
            self.postpone_jump();
        }
    }

    fn key(&mut self, kind: KeyKind) {
        let now = self.now;
        let focused = self.focused.clone();
        let active = self.active_agent();
        if let Some(a) = self.agents.iter_mut().find(|a| Some(&a.id) == active.as_ref()) {
            match a.state {
                AgentState::DoneUnread => a.set(AgentState::Idle, now),
                AgentState::WaitingApproval if kind != KeyKind::Other => {
                    if a.answer(now) {
                        a.set(AgentState::BusyProvisional, now);
                    }
                }
                _ => {}
            }
        }
        self.typing_until = now + self.settings.composing_ms;
        self.typing_on = focused;
        self.postpone_jump();
    }

    fn command(&mut self, command: Command, out: &mut Vec<Effect>) {
        match command {
            Command::ForceGame => {
                if self.can_start() && self.game && self.place != Place::Game && !self.locked {
                    self.go_game(out);
                }
            }
            Command::ReturnToAgent { agent, pause } => {
                let target = agent
                    .filter(|id| self.agents.iter().any(|a| a.id == *id && a.surface.is_some()))
                    .or_else(|| self.ready().into_iter().next())
                    .or_else(|| self.fallback_agent());
                self.go_dev(target, pause, out);
            }
            Command::NextReady => {
                let ready = self.ready();
                let at = ready.iter().position(|id| Some(id) == self.last_visited.as_ref());
                let next = match at {
                    Some(i) => ready.get((i + 1) % ready.len()).cloned(),
                    None => ready.first().cloned(),
                };
                let target = next.or_else(|| {
                    (self.place == Place::Game).then(|| self.fallback_agent()).flatten()
                });
                self.go_dev(target, true, out);
            }
            Command::Postpone => {
                self.stop_prewarn(out);
                self.snooze_until = self.now + self.settings.postpone_ms;
            }
            Command::MarkRead { agent } => {
                let now = self.now;
                for a in &mut self.agents {
                    if a.state == AgentState::DoneUnread && agent.as_ref().is_none_or(|id| *id == a.id) {
                        a.set(AgentState::Idle, now);
                    }
                }
                if !self.has_pending() {
                    self.intent = Intent::Now;
                }
            }
            Command::CancelGrace => {
                self.stop_grace();
                self.intent = Intent::None;
                self.suppressed = true;
            }
            Command::SetMode { mode } => {
                self.settings.mode = mode;
                self.stop_grace();
                self.intent = Intent::Now;
            }
            Command::SetEnabled { enabled } => {
                if enabled != self.enabled {
                    self.enabled = enabled;
                    self.pause_automation(out);
                }
            }
            Command::ToggleEnabled => {
                self.enabled = !self.enabled;
                self.pause_automation(out);
            }
            Command::SetAgentEnabled { agent, enabled } => {
                if let Some(a) = self.find(&agent) {
                    a.enabled = enabled;
                }
            }
        }
    }

    // ---- Decisiones ----

    fn evaluate_jump(&mut self, out: &mut Vec<Effect>) {
        if !matches!(self.phase, Phase::Idle | Phase::Grace { .. }) {
            return;
        }
        let allowed = self.enabled
            && !self.locked
            && self.game
            && self.place == Place::Dev
            && !self.suppressed
            && self.now >= self.typing_until
            && !self.provisional_in_front();
        let busy = self.agents.iter().any(|a| a.takes_part() && self.confirmed_busy(a));
        let (ready, wait) = match self.settings.mode {
            Mode::Adaptive => {
                let quiet = self.now >= self.last_dev_activity + self.settings.reevaluate_after_idle_ms;
                let due = matches!(self.phase, Phase::Grace { .. })
                    || self.intent == Intent::Now
                    || (self.intent == Intent::AfterQuiet && quiet);
                (busy && due && !self.has_pending(), self.settings.grace_ms)
            }
            Mode::All => {
                let all = self.agents.iter().filter(|a| a.takes_part()).all(|a| self.confirmed_busy(a));
                (busy && all, self.settings.settle_ms)
            }
            Mode::Immediate => {
                let active = self.active_agent().or(self.armed.clone());
                let hit = self.armed.is_some()
                    && active == self.armed
                    && self.agents.iter().any(|a| {
                        Some(&a.id) == self.armed.as_ref() && a.takes_part() && self.confirmed_busy(a)
                    });
                (hit, self.settings.settle_ms)
            }
        };
        match self.phase {
            _ if !(allowed && ready) => {
                if matches!(self.phase, Phase::Grace { .. }) {
                    self.postpone_jump();
                }
            }
            Phase::Grace { until } if self.now >= until => self.go_game(out),
            Phase::Grace { .. } => {}
            _ => self.phase = Phase::Grace { until: self.now + wait },
        }
    }

    fn evaluate_return(&mut self, out: &mut Vec<Effect>) {
        if let Phase::Prewarn { agent, until } = &self.phase {
            let still = self.agents.iter().any(|a| a.id == *agent && a.is_pending());
            if !still {
                self.stop_prewarn(out);
            } else if self.now >= *until {
                let agent = Some(agent.clone());
                self.go_dev(agent, true, out);
                return;
            }
        }
        let watching = self.phase == Phase::Idle
            && self.place == Place::Game
            && self.enabled
            && !self.locked
            && self.now >= self.snooze_until;
        if !watching {
            return;
        }
        let working = self.agents.iter().any(|a| {
            a.takes_part() && (self.confirmed_busy(a) || a.state == AgentState::BusyProvisional)
        });
        let next = self.ready().into_iter().find(|id| {
            let a = self.agents.iter().find(|a| a.id == *id).expect("viene de la lista");
            let waiting = a.state == AgentState::WaitingApproval;
            let stable = !waiting || self.now >= a.since + self.settings.approval_settle_ms;
            let wanted = self.settings.return_policy == ReturnPolicy::First
                || !working
                || (waiting && self.settings.approval_always_interrupts);
            !a.notified && stable && wanted
        });
        if let Some(agent) = next {
            if self.prewarn() == 0 {
                self.go_dev(Some(agent), true, out);
            } else {
                let until = self.now + self.prewarn();
                self.phase = Phase::Prewarn { agent: agent.clone(), until };
                out.push(Effect::Prewarn { agent });
            }
        }
    }

    fn go_game(&mut self, out: &mut Vec<Effect>) {
        // Marcar ahora y no al llegar: lo que termine durante el cambio sí debe avisar.
        self.acknowledge_all();
        self.phase = Phase::ToGame;
        self.intent = Intent::None;
        self.armed = None;
        out.push(Effect::ToGame);
    }

    fn go_dev(&mut self, agent: Option<AgentId>, pause: bool, out: &mut Vec<Effect>) {
        let Some(agent) = agent.filter(|_| self.can_start() && !self.locked) else { return };
        let expected = self.agents.iter().any(|a| a.id == agent && a.is_pending());
        self.last_visited = Some(agent.clone());
        self.phase = Phase::ToDev { agent: agent.clone(), expected };
        out.push(Effect::ToDev { agent, from_game: self.place == Place::Game, pause });
    }

    // ---- Apoyo ----

    fn can_start(&self) -> bool {
        !matches!(self.phase, Phase::ToGame | Phase::ToDev { .. })
    }

    fn stop_grace(&mut self) {
        if matches!(self.phase, Phase::Grace { .. }) {
            self.phase = Phase::Idle;
        }
    }

    fn postpone_jump(&mut self) {
        self.last_dev_activity = self.now;
        if matches!(self.phase, Phase::Grace { .. }) || self.intent == Intent::Now {
            self.stop_grace();
            self.intent = Intent::AfterQuiet;
        }
    }

    fn stop_prewarn(&mut self, out: &mut Vec<Effect>) {
        if matches!(self.phase, Phase::Prewarn { .. }) {
            self.phase = Phase::Idle;
            out.push(Effect::PrewarnCancelled);
        }
    }

    /// Al bloquear, desbloquear, pausar o reanudar: nada se mueve hasta una transición nueva.
    fn pause_automation(&mut self, out: &mut Vec<Effect>) {
        self.stop_prewarn(out);
        self.stop_grace();
        self.acknowledge_all();
        self.suppressed = true;
    }

    fn acknowledge_all(&mut self) {
        self.agents.iter_mut().filter(|a| a.is_pending()).for_each(|a| a.notified = true);
    }

    fn find(&mut self, id: &AgentId) -> Option<&mut Agent> {
        self.agents.iter_mut().find(|a| a.id == *id)
    }

    /// Agente que el usuario tiene delante.
    pub fn active_agent(&self) -> Option<AgentId> {
        self.shown_on(self.focused.as_ref()?).map(|a| a.id.clone())
    }

    /// Agente que se ve en una superficie. Una ventana de escritorio puede alojar varias
    /// conversaciones: se supone visible la última con la que se trató, y si no se sabe, ninguna.
    fn shown_on(&self, surface: &Surface) -> Option<&Agent> {
        let mut here = self.agents.iter().filter(|a| a.surface.as_ref() == Some(surface));
        let first = here.next()?;
        let Some(second) = here.next() else { return Some(first) };
        [first, second].into_iter().chain(here).filter(|a| a.shown_at > 0).max_by_key(|a| a.shown_at)
    }

    fn fallback_agent(&self) -> Option<AgentId> {
        let located = |id: &&AgentId| self.agents.iter().any(|a| a.id == **id && a.surface.is_some());
        self.last_active
            .as_ref()
            .filter(located)
            .cloned()
            .or_else(|| self.agents.iter().rfind(|a| a.surface.is_some()).map(|a| a.id.clone()))
    }

    fn stale(&self, a: &Agent) -> bool {
        a.state == AgentState::Busy && self.now >= a.last_event + self.settings.stale_ms
    }

    fn confirmed_busy(&self, a: &Agent) -> bool {
        a.state == AgentState::Busy && !self.stale(a)
    }

    fn has_pending(&self) -> bool {
        self.agents.iter().any(|a| a.takes_part() && a.is_pending())
    }

    fn provisional_in_front(&self) -> bool {
        self.focused.is_some()
            && self
                .agents
                .iter()
                .any(|a| a.state == AgentState::BusyProvisional && a.surface == self.focused)
    }

    /// Permisos primero, después terminados; en cada grupo, por orden de llegada.
    fn ready(&self) -> Vec<AgentId> {
        let mut v: Vec<&Agent> = self.agents.iter().filter(|a| a.takes_part() && a.is_pending()).collect();
        v.sort_by_key(|a| (a.state != AgentState::WaitingApproval, a.since));
        v.into_iter().map(|a| a.id.clone()).collect()
    }

    fn reading(&self, a: &Agent) -> bool {
        self.place == Place::Dev
            && !self.locked
            && a.state == AgentState::DoneUnread
            && a.surface.as_ref().is_some_and(|s| {
                self.visible.contains(s) && self.shown_on(s).is_some_and(|shown| shown.id == a.id)
            })
    }

    /// Suma el tiempo transcurrido desde el último evento, solo mientras el usuario seguía activo.
    fn credit_reading(&mut self, now: Ms) {
        let until = now.min(self.last_input + self.settings.user_active_ms);
        let credit = until.saturating_sub(self.now);
        let had_pending = self.has_pending();
        for i in 0..self.agents.len() {
            if self.reading(&self.agents[i]) {
                let a = &mut self.agents[i];
                a.read_ms += credit;
                if a.read_ms >= self.settings.visible_read_ms {
                    a.set(AgentState::Idle, now);
                }
            }
        }
        if had_pending && !self.has_pending() {
            self.intent = Intent::Now;
        }
    }

    /// Próximo instante en que podría cambiar algo sin eventos nuevos.
    pub fn next_deadline(&self) -> Option<Ms> {
        let s = &self.settings;
        let mut t = vec![self.typing_until, self.snooze_until];
        match self.phase {
            Phase::Grace { until } | Phase::Prewarn { until, .. } => t.push(until),
            _ => {}
        }
        if self.intent == Intent::AfterQuiet {
            t.push(self.last_dev_activity + s.reevaluate_after_idle_ms);
        }
        for a in &self.agents {
            match a.state {
                AgentState::WaitingApproval => t.push(a.since + s.approval_settle_ms),
                AgentState::Busy => t.push(a.last_event + s.stale_ms),
                AgentState::DoneUnread if self.reading(a) => {
                    let done = self.now + s.visible_read_ms.saturating_sub(a.read_ms);
                    if done <= self.last_input + s.user_active_ms {
                        t.push(done);
                    }
                }
                _ => {}
            }
        }
        t.into_iter().filter(|&d| d > self.now).min()
    }

    pub fn snapshot(&self) -> Snapshot {
        let composing = |a: &Agent| {
            self.now < self.typing_until && a.surface.is_some() && a.surface == self.typing_on
        };
        Snapshot {
            enabled: self.enabled,
            locked: self.locked,
            mode: self.settings.mode,
            place: self.place,
            game_available: self.game,
            phase: self.phase.clone(),
            agents: self
                .agents
                .iter()
                .map(|a| AgentView {
                    id: a.id.clone(),
                    layer: a.layer,
                    state: a.state,
                    since: a.since,
                    composing: composing(a),
                    enabled: a.enabled,
                    located: a.surface.is_some(),
                    on_target: a.on_target,
                    failed: a.failed,
                    stale: self.stale(a),
                })
                .collect(),
            ready: self.ready(),
        }
    }
}
