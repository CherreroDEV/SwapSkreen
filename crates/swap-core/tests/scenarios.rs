//! Escenarios de §5 y §9 con reloj falso.
use swap_core::AgentState::*;
use swap_core::*;

const T0: Ms = 1_000_000;

struct Sim {
    e: Engine,
    now: Ms,
    log: Vec<(Ms, Effect)>,
}

fn id(n: &str) -> AgentId {
    AgentId(n.into())
}
fn at(n: &str) -> Surface {
    Surface(format!("panel-{n}"))
}

impl Sim {
    /// Agentes A y B en dos paneles visibles de la misma pestaña; el usuario está en A.
    fn new(settings: Settings) -> Sim {
        let mut s = Sim { e: Engine::new(settings, T0), now: T0, log: vec![] };
        s.ev(Event::GameAvailable(true));
        for n in ["A", "B"] {
            s.sig(n, Signal::SessionStarted);
            s.ev(Event::Bound { agent: id(n), surface: at(n) });
        }
        s.focus("A");
        s
    }
    fn default() -> Sim {
        Sim::new(Settings::default())
    }
    fn mode(mode: Mode) -> Sim {
        Sim::new(Settings { mode, ..Settings::default() })
    }

    /// Avanza `ms` procesando los plazos intermedios, como hará la aplicación.
    fn wait(&mut self, ms: Ms) {
        let end = self.now + ms;
        while let Some(d) = self.e.next_deadline().filter(|&d| d <= end) {
            self.now = d;
            self.ev(Event::Tick);
        }
        self.now = end;
        self.ev(Event::Tick);
    }
    fn ev(&mut self, e: Event) {
        let fx = self.e.handle(self.now, e);
        self.log.extend(fx.into_iter().map(|f| (self.now - T0, f)));
    }
    fn sig(&mut self, n: &str, signal: Signal) {
        self.ev(Event::Signal { agent: id(n), layer: Layer::Hooks, sent_at: self.now, signal });
    }
    fn input(&mut self) {
        self.ev(Event::UserInput { at: self.now });
    }
    fn key(&mut self, k: KeyKind) {
        self.input();
        self.ev(Event::Key(k));
    }
    fn prompt(&mut self, n: &str) {
        self.key(KeyKind::Enter);
        self.sig(n, Signal::PromptSubmitted);
    }
    fn done(&mut self, n: &str) {
        self.sig(n, Signal::TurnCompleted { background_agents: 0 });
    }
    fn ask(&mut self, n: &str, r: &str) {
        self.sig(n, Signal::NeedsApproval { request: Some(r.into()) });
    }
    fn tool(&mut self, n: &str, r: &str, started_at: Option<Ms>) {
        self.sig(n, Signal::ToolFinished { request: Some(r.into()), started_at });
    }
    fn cmd(&mut self, c: Command) {
        self.input();
        self.ev(Event::Command(c));
    }
    fn focus(&mut self, n: &str) {
        self.ev(Event::Context { place: Place::Dev, focused: Some(at(n)), visible: vec![at("A"), at("B")] });
    }
    fn place(&mut self, place: Place) {
        self.ev(Event::Context { place, focused: None, visible: vec![] });
    }
    /// Windows completa el último cambio pedido.
    fn complete(&mut self) {
        match self.last() {
            Some(Effect::ToGame) => self.place(Place::Game),
            Some(Effect::ToDev { agent, .. }) => self.focus(&agent.0.clone()),
            other => panic!("no hay cambio en curso: {other:?}"),
        }
        self.ev(Event::SwitchDone { ok: true });
    }
    fn last(&self) -> Option<&Effect> {
        self.log.last().map(|l| &l.1)
    }
    fn state(&self, n: &str) -> AgentState {
        self.e.snapshot().agents.iter().find(|a| a.id == id(n)).unwrap().state
    }
    fn jumps(&self) -> usize {
        self.log.iter().filter(|l| l.1 == Effect::ToGame).count()
    }
    fn returns(&self) -> Vec<&str> {
        self.log
            .iter()
            .filter_map(|l| if let Effect::ToDev { agent, .. } = &l.1 { Some(agent.0.as_str()) } else { None })
            .collect()
    }
    fn in_grace(&self) -> bool {
        matches!(self.e.snapshot().phase, Phase::Grace { .. })
    }
    /// A y B ocupados y el usuario ya en el juego.
    fn playing(settings: Settings) -> Sim {
        let mut s = Sim::new(settings);
        s.prompt("A");
        s.focus("B");
        s.prompt("B");
        s.wait(3_000);
        s.complete();
        assert_eq!(s.jumps(), 1);
        s
    }
}

// ---- Modo Adaptativo ----

#[test]
fn single_agent_jumps_after_grace() {
    let mut s = Sim::default();
    s.prompt("A");
    assert!(s.in_grace());
    s.wait(2_999);
    assert_eq!(s.jumps(), 0);
    s.wait(1);
    assert_eq!(s.log, vec![(3_000, Effect::ToGame)]);
}

#[test]
fn grace_length_is_configurable() {
    let mut s = Sim::new(Settings { grace_ms: 500, ..Settings::default() });
    s.prompt("A");
    s.wait(500);
    assert_eq!(s.jumps(), 1);
}

#[test]
fn spec_example_with_two_agents() {
    let mut s = Sim::default();
    s.prompt("A");
    s.wait(1_400);
    s.focus("B");
    s.key(KeyKind::Other);
    assert!(!s.in_grace());
    assert!(s.e.snapshot().agents[1].composing);
    for _ in 0..7 {
        s.wait(1_000);
        s.key(KeyKind::Other);
    }
    s.wait(600);
    s.prompt("B"); // t = 9,0
    s.wait(2_999);
    assert_eq!(s.jumps(), 0);
    s.wait(1);
    assert_eq!(s.log, vec![(12_000, Effect::ToGame)]);
}

#[test]
fn moving_to_second_agent_postpones() {
    let mut s = Sim::default();
    s.prompt("A");
    s.wait(1_000);
    s.focus("B");
    assert!(!s.in_grace());
}

#[test]
fn pointer_over_second_agent_postpones_but_not_over_the_same() {
    let mut s = Sim::default();
    s.prompt("A");
    s.ev(Event::Pointer { over: Some(at("A")) });
    assert!(s.in_grace());
    s.ev(Event::Pointer { over: Some(at("B")) });
    assert!(!s.in_grace());
}

#[test]
fn postponed_jump_comes_back_after_quiet_time() {
    let mut s = Sim::default();
    s.prompt("A");
    s.wait(1_000);
    s.focus("B"); // mira B y no hace nada
    s.wait(8_000);
    assert!(s.in_grace());
    s.wait(3_000);
    assert_eq!(s.log, vec![(12_000, Effect::ToGame)]);
}

#[test]
fn queueing_a_message_to_a_busy_agent_blocks_the_jump() {
    let mut s = Sim::default();
    s.prompt("A");
    s.wait(1_000);
    for _ in 0..10 {
        s.key(KeyKind::Other);
        s.wait(1_000);
    }
    assert_eq!(s.jumps(), 0);
}

#[test]
fn cancel_holds_until_next_prompt() {
    let mut s = Sim::default();
    s.prompt("A");
    s.cmd(Command::CancelGrace);
    s.wait(60_000);
    assert_eq!(s.jumps(), 0);
    s.focus("B");
    s.prompt("B");
    s.wait(3_000);
    assert_eq!(s.jumps(), 1);
}

#[test]
fn unlocated_agent_moves_nothing() {
    let mut s = Sim::default();
    s.sig("C", Signal::PromptSubmitted);
    s.wait(60_000);
    assert_eq!(s.jumps(), 0);
}

// ---- Modos Todos e Inmediato ----

#[test]
fn all_mode_waits_for_everyone() {
    let mut s = Sim::mode(Mode::All);
    s.prompt("A");
    s.wait(60_000);
    assert_eq!(s.jumps(), 0);
    s.focus("B");
    s.prompt("B");
    s.wait(399);
    assert_eq!(s.jumps(), 0);
    s.wait(1);
    assert_eq!(s.jumps(), 1);
}

#[test]
fn all_mode_ignores_disabled_and_dead_agents() {
    let mut s = Sim::mode(Mode::All);
    s.cmd(Command::SetAgentEnabled { agent: id("B"), enabled: false });
    s.prompt("A");
    s.wait(400);
    assert_eq!(s.jumps(), 1);

    let mut s = Sim::mode(Mode::All);
    s.prompt("A");
    s.sig("B", Signal::SessionEnded);
    s.wait(400);
    assert_eq!(s.jumps(), 1);
}

#[test]
fn all_mode_does_not_count_provisional() {
    let mut s = Sim::mode(Mode::All);
    s.prompt("B");
    s.ask("A", "r1");
    s.key(KeyKind::Answer);
    assert_eq!(s.state("A"), BusyProvisional);
    s.wait(60_000);
    assert_eq!(s.jumps(), 0);
}

#[test]
fn immediate_mode_uses_only_the_active_agent() {
    let mut s = Sim::mode(Mode::Immediate);
    s.done("B"); // pendiente en otro panel: no estorba
    s.prompt("A");
    s.wait(399);
    assert_eq!(s.jumps(), 0);
    s.wait(1);
    assert_eq!(s.jumps(), 1);
}

#[test]
fn immediate_mode_ignores_a_prompt_that_bounces() {
    let mut s = Sim::mode(Mode::Immediate);
    s.prompt("A");
    s.wait(200);
    s.sig("A", Signal::Interrupted);
    s.wait(60_000);
    assert_eq!(s.jumps(), 0);
}

// ---- Permisos y BUSY provisional ----

#[test]
fn provisional_busy_never_jumps() {
    for mode in [Mode::Adaptive, Mode::All, Mode::Immediate] {
        let mut s = Sim::mode(mode);
        s.sig("B", Signal::SessionEnded);
        s.prompt("A");
        s.wait(300);
        s.ask("A", "r1");
        s.key(KeyKind::Answer);
        assert_eq!(s.state("A"), BusyProvisional);
        s.wait(20 * 60_000);
        assert_eq!(s.jumps(), 0, "{mode:?}");
        s.cmd(Command::ForceGame);
        assert_eq!(s.jumps(), 1, "{mode:?}");
    }
}

#[test]
fn hook_confirms_provisional_and_starts_full_grace() {
    let mut s = Sim::default();
    s.prompt("A");
    s.wait(300);
    s.ask("A", "r1");
    s.key(KeyKind::Enter);
    s.wait(10_000);
    s.tool("A", "r1", None);
    assert_eq!(s.state("A"), Busy);
    s.wait(2_999);
    assert_eq!(s.jumps(), 0);
    s.wait(1);
    assert_eq!(s.jumps(), 1);
}

#[test]
fn parallel_tool_does_not_confirm_but_a_later_one_does() {
    let mut s = Sim::default();
    s.prompt("A");
    let before = s.now;
    s.wait(300);
    s.ask("A", "r1");
    s.key(KeyKind::Answer);
    s.wait(1_000);
    s.tool("A", "otra", Some(before));
    assert_eq!(s.state("A"), BusyProvisional);
    s.tool("A", "otra", None);
    assert_eq!(s.state("A"), BusyProvisional);
    s.tool("A", "siguiente", Some(s.now - 100));
    assert_eq!(s.state("A"), Busy);
}

#[test]
fn provisional_in_front_blocks_other_agents_jump() {
    let mut s = Sim::default();
    s.focus("B");
    s.prompt("B");
    s.wait(100);
    s.focus("A");
    s.ask("A", "r1");
    s.key(KeyKind::Answer); // rechaza y se para a pensar
    s.wait(60_000);
    assert_eq!(s.jumps(), 0);
    s.focus("B"); // deja A y no toca nada más
    s.wait(11_000);
    assert_eq!(s.jumps(), 1);
}

#[test]
fn rejecting_with_escape_goes_idle() {
    let mut s = Sim::default();
    s.ask("A", "r1");
    s.key(KeyKind::Other);
    assert_eq!(s.state("A"), WaitingApproval);
    s.sig("A", Signal::Interrupted);
    assert_eq!(s.state("A"), Idle);
}

#[test]
fn two_requests_need_two_answers() {
    let mut s = Sim::default();
    s.ask("A", "r1");
    s.ask("A", "r2");
    s.wait(1_000);
    s.key(KeyKind::Answer);
    s.wait(50);
    s.key(KeyKind::Enter); // «1» + Enter: una sola respuesta
    assert_eq!(s.state("A"), WaitingApproval);
    s.wait(1_000);
    s.key(KeyKind::Answer);
    assert_eq!(s.state("A"), BusyProvisional);
}

#[test]
fn finishing_another_tool_does_not_grant_the_permission() {
    let mut s = Sim::default();
    s.ask("A", "r1");
    s.tool("A", "otra", None);
    assert_eq!(s.state("A"), WaitingApproval);
    s.tool("A", "r1", None);
    assert_eq!(s.state("A"), Busy);
}

#[test]
fn late_generic_notice_does_not_need_an_extra_answer() {
    let mut s = Sim::default();
    s.ask("A", "r1");
    s.sig("A", Signal::NeedsApproval { request: None });
    s.wait(1_000);
    s.key(KeyKind::Answer);
    assert_eq!(s.state("A"), BusyProvisional);
}

// ---- Interrupciones, errores y orden ----

#[test]
fn escape_during_grace_cancels_the_jump() {
    let mut s = Sim::default();
    s.prompt("A");
    s.wait(1_000);
    s.sig("A", Signal::Interrupted);
    assert!(!s.in_grace());
    s.wait(60_000);
    assert_eq!((s.jumps(), s.state("A")), (0, Idle));
}

#[test]
fn late_events_are_ignored() {
    let mut s = Sim::default();
    s.prompt("A");
    let old = s.now;
    s.wait(100);
    s.done("A");
    s.ev(Event::Signal { agent: id("A"), layer: Layer::Hooks, sent_at: old, signal: Signal::PromptSubmitted });
    assert_eq!(s.state("A"), DoneUnread);
}

#[test]
fn background_agents_keep_it_busy() {
    let mut s = Sim::playing(Settings::default());
    s.sig("A", Signal::TurnCompleted { background_agents: 2 });
    s.wait(10_000);
    assert_eq!((s.state("A"), s.returns().len()), (Busy, 0));
    s.done("A");
    s.wait(1_500);
    assert_eq!(s.returns(), ["A"]);
}

#[test]
fn failure_counts_as_finished() {
    let mut s = Sim::playing(Settings::default());
    s.sig("A", Signal::TurnFailed);
    s.wait(1_500);
    assert_eq!(s.returns(), ["A"]);
    assert!(s.e.snapshot().agents[0].failed);
}

#[test]
fn silent_agent_stops_counting_without_returning() {
    let mut s = Sim::playing(Settings { return_policy: ReturnPolicy::All, ..Settings::default() });
    s.wait(60_000);
    s.done("A");
    s.wait(28 * 60_000);
    assert_eq!(s.returns().len(), 0);
    s.wait(3 * 60_000); // B lleva más de 30 min callado
    assert_eq!(s.returns(), ["A"]);
}

// ---- Lectura en paneles divididos ----

/// A terminado y visible, B ocupado, usuario en el panel B.
fn reading() -> Sim {
    let mut s = Sim::default();
    s.focus("B");
    s.prompt("B");
    s.done("A");
    s
}

#[test]
fn unread_agent_blocks_until_read_then_full_grace() {
    let mut s = reading();
    s.wait(14_999);
    assert_eq!((s.state("A"), s.jumps()), (DoneUnread, 0));
    s.wait(1);
    assert_eq!((s.state("A"), s.in_grace()), (Idle, true));
    s.wait(3_000);
    assert_eq!(s.log, vec![(18_000, Effect::ToGame)]);
}

#[test]
fn read_time_is_configurable() {
    let mut s = Sim::new(Settings { visible_read_ms: 4_000, ..Settings::default() });
    s.done("A");
    s.wait(4_000);
    assert_eq!(s.state("A"), Idle);
}

#[test]
fn scrolling_the_panel_restarts_the_count() {
    let mut s = reading();
    s.wait(10_000);
    s.input();
    s.ev(Event::Pointer { over: Some(at("A")) });
    s.wait(14_999);
    assert_eq!(s.state("A"), DoneUnread);
    s.wait(1);
    assert_eq!(s.state("A"), Idle);
}

#[test]
fn reading_stops_while_away_and_resumes() {
    let mut s = reading();
    s.wait(10_000);
    s.place(Place::Away);
    s.input();
    s.wait(120_000);
    assert_eq!(s.state("A"), DoneUnread);
    s.input();
    s.focus("B");
    s.wait(4_999);
    assert_eq!(s.state("A"), DoneUnread);
    s.wait(1);
    assert_eq!(s.state("A"), Idle);
}

#[test]
fn reading_stops_when_the_user_is_inactive() {
    let mut s = Sim::new(Settings { user_active_ms: 6_000, ..Settings::default() });
    s.input();
    s.done("A");
    s.wait(10 * 60_000); // 6 s contados y luego nadie delante
    assert_eq!(s.state("A"), DoneUnread);
    s.input();
    s.wait(5_000);
    s.input();
    s.wait(3_999);
    assert_eq!(s.state("A"), DoneUnread);
    s.wait(1);
    assert_eq!(s.state("A"), Idle);
}

#[test]
fn hidden_tab_is_never_read_by_time() {
    let mut s = Sim::default();
    s.done("A");
    s.ev(Event::Context { place: Place::Dev, focused: Some(at("B")), visible: vec![at("B")] });
    for _ in 0..20 {
        s.input();
        s.wait(30_000);
    }
    assert_eq!(s.state("A"), DoneUnread);
}

#[test]
fn typing_in_the_panel_reads_it() {
    let mut s = Sim::default();
    s.done("A");
    s.key(KeyKind::Other);
    assert_eq!(s.state("A"), Idle);
}

#[test]
fn mark_read_frees_the_jump_but_not_permissions() {
    let mut s = reading();
    s.cmd(Command::MarkRead { agent: None });
    assert_eq!(s.state("A"), Idle);
    s.wait(3_000);
    assert_eq!(s.jumps(), 1);

    let mut s = reading();
    s.ask("A", "r1");
    s.cmd(Command::MarkRead { agent: None });
    s.wait(60_000);
    assert_eq!((s.state("A"), s.jumps()), (WaitingApproval, 0));
}

// ---- Regreso y cola ----

#[test]
fn first_finished_brings_back_after_warning() {
    let mut s = Sim::playing(Settings::default());
    s.wait(1_000);
    s.done("B");
    assert_eq!(s.last(), Some(&Effect::Prewarn { agent: id("B") }));
    s.wait(1_499);
    assert_eq!(s.returns().len(), 0);
    s.wait(1);
    assert_eq!(s.last(), Some(&Effect::ToDev { agent: id("B"), from_game: true, pause: true }));
}

#[test]
fn return_when_all_finish() {
    let mut s = Sim::playing(Settings { return_policy: ReturnPolicy::All, ..Settings::default() });
    s.done("A");
    s.wait(60_000);
    assert_eq!(s.returns().len(), 0);
    s.done("B");
    s.wait(1_500);
    assert_eq!(s.returns(), ["A"]);
}

#[test]
fn approval_priority_is_configurable() {
    let all = Settings { return_policy: ReturnPolicy::All, ..Settings::default() };
    let mut s = Sim::playing(all.clone());
    s.ask("A", "r1");
    s.wait(1_800);
    assert_eq!(s.returns(), ["A"]);

    let mut s = Sim::playing(Settings { approval_always_interrupts: false, ..all });
    s.ask("A", "r1");
    s.wait(60_000);
    assert_eq!(s.returns().len(), 0);
    s.done("B");
    s.wait(1_500);
    assert_eq!(s.returns(), ["A"]);
}

#[test]
fn permission_that_resolves_itself_does_not_interrupt() {
    let mut s = Sim::playing(Settings::default());
    s.ask("A", "r1");
    s.wait(200);
    s.tool("A", "r1", None);
    s.wait(10_000);
    assert_eq!(s.log.len(), 1);
}

#[test]
fn queue_puts_permissions_first_and_cycles() {
    let mut s = Sim::default();
    s.sig("C", Signal::SessionStarted);
    s.ev(Event::Bound { agent: id("C"), surface: at("C") });
    s.done("A");
    s.wait(10);
    s.done("B");
    s.wait(10);
    s.ask("C", "r1");
    assert_eq!(s.e.snapshot().ready, [id("C"), id("A"), id("B")]);
    for _ in 0..4 {
        s.cmd(Command::NextReady);
        s.complete();
    }
    assert_eq!(s.returns(), ["C", "A", "B", "C"]);
}

#[test]
fn postpone_delays_thirty_seconds() {
    let mut s = Sim::playing(Settings::default());
    s.done("A");
    s.wait(500);
    s.cmd(Command::Postpone);
    assert_eq!(s.last(), Some(&Effect::PrewarnCancelled));
    s.wait(31_499);
    assert_eq!(s.returns().len(), 0);
    s.wait(1);
    assert_eq!(s.returns(), ["A"]);
}

#[test]
fn return_without_pause_during_warning() {
    let mut s = Sim::playing(Settings::default());
    s.done("A");
    s.cmd(Command::ReturnToAgent { agent: None, pause: false });
    assert_eq!(s.last(), Some(&Effect::ToDev { agent: id("A"), from_game: true, pause: false }));
}

#[test]
fn forced_jump_with_pending_agent_does_not_bounce() {
    let mut s = Sim::default();
    s.done("A");
    s.cmd(Command::ForceGame);
    s.complete();
    s.wait(10 * 60_000);
    assert_eq!(s.returns().len(), 0);
    s.done("B");
    s.wait(1_500);
    assert_eq!(s.returns().len(), 1);
}

#[test]
fn finishing_while_jumping_is_not_lost() {
    let mut s = Sim::default();
    s.prompt("A");
    s.wait(3_000);
    s.done("A"); // el cambio al juego está en curso
    s.complete();
    s.wait(1_500);
    assert_eq!(s.returns(), ["A"]);
}

#[test]
fn after_return_goes_back_to_game_once_read() {
    let mut s = Sim::playing(Settings::default());
    s.done("A");
    s.wait(1_500);
    s.input();
    s.complete();
    s.wait(14_999);
    assert_eq!(s.jumps(), 1);
    s.wait(3_001); // leído, gracia, y B sigue ocupado
    assert_eq!(s.jumps(), 2);
}

// ---- El usuario manda ----

#[test]
fn manual_return_is_not_fought() {
    let mut s = Sim::playing(Settings::default());
    s.focus("A"); // Alt+Tab del juego a la terminal
    s.wait(10 * 60_000);
    assert_eq!(s.jumps(), 1);

    let mut s = Sim::playing(Settings::default());
    s.cmd(Command::NextReady); // vuelve por atajo sin nada listo
    s.complete();
    s.wait(10 * 60_000);
    assert_eq!(s.jumps(), 1);
}

#[test]
fn elsewhere_nothing_moves() {
    let mut s = Sim::playing(Settings::default());
    s.place(Place::Away);
    s.done("A");
    s.wait(60_000);
    assert_eq!(s.returns().len(), 0);
    s.place(Place::Game); // vuelve a jugar sabiendo que hay uno listo
    s.wait(60_000);
    assert_eq!(s.returns().len(), 0);
}

#[test]
fn leaving_during_warning_cancels_it() {
    let mut s = Sim::playing(Settings::default());
    s.done("A");
    s.place(Place::Away);
    s.wait(10_000);
    assert_eq!(s.last(), Some(&Effect::PrewarnCancelled));
}

#[test]
fn going_elsewhere_during_grace_cancels_it() {
    let mut s = Sim::default();
    s.prompt("A");
    s.place(Place::Away);
    s.wait(60_000);
    assert_eq!(s.jumps(), 0);
}

#[test]
fn disabled_automation_moves_nothing_but_hotkeys_work() {
    let mut s = Sim::default();
    s.cmd(Command::ToggleEnabled);
    s.prompt("A");
    s.wait(60_000);
    assert_eq!(s.jumps(), 0);
    s.cmd(Command::ForceGame);
    s.complete();
    s.done("A");
    s.wait(60_000);
    assert_eq!((s.jumps(), s.returns().len()), (1, 0));
}

// ---- Sistema ----

#[test]
fn locked_session_freezes_everything() {
    let mut s = Sim::playing(Settings::default());
    s.ev(Event::Locked(true));
    s.done("A");
    s.wait(60_000);
    s.ev(Event::Locked(false));
    s.wait(60_000);
    assert_eq!(s.returns().len(), 0);
    s.done("B");
    s.wait(1_500);
    assert_eq!(s.returns().len(), 1);
}

#[test]
fn closed_game_cancels_and_blocks_jumps() {
    let mut s = Sim::default();
    s.prompt("A");
    s.ev(Event::GameAvailable(false));
    s.wait(60_000);
    s.cmd(Command::ForceGame);
    assert_eq!(s.jumps(), 0);
}

#[test]
fn failed_switches_are_not_retried() {
    let mut s = Sim::default();
    s.prompt("A");
    s.wait(3_000);
    s.ev(Event::SwitchDone { ok: false });
    s.wait(60_000);
    assert_eq!(s.jumps(), 1);

    let mut s = Sim::playing(Settings::default());
    s.done("A");
    s.wait(1_500);
    s.ev(Event::SwitchDone { ok: false });
    s.wait(60_000);
    assert_eq!(s.returns().len(), 1);
}

#[test]
fn events_during_a_switch_never_start_another() {
    let mut s = Sim::playing(Settings::default());
    s.done("A");
    s.wait(1_500);
    s.done("B");
    s.cmd(Command::NextReady);
    s.cmd(Command::ForceGame);
    s.wait(5_000);
    assert_eq!(s.returns().len(), 1);
    assert_eq!(s.jumps(), 1);
}

// ---- Reglas que otra condición podría tapar (halladas rompiendo el motor a propósito) ----

#[test]
fn provisional_agent_behind_does_not_jump_either() {
    for mode in [Mode::Adaptive, Mode::All, Mode::Immediate] {
        let mut s = Sim::mode(mode);
        s.cmd(Command::SetAgentEnabled { agent: id("B"), enabled: false });
        s.ask("A", "r1");
        s.key(KeyKind::Answer);
        s.focus("B"); // A ya no está en la superficie activa
        s.wait(20 * 60_000);
        assert_eq!((s.state("A"), s.jumps()), (BusyProvisional, 0), "{mode:?}");
    }
}

#[test]
fn terminal_visible_behind_another_app_is_not_read() {
    let mut s = Sim::default();
    s.done("A");
    s.ev(Event::Context { place: Place::Away, focused: None, visible: vec![at("A"), at("B")] });
    for _ in 0..10 {
        s.input();
        s.wait(10_000);
    }
    assert_eq!(s.state("A"), DoneUnread);
}

#[test]
fn manual_return_is_not_fought_in_all_mode() {
    let mut s = Sim::playing(Settings { mode: Mode::All, ..Settings::default() });
    s.focus("A");
    s.wait(10 * 60_000);
    assert_eq!(s.jumps(), 1);
}

#[test]
fn typing_blocks_every_mode() {
    for mode in [Mode::Adaptive, Mode::All, Mode::Immediate] {
        let mut s = Sim::mode(mode);
        s.sig("B", Signal::SessionEnded);
        s.prompt("A");
        for _ in 0..20 {
            s.wait(300);
            s.key(KeyKind::Other);
        }
        s.wait(4_999);
        assert_eq!(s.jumps(), 0, "{mode:?}");
    }
}

#[test]
fn prompt_while_locked_does_not_jump() {
    let mut s = Sim::default();
    s.ev(Event::Locked(true));
    s.sig("A", Signal::PromptSubmitted); // p. ej. una tarea programada
    s.wait(60_000);
    assert_eq!(s.jumps(), 0);
}

// ---- Aplicaciones de escritorio ----

/// Dos conversaciones en una sola ventana, como Claude Desktop.
fn desktop() -> Sim {
    let mut s = Sim::default();
    for n in ["A", "B"] {
        s.ev(Event::Bound { agent: id(n), surface: at("ventana") });
    }
    s.ev(Event::Context { place: Place::Dev, focused: Some(at("ventana")), visible: vec![at("ventana")] });
    s
}

#[test]
fn shared_window_reads_only_the_conversation_in_view() {
    let mut s = desktop();
    s.prompt("A");
    s.wait(100);
    s.done("B"); // otra conversación, que no se ve
    s.done("A");
    s.input();
    s.wait(15_000);
    assert_eq!((s.state("A"), s.state("B")), (Idle, DoneUnread));
    s.key(KeyKind::Other);
    assert_eq!(s.state("B"), DoneUnread);
    s.cmd(Command::MarkRead { agent: Some(id("B")) });
    assert_eq!(s.state("B"), Idle);
}

#[test]
fn typing_in_a_shared_window_does_not_answer_for_another() {
    let mut s = desktop();
    s.prompt("A");
    s.ask("B", "r1");
    s.key(KeyKind::Enter);
    assert_eq!(s.state("B"), WaitingApproval);
}

#[test]
fn unknown_conversation_in_view_reads_nothing() {
    let mut s = desktop();
    s.done("A");
    s.done("B");
    s.input();
    s.wait(30_000);
    assert_eq!((s.state("A"), s.state("B")), (DoneUnread, DoneUnread));
}

#[test]
fn permission_accepted_with_the_mouse_resumes_with_the_hook() {
    let mut s = desktop();
    s.prompt("A");
    s.wait(300);
    s.ask("A", "r1");
    s.wait(20_000);
    assert_eq!(s.jumps(), 0);
    s.tool("A", "r1", None);
    s.wait(3_000);
    assert_eq!(s.jumps(), 1);
}

#[test]
fn agent_on_the_other_monitor_moves_nothing() {
    let mut s = Sim::playing(Settings::default());
    s.ev(Event::OnTarget { agent: id("A"), yes: false });
    s.done("A");
    s.wait(60_000);
    assert_eq!((s.returns().len(), s.state("A")), (0, DoneUnread));
    s.done("B");
    s.wait(1_500);
    assert_eq!(s.returns(), ["B"]);

    let mut s = Sim::mode(Mode::All);
    s.ev(Event::OnTarget { agent: id("B"), yes: false });
    s.prompt("A");
    s.wait(400);
    assert_eq!(s.jumps(), 1);
}

#[test]
fn agent_already_working_shows_busy_without_jumping() {
    let mut s = Sim::default();
    s.tool("C", "x", None);
    s.ev(Event::Bound { agent: id("C"), surface: at("C") });
    assert_eq!(s.state("C"), Busy);
    s.wait(60_000);
    assert_eq!(s.jumps(), 0);
    s.done("C");
    s.wait(5_000);
    s.tool("C", "y", Some(s.now - 100)); // se reanuda solo
    assert_eq!(s.state("C"), Busy);
}

#[test]
fn late_tool_after_escape_does_not_revive_the_agent() {
    let mut s = Sim::default();
    s.prompt("A");
    let before = s.now;
    s.wait(500);
    s.sig("A", Signal::Interrupted);
    s.wait(100);
    s.tool("A", "x", Some(before));
    assert_eq!(s.state("A"), Idle);
}

#[test]
fn weaker_layer_cannot_override_hooks() {
    let mut s = Sim::default();
    s.prompt("A");
    let uia = |s: &mut Sim, n: &str, signal| {
        s.ev(Event::Signal { agent: id(n), layer: Layer::Uia, sent_at: s.now, signal })
    };
    uia(&mut s, "A", Signal::TurnCompleted { background_agents: 0 });
    uia(&mut s, "A", Signal::SessionEnded);
    assert_eq!(s.state("A"), Busy);
    // El chat de la misma aplicación es otro agente y convive con él.
    uia(&mut s, "chat", Signal::PromptSubmitted);
    assert_eq!((s.state("A"), s.state("chat")), (Busy, Busy));
    // Si llegan hooks, mandan ellos.
    s.sig("chat", Signal::Interrupted);
    uia(&mut s, "chat", Signal::PromptSubmitted);
    assert_eq!(s.state("chat"), Idle);
}

#[test]
fn settings_change_while_running() {
    let mut s = Sim::default();
    s.prompt("A");
    s.wait(1_000);
    assert!(s.in_grace());
    // Acortar la gracia no salta de golpe: la cuenta en marcha conserva su final.
    let fx = s.e.apply_settings(s.now, Settings { grace_ms: 500, ..Settings::default() });
    assert!(fx.is_empty() && s.in_grace());
    s.wait(1_900);
    assert_eq!(s.jumps(), 0);
    s.wait(200);
    assert_eq!(s.jumps(), 1);
}

#[test]
fn return_policy_change_does_not_repeat_old_notices() {
    let mut s = Sim::playing(Settings::default());
    s.done("A");
    s.cmd(Command::Postpone);
    s.wait(100);
    let before = s.returns().len();
    let fx = s.e.apply_settings(s.now, Settings { return_policy: ReturnPolicy::All, ..Settings::default() });
    assert!(fx.is_empty());
    assert_eq!(s.returns().len(), before);
}
