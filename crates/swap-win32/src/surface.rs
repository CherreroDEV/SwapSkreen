//! Superficies: ventana, pestaña y panel, leídos por UI Automation.
//!
//! Formato: `w<hwnd>`, `w<hwnd>/<pestaña>/<panel>` con los identificadores de UIA, o
//! `w<hwnd>#<sección>` para las secciones de una aplicación de escritorio (Fase 4).
use crate::monitor::Rect;
use crate::{input, window};
use std::sync::Mutex;
use std::time::Duration;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::core::{BSTR, Result};

const TERMINAL_CLASS: &str = "CASCADIA_HOSTING_WINDOW_CLASS";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pane {
    pub surface: String,
    pub rect: Rect,
    pub focused: bool,
}

/// Lo que se ve ahora mismo en una ventana.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub hwnd: isize,
    /// Paneles de la pestaña activa. Vacío si no es Windows Terminal.
    pub panes: Vec<Pane>,
}

pub fn of_window(hwnd: isize) -> String {
    format!("w{hwnd}")
}

pub fn hwnd_of(surface: &str) -> Option<isize> {
    surface.strip_prefix('w')?.split(['/', '#']).next()?.parse().ok()
}

impl View {
    pub fn focused(&self) -> Option<String> {
        match &self.panes[..] {
            [] => Some(of_window(self.hwnd)),
            // Con la paleta de órdenes abierta, ningún panel dice tener el foco.
            [one] => Some(one.surface.clone()),
            many => many.iter().find(|p| p.focused).map(|p| p.surface.clone()),
        }
    }

    pub fn visible(&self) -> Vec<String> {
        self.panes.iter().map(|p| p.surface.clone()).chain([of_window(self.hwnd)]).collect()
    }

    pub fn at(&self, x: i32, y: i32) -> Option<String> {
        if self.panes.is_empty() {
            return Some(of_window(self.hwnd));
        }
        self.panes.iter().find(|p| p.rect.contains(x, y)).map(|p| p.surface.clone())
    }
}

/// Hasta dónde se pudo llegar al activar una superficie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reached {
    Pane,
    Tab,
    Window,
}

/// Superficie lista para recibir el foco.
pub struct Target {
    pub reached: Reached,
    pane: Option<IUIAutomationElement>,
}

impl Target {
    /// Enfoca el panel. **Trae su ventana al frente** si este proceso tiene permiso para ello.
    pub fn focus(&self) {
        if let Some(p) = &self.pane {
            unsafe {
                let _ = p.SetFocus();
            }
        }
    }
}

/// Usar siempre desde el hilo que lo creó.
pub struct Uia {
    api: IUIAutomation,
    tabs: IUIAutomationCondition,
    panes: IUIAutomationCondition,
    pages: IUIAutomationCondition,
    stop: IUIAutomationCondition,
    mode: IUIAutomationCondition,
    edits: IUIAutomationCondition,
    messages: IUIAutomationCondition,
}

/// Lo que identifica el modo de ChatGPT Desktop.
pub struct ModePage {
    /// Texto del botón que cambia de modo.
    pub mode: Option<String>,
    /// Nombre del cuadro de texto principal. Nunca su contenido.
    pub field: Option<String>,
    /// Identificador interno del primer mensaje visible; vacío en un chat nuevo.
    pub conversation: String,
    pub stop: bool,
}

/// Página que muestra una aplicación basada en Chromium.
pub struct WebPage {
    pub url: String,
    /// Se ve el botón de detener la respuesta.
    pub stop: bool,
}

impl Uia {
    pub fn new() -> Result<Uia> {
        // Crearlo desde dos hilos a la vez falla de forma intermitente (E_FAIL).
        static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
        let _guard = ONE_AT_A_TIME.lock();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let api: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            // Una ventana colgada no puede bloquear más que esto.
            if let Ok(v2) = windows::core::Interface::cast::<IUIAutomation2>(&api) {
                v2.SetConnectionTimeout(500)?;
                v2.SetTransactionTimeout(500)?;
            }
            let tabs = api.CreatePropertyCondition(
                UIA_ControlTypePropertyId, &VARIANT::from(UIA_TabItemControlTypeId.0))?;
            let panes = api.CreatePropertyCondition(
                UIA_ClassNamePropertyId, &VARIANT::from(BSTR::from("TermControl")))?;
            let pages = api.CreatePropertyCondition(
                UIA_AutomationIdPropertyId, &VARIANT::from(BSTR::from("RootWebArea")))?;
            let named = |name: &str| api.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(BSTR::from(name)));
            let mut names = named("Detener respuesta")?;
            for other in ["Stop response", "Detener", "Stop"] {
                names = api.CreateOrCondition(&names, &named(other)?)?;
            }
            let button = api.CreatePropertyCondition(
                UIA_ControlTypePropertyId, &VARIANT::from(UIA_ButtonControlTypeId.0))?;
            let stop = api.CreateAndCondition(&button, &names)?;
            let part = |text: &str| {
                api.CreatePropertyConditionEx(
                    UIA_NamePropertyId, &VARIANT::from(BSTR::from(text)), PropertyConditionFlags_MatchSubstring)
            };
            let mode = api.CreateAndCondition(&button, &api.CreateOrCondition(&part("modo actual:")?, &part("current mode:")?)?)?;
            let edits = api.CreatePropertyCondition(
                UIA_ControlTypePropertyId, &VARIANT::from(UIA_EditControlTypeId.0))?;
            let copy = api.CreateOrCondition(&named("Copiar mensaje")?, &named("Copy message")?)?;
            let messages = api.CreateAndCondition(&button, &copy)?;
            Ok(Uia { api, tabs, panes, pages, stop, mode, edits, messages })
        }
    }

    pub fn view(&self, hwnd: isize) -> View {
        let panes = if window::class(hwnd) == TERMINAL_CLASS {
            self.terminal_panes(hwnd).unwrap_or_default()
        } else {
            Vec::new()
        };
        View { hwnd, panes }
    }

    /// `None` si no se reconoce. La primera consulta activa la accesibilidad de la aplicación, que
    /// tarda unos segundos en responder.
    pub fn web_page(&self, hwnd: isize, prefix: &str) -> Option<WebPage> {
        unsafe {
            let root = self.api.ElementFromHandle(HWND(hwnd as _)).ok()?;
            let url = all(&root, &self.pages).ok()?.into_iter().find_map(|p| {
                let value: IUIAutomationValuePattern = p.GetCurrentPatternAs(UIA_ValuePatternId).ok()?;
                value.CurrentValue().ok().map(|v| String::from_utf16_lossy(&v)).filter(|u| u.starts_with(prefix))
            })?;
            let stop = all(&root, &self.stop).ok()?;
            Some(WebPage { url, stop: !stop.is_empty() })
        }
    }

    /// Como `web_page`, para una aplicación que no cambia de dirección al cambiar de modo.
    pub fn mode_page(&self, hwnd: isize) -> Option<ModePage> {
        unsafe {
            let root = self.api.ElementFromHandle(HWND(hwnd as _)).ok()?;
            let name = |e: &IUIAutomationElement| e.CurrentName().ok().map(|n| String::from_utf16_lossy(&n));
            let mode = all(&root, &self.mode).ok()?.first().and_then(name);
            // El último: los anteriores son buscadores y campos de la barra lateral.
            let field = all(&root, &self.edits).ok()?.last().and_then(name);
            let stop = !all(&root, &self.stop).ok()?.is_empty();
            let first = root.FindFirst(TreeScope_Descendants, &self.messages).ok();
            let conversation = first.and_then(|m| runtime_id(&m).ok()).unwrap_or_default();
            Some(ModePage { mode, field, conversation, stop })
        }
    }

    /// Si el cuadro de texto enfocado está vacío. `None`: no hay ninguno o no se puede leer.
    pub fn focused_field_empty(&self) -> Option<bool> {
        unsafe {
            let e = self.api.GetFocusedElement().ok()?;
            if ![UIA_EditControlTypeId, UIA_ComboBoxControlTypeId].contains(&e.CurrentControlType().ok()?) {
                return None;
            }
            let value: IUIAutomationValuePattern = e.GetCurrentPatternAs(UIA_ValuePatternId).ok()?;
            let text = String::from_utf16_lossy(&value.CurrentValue().ok()?);
            let text = text.trim_matches(|c: char| c.is_whitespace() || matches!(c, '\u{200B}' | '\u{FEFF}'));
            // Algunas aplicaciones devuelven el texto de ayuda como si fuera contenido; también les da nombre.
            let name = String::from_utf16_lossy(&e.CurrentName().unwrap_or_default());
            Some(text.is_empty() || name.starts_with(text))
        }
    }

    fn terminal_panes(&self, hwnd: isize) -> Result<Vec<Pane>> {
        unsafe {
            let root = self.api.ElementFromHandle(HWND(hwnd as _))?;
            let tab = all(&root, &self.tabs)?
                .into_iter()
                .find(|t| selection(t).is_ok_and(|s| s.CurrentIsSelected().is_ok_and(|b| b.as_bool())))
                .and_then(|t| runtime_id(&t).ok())
                .unwrap_or_else(|| "-".into());
            all(&root, &self.panes)?
                .into_iter()
                .map(|p| {
                    Ok(Pane {
                        surface: format!("w{hwnd}/{tab}/{}", runtime_id(&p)?),
                        rect: p.CurrentBoundingRectangle()?.into(),
                        focused: p.CurrentHasKeyboardFocus()?.as_bool(),
                    })
                })
                .collect()
        }
    }

    /// Selecciona la pestaña y localiza el panel, sin dar el foco a nadie.
    pub fn select(&self, surface: &str) -> Target {
        let parts: Vec<&str> = surface.split('/').collect();
        let nowhere = Target { reached: Reached::Window, pane: None };
        let (Some(hwnd), [_, tab, pane]) = (hwnd_of(surface), &parts[..]) else { return nowhere };
        self.try_select(hwnd, tab, pane).unwrap_or(nowhere)
    }

    fn try_select(&self, hwnd: isize, tab: &str, pane: &str) -> Result<Target> {
        unsafe {
            let root = self.api.ElementFromHandle(HWND(hwnd as _))?;
            if *tab != *"-" {
                let found = all(&root, &self.tabs)?
                    .into_iter()
                    .find(|t| runtime_id(t).is_ok_and(|id| id == tab));
                // Se cerró o se movió: mejor no elegir ninguna que elegir mal.
                let Some(found) = found else {
                    return Ok(Target { reached: Reached::Window, pane: None });
                };
                let s = selection(&found)?;
                if !s.CurrentIsSelected()?.as_bool() {
                    s.Select()?;
                }
            }
            let mut target = None;
            input::wait_while(Duration::from_millis(400), || {
                target.is_none()
                    && all(&root, &self.panes).is_ok_and(|v| {
                        !v.iter().any(|p| runtime_id(p).is_ok_and(|id| id == pane))
                    })
            });
            for p in all(&root, &self.panes)? {
                if runtime_id(&p)? == pane {
                    target = Some(p);
                }
            }
            Ok(Target { reached: if target.is_some() { Reached::Pane } else { Reached::Tab }, pane: target })
        }
    }
}

unsafe fn all(root: &IUIAutomationElement, cond: &IUIAutomationCondition) -> Result<Vec<IUIAutomationElement>> {
    unsafe {
        let found = root.FindAll(TreeScope_Descendants, cond)?;
        (0..found.Length()?).map(|i| found.GetElement(i)).collect()
    }
}

unsafe fn selection(e: &IUIAutomationElement) -> Result<IUIAutomationSelectionItemPattern> {
    unsafe { e.GetCurrentPatternAs(UIA_SelectionItemPatternId) }
}

unsafe fn runtime_id(e: &IUIAutomationElement) -> Result<String> {
    unsafe {
        let array = e.GetRuntimeId()?;
        let mut out = Vec::new();
        let upper = SafeArrayGetUBound(array, 1);
        if let Ok(upper) = upper {
            for i in 0..=upper {
                let mut v = 0i32;
                if SafeArrayGetElement(array, &i, &mut v as *mut _ as *mut _).is_ok() {
                    out.push(v.to_string());
                }
            }
        }
        let _ = SafeArrayDestroy(array);
        upper.map(|_| out.join("."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane(n: i32, focused: bool) -> Pane {
        let rect = Rect { left: n * 100 - 1920, top: 0, right: n * 100 - 1820, bottom: 100 };
        Pane { surface: format!("w5/t/{n}"), rect, focused }
    }

    #[test]
    fn split_view_reports_focus_and_position() {
        let v = View { hwnd: 5, panes: vec![pane(0, false), pane(1, true)] };
        assert_eq!(v.focused().unwrap(), "w5/t/1");
        assert_eq!(v.at(-1900, 5).unwrap(), "w5/t/0");
        assert_eq!(v.at(500, 5), None);
        assert_eq!(v.visible(), ["w5/t/0", "w5/t/1", "w5"]);
        let unfocused = View { hwnd: 5, panes: vec![pane(0, false), pane(1, false)] };
        assert_eq!(unfocused.focused(), None);
    }

    #[test]
    fn plain_window_is_its_own_surface() {
        let v = View { hwnd: 7, panes: vec![] };
        assert_eq!(v.focused().unwrap(), "w7");
        assert_eq!(hwnd_of("w7/a/b"), Some(7));
        assert_eq!(hwnd_of("w7#chat"), Some(7));
        assert_eq!(hwnd_of("nada"), None);
    }
}
