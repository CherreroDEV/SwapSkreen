//! Seguimiento de un chat de escritorio sin hooks, a partir de lo que se lee en su ventana.
//! No conoce Windows: recibe lecturas con su instante y devuelve lo que ha cambiado.

/// «Detener» puede desaparecer un instante entre dos partes de una respuesta.
const SETTLE_MS: u64 = 1_500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    /// Conversación visible. Vacía: una nueva, todavía sin identificador.
    Chat(String),
    /// Otra parte de la aplicación, que ya tiene su propio seguimiento.
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    /// `None`: no se reconoce lo que hay en pantalla.
    pub page: Option<Page>,
    pub working: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Opened,
    /// Se ve el chat, o se ha pasado a otra parte de la aplicación.
    Visible(bool),
    Started,
    /// Ya trabajaba cuando se empezó a mirar: se refleja, pero no provoca un salto.
    AlreadyWorking,
    Finished,
    /// Se cambió de conversación con una respuesta a medias: su final ya no se puede ver.
    Lost,
    Closed,
}

#[derive(Default)]
pub struct Tracker {
    open: bool,
    visible: bool,
    working: bool,
    /// Se ha visto esta conversación en reposo.
    rested: bool,
    conversation: String,
    gone_since: Option<u64>,
}

impl Tracker {
    /// Se ve el chat, y no otra sección.
    pub fn visible(&self) -> bool {
        self.visible
    }

    pub fn working(&self) -> bool {
        self.working
    }

    /// `None`: la ventana ya no existe.
    pub fn step(&mut self, now: u64, reading: Option<Reading>) -> Vec<Change> {
        let mut out = Vec::new();
        let Some(r) = reading else {
            if std::mem::take(self).open {
                out.push(Change::Closed);
            }
            return out;
        };
        let conversation = match r.page {
            Some(Page::Chat(c)) => c,
            // Su botón «Detener» sería de otro agente, o no se sabe de quién: silencio.
            other => {
                self.gone_since = None;
                if other.is_some() && std::mem::take(&mut self.visible) {
                    out.push(Change::Visible(false));
                }
                return out;
            }
        };
        if !std::mem::replace(&mut self.open, true) {
            out.push(Change::Opened);
        }
        if !std::mem::replace(&mut self.visible, true) {
            out.push(Change::Visible(true));
        }
        if conversation != self.conversation {
            // Al enviar el primer mensaje, la conversación nueva recibe su identificador: es la misma.
            let same = self.conversation.is_empty() && (self.working || self.rested);
            if !same {
                if std::mem::take(&mut self.working) {
                    out.push(Change::Lost);
                }
                self.rested = false;
                self.gone_since = None;
            }
            self.conversation = conversation;
        }
        if r.working {
            self.gone_since = None;
            if !std::mem::replace(&mut self.working, true) {
                out.push(if self.rested { Change::Started } else { Change::AlreadyWorking });
            }
        } else if self.working {
            if now >= *self.gone_since.get_or_insert(now) + SETTLE_MS {
                self.working = false;
                self.rested = true;
                self.gone_since = None;
                out.push(Change::Finished);
            }
        } else {
            self.rested = true;
        }
        out
    }
}

/// Qué parte de Claude Desktop se ve, por su dirección interna: no depende del idioma.
pub fn claude_page(url: &str) -> Option<Page> {
    let path = url.strip_prefix("https://claude.ai")?;
    let path = path.split(['?', '#']).next().unwrap_or("").trim_end_matches('/');
    Some(match path.strip_prefix("/chat/") {
        Some(id) if !id.is_empty() => Page::Chat(id.into()),
        _ if path == "/new" => Page::Chat(String::new()),
        _ => Page::Other,
    })
}

/// Qué modo muestra ChatGPT Desktop. Su dirección interna no cambia, pero el botón de modo lo nombra
/// («Cambiar de modo, modo actual: ChatGPT»). El nombre del cuadro de texto varía durante un chat,
/// así que solo decide si el botón no está (barra lateral oculta) o para desmentirlo.
/// `conversation` identifica la que se ve, sin decir nada de ella.
pub fn chatgpt_page(mode: Option<&str>, field: Option<&str>, conversation: &str) -> Option<Page> {
    let field = field.map(|f| f.trim().to_lowercase());
    let has = |words: &[&str]| field.as_deref().is_some_and(|f| words.iter().any(|w| f.contains(w)));
    let codex = has(&["codex", "¿qué quieres hacer", "what do you want to do", "what should we"]);
    let chat = match mode {
        Some(m) => m.rsplit(':').next().unwrap_or("").trim().eq_ignore_ascii_case("chatgpt"),
        None if field.is_none() => return None,
        None => has(&["pregunta a chatgpt", "pregunta lo que quieras", "chat temporal", "ask chatgpt", "ask anything", "temporary chat"]),
    };
    // Ante señales contradictorias, silencio: Codex ya avisa por sus hooks.
    Some(if chat && !codex { Page::Chat(conversation.into()) } else { Page::Other })
}

#[cfg(test)]
mod tests {
    use super::*;
    use Change::*;

    fn chat(c: &str, working: bool) -> Option<Reading> {
        Some(Reading { page: Some(Page::Chat(c.into())), working })
    }
    fn other(working: bool) -> Option<Reading> {
        Some(Reading { page: Some(Page::Other), working })
    }

    #[test]
    fn a_new_chat_from_start_to_end() {
        let mut t = Tracker::default();
        assert_eq!(t.step(0, chat("", false)), [Opened, Visible(true)]);
        assert_eq!(t.step(500, chat("", true)), [Started]);
        assert_eq!(t.step(1_000, chat("abc", true)), [], "recibe su identificador");
        assert_eq!(t.step(9_000, chat("abc", false)), []);
        assert_eq!(t.step(9_500, chat("abc", true)), [], "solo fue un parpadeo");
        assert_eq!(t.step(10_000, chat("abc", false)), []);
        assert_eq!(t.step(11_499, chat("abc", false)), []);
        assert_eq!(t.step(11_500, chat("abc", false)), [Finished]);
        assert_eq!(t.step(20_000, chat("abc", true)), [Started]);
    }

    #[test]
    fn stays_silent_on_the_code_tab() {
        let mut t = Tracker::default();
        assert_eq!(t.step(0, other(true)), [], "ese «Detener» es de Code");
        t.step(1, chat("a", false));
        t.step(2, chat("a", true));
        assert_eq!(t.step(3, other(false)), [Visible(false)]);
        assert_eq!(t.step(99_000, other(false)), [], "conserva el último estado");
        assert!(t.working());
        // Al volver al chat se ve que terminó.
        assert_eq!(t.step(100_000, chat("a", false)), [Visible(true)]);
        assert_eq!(t.step(101_500, chat("a", false)), [Finished]);
    }

    #[test]
    fn unreadable_window_is_not_an_ending() {
        let mut t = Tracker::default();
        t.step(0, chat("a", false));
        t.step(1, chat("a", true));
        let blind = || Some(Reading { page: None, working: false });
        assert_eq!(t.step(2, chat("a", false)), []);
        assert_eq!(t.step(5_000, blind()), []);
        assert_eq!(t.step(6_000, chat("a", false)), [], "la cuenta empieza de nuevo");
        assert_eq!(t.step(7_500, chat("a", false)), [Finished]);
    }

    #[test]
    fn switching_conversation_and_closing() {
        let mut t = Tracker::default();
        assert_eq!(t.step(0, chat("a", true)), [Opened, Visible(true), AlreadyWorking]);
        assert_eq!(t.step(1, chat("b", false)), [Lost]);
        assert_eq!(t.step(2, chat("c", true)), [AlreadyWorking], "no se vio empezar");
        assert_eq!(t.step(3, None), [Closed]);
        assert_eq!(t.step(4, None), []);
    }

    #[test]
    fn chatgpt_modes() {
        let chat = Some(Page::Chat("c1".into()));
        let (gpt, codex) = (Some("Cambiar de modo, modo actual: ChatGPT"), Some("Cambiar de modo, modo actual: Codex"));
        // El cuadro cambia de nombre a lo largo de un mismo chat.
        for field in [Some("Pregunta a ChatGPT"), Some("Pregunta a ChatGPT y Chat temporal"), Some("Chat temporal"), Some("Otra cosa"), None] {
            assert_eq!(chatgpt_page(gpt, field, "c1"), chat, "{field:?}");
        }
        assert_eq!(chatgpt_page(Some("Switch mode, current mode: ChatGPT"), None, "c1"), chat);
        assert_eq!(chatgpt_page(None, Some("Chat temporal"), "c1"), chat, "barra lateral oculta");
        for (mode, field) in [
            (codex, Some("Trabaja con Codex")),
            (codex, None),
            (None, Some("¿Qué quieres hacer?")),
            (None, Some("Otra cosa")),
            (gpt, Some("Trabaja con Codex")), // contradictorio
            (codex, Some("Pregunta a ChatGPT")),
        ] {
            assert_eq!(chatgpt_page(mode, field, "c1"), Some(Page::Other), "{mode:?} {field:?}");
        }
        assert_eq!(chatgpt_page(None, None, ""), None, "todavía no se lee");
    }

    #[test]
    fn leaving_a_chat_halfway_is_not_an_ending() {
        let mut t = Tracker::default();
        t.step(0, chat("", false));
        assert_eq!(t.step(1, chat("m1", true)), [Started]);
        assert_eq!(t.step(2, chat("", false)), [Lost], "chat nuevo a media respuesta");
        assert_eq!(t.step(9_000, chat("", false)), []);
        t.step(9_001, chat("m2", true));
        // Una respuesta larga puede retirar de la pantalla el primer mensaje: sigue contando.
        assert_eq!(t.step(9_002, chat("m3", true)), [Lost, AlreadyWorking]);
        t.step(9_003, chat("m3", false));
        assert_eq!(t.step(10_600, chat("m3", false)), [Finished]);
    }

    #[test]
    fn claude_addresses() {
        assert_eq!(claude_page("https://claude.ai/chat/1-2?x=1"), Some(Page::Chat("1-2".into())));
        assert_eq!(claude_page("https://claude.ai/new"), Some(Page::Chat("".into())));
        for u in ["https://claude.ai/epitaxy/x", "https://claude.ai/task/1", "https://claude.ai/settings", "https://claude.ai/"] {
            assert_eq!(claude_page(u), Some(Page::Other), "{u}");
        }
        assert_eq!(claude_page("https://example.com/chat/1"), None);
    }
}
