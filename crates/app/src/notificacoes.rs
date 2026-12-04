//! Notificações do sistema: com a janela sem foco (ou minimizada), "precisa de você" e "concluiu" viram também uma
//! notificação do sistema (o toast do Windows, o `notify-send` no Linux). Aqui fica o que é igual nos dois: de qual
//! aviso sai uma notificação, o texto dela e o limite (uma por evento, várias juntas viram um resumo); e, no Windows, a
//! identidade do app (o AppUserModelID que o toast precisa).

use nucleo::tipos::{AgentInfo, Notice, NoticeLevel};
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

/// O AppUserModelID do app no Windows (o mesmo do atalho do instalador no menu Iniciar).
#[cfg(windows)]
pub const AUMID: &str = "Escritorio.EscritorioRs";
/// A etiqueta da notificação de resumo (várias de uma vez): uma nova substitui a anterior.
pub const RESUMO: &str = "resumo";

/// Quantas notificações por minuto, no máximo (além disso, viram o resumo).
const POR_MINUTO: usize = 4;
/// O mesmo evento do mesmo agente não volta a notificar dentro deste tempo.
const REPETIDA: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tipo {
    /// "Precisa de você" (inclui o pedido de permissão).
    Precisa,
    /// O agente concluiu o trabalho.
    Concluiu,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pedido {
    /// A etiqueta: o id do agente (uma notificação por agente: a nova substitui a anterior) ou `RESUMO`.
    pub etiqueta: String,
    pub titulo: String,
    pub corpo: String,
    pub tipo: Tipo,
}

/// A notificação que sai de um aviso do escritório: "precisa de você" e "concluiu" (os outros ficam só na janela).
/// Título: o nome do agente; corpo: o resto do texto do aviso ("Precisa de você em loja: aprovar Bash", "Concluiu em
/// loja").
pub fn pedido(n: &Notice, agente: Option<&AgentInfo>) -> Option<Pedido> {
    let id = n.agent_id.as_ref()?;
    let (tipo, marca) = match n.level {
        NoticeLevel::Alert => (Tipo::Precisa, " precisa de você"),
        NoticeLevel::Success => (Tipo::Concluiu, " concluiu em "),
        _ => return None,
    };
    let i = n.text.find(marca)?;
    // antes da marca, o emoji e o nome ("✋ Ana precisa de você em loja: …")
    let nome_do_texto = n.text[..i].split_once(' ').map_or(&n.text[..i], |(_, r)| r).trim();
    let titulo = agente.map(|a| a.name.trim()).filter(|s| !s.is_empty()).unwrap_or(nome_do_texto);
    let titulo = if titulo.is_empty() { "Escritório" } else { titulo };
    let mut corpo = maiuscula(n.text[i + 1..].trim_end_matches([' ', ':']));
    if let Some(p) = agente.and_then(|a| a.permission.as_ref()).filter(|_| tipo == Tipo::Precisa) {
        let o_que = if p.title.trim().is_empty() { p.tool.trim() } else { p.title.trim() };
        if !o_que.is_empty() {
            corpo = format!("Pedido de permissão: {o_que}");
        }
    }
    Some(Pedido { etiqueta: id.clone(), titulo: titulo.to_string(), corpo, tipo })
}

fn maiuscula(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|p| p.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// O limite das notificações: o mesmo evento do mesmo agente uma vez só (em 30 s), no máximo quatro por minuto, e três
/// ou mais de uma vez (ou as que passam do limite) num resumo só ("3 agentes precisam de você"), que substitui o
/// anterior.
#[derive(Default)]
pub struct Limite {
    mostradas: VecDeque<Instant>,
    ultima: HashMap<(String, bool), Instant>,
}

impl Limite {
    pub fn filtrar(&mut self, pedidos: Vec<Pedido>, agora: Instant) -> Vec<Pedido> {
        while self.mostradas.front().is_some_and(|t| agora.duration_since(*t) >= Duration::from_secs(60)) {
            self.mostradas.pop_front();
        }
        self.ultima.retain(|_, t| agora.duration_since(*t) < REPETIDA);
        let mut novos: Vec<Pedido> = Vec::new();
        for p in pedidos {
            let chave = (p.etiqueta.clone(), p.tipo == Tipo::Precisa);
            if self.ultima.contains_key(&chave) || novos.iter().any(|q| q.etiqueta == p.etiqueta && q.tipo == p.tipo) {
                continue;
            }
            self.ultima.insert(chave, agora);
            // do mesmo agente, a última vale (a notificação dele é uma só)
            novos.retain(|q| q.etiqueta != p.etiqueta);
            novos.push(p);
        }
        if novos.is_empty() {
            return novos;
        }
        let livres = POR_MINUTO.saturating_sub(self.mostradas.len());
        if novos.len() <= 2 && novos.len() <= livres {
            for _ in &novos {
                self.mostradas.push_back(agora);
            }
            return novos;
        }
        // sem espaço para o resumo, só "precisa de você" passa (o que traz você de volta)
        if livres == 0 {
            novos.retain(|p| p.tipo == Tipo::Precisa);
            if novos.is_empty() {
                return novos;
            }
        }
        self.mostradas.push_back(agora);
        vec![resumo(&novos)]
    }
}

fn resumo(ps: &[Pedido]) -> Pedido {
    let precisam: Vec<&Pedido> = ps.iter().filter(|p| p.tipo == Tipo::Precisa).collect();
    let concluiram = ps.len() - precisam.len();
    let titulo = match (precisam.len(), concluiram) {
        (0, 1) => "1 agente concluiu".to_string(),
        (0, n) => format!("{n} agentes concluíram"),
        (1, 0) => "1 agente precisa de você".to_string(),
        (n, 0) => format!("{n} agentes precisam de você"),
        (p, c) => format!("{p} precisa{} de você, {c} {}", if p > 1 { "m" } else { "" }, if c > 1 { "concluíram" } else { "concluiu" }),
    };
    let mut nomes: Vec<&str> = ps.iter().map(|p| p.titulo.as_str()).collect();
    nomes.dedup();
    let mut corpo = nomes.iter().take(4).copied().collect::<Vec<_>>().join(", ");
    if nomes.len() > 4 {
        corpo.push_str(&format!(" e mais {}", nomes.len() - 4));
    }
    Pedido { etiqueta: RESUMO.to_string(), titulo, corpo, tipo: if precisam.is_empty() { Tipo::Concluiu } else { Tipo::Precisa } }
}

// ---------------------------------------------------------------- mostrar, tirar e o clique

/// Os cliques nas notificações (a etiqueta), da thread delas para a da interface.
struct Cliques {
    tx: futures::channel::mpsc::UnboundedSender<String>,
    rx: std::sync::Mutex<Option<futures::channel::mpsc::UnboundedReceiver<String>>>,
}

fn canal() -> &'static Cliques {
    static C: std::sync::OnceLock<Cliques> = std::sync::OnceLock::new();
    C.get_or_init(|| {
        let (tx, rx) = futures::channel::mpsc::unbounded();
        Cliques { tx, rx: std::sync::Mutex::new(Some(rx)) }
    })
}

/// Os cliques nas notificações (a etiqueta de cada uma): quem pega primeiro fica com eles (a janela principal).
pub fn cliques() -> Option<futures::channel::mpsc::UnboundedReceiver<String>> {
    canal().rx.lock().ok()?.take()
}

fn clicou(etiqueta: String) {
    let _ = canal().tx.unbounded_send(etiqueta);
}

/// A identidade do app para o toast: o AppUserModelID do processo e o registro dele em
/// `HKCU\Software\Classes\AppUserModelId\Escritorio.EscritorioRs` (nome "Escritório" e o ícone, gravado na pasta de
/// dados), para funcionar também sem o atalho do instalador. Chamar antes de abrir a janela. Um Escritório de teste
/// (outra pasta de dados) não regrava o registro que já existe: ele apontaria o ícone para a pasta de dados do teste.
#[cfg(windows)]
pub fn iniciar(cx: &mut gpui::App) {
    let config = nucleo::Config::padrao();
    let caminho = format!(r"Software\Classes\AppUserModelId\{AUMID}");
    let de_teste = config.dados != config.casa.join(".local").join("share").join("escritorio-rs");
    if de_teste && windows_registry::CURRENT_USER.open(&caminho).is_ok() {
        cx.set_app_identity(AUMID, "Escritório");
        return;
    }
    let icone = config.dados.join("notificacao.png");
    let png: &[u8] = include_bytes!("../assets/brand/logo-mark@4x.png");
    if std::fs::read(&icone).ok().as_deref() != Some(png) {
        if let Some(d) = icone.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(&icone, png);
    }
    let chave = windows_registry::CURRENT_USER.create(&caminho);
    let gravou = chave.and_then(|k| {
        k.set_string("DisplayName", "Escritório")?;
        if icone.is_file() {
            k.set_string("IconUri", icone.to_string_lossy())?;
        }
        Ok(())
    });
    if let Err(e) = gravou {
        log::warn!("não deu para registrar o AppUserModelID das notificações: {e}");
    }
    // o AppUserModelID do processo (SetCurrentProcessExplicitAppUserModelID): a barra de tarefas e o toast usam o mesmo
    cx.set_app_identity(AUMID, "Escritório");
}

#[cfg(not(windows))]
pub fn iniciar(_cx: &mut gpui::App) {}

/// Mostra a notificação; o clique volta por `cliques()`. No Windows, o toast (sem som: o app toca o dele) numa thread
/// só dele: o `Show` do WinRT na thread da interface processa mensagens da janela no meio de uma atualização da GPUI.
#[cfg(windows)]
pub fn mostrar(p: &Pedido) {
    toast::mandar(toast::Ordem::Mostrar(p.clone()));
}

/// No Linux, o `notify-send` (numa thread: ele espera a notificação sumir).
#[cfg(not(windows))]
pub fn mostrar(p: &Pedido) {
    let p = p.clone();
    std::thread::spawn(move || {
        if crate::avisos::notificar(&p.titulo, &p.corpo, Some("utilities-terminal")) {
            clicou(p.etiqueta);
        }
    });
}

/// Tira a notificação da tela e da central de notificações (a pessoa voltou à janela, ou o agente parou de esperar).
#[cfg(windows)]
pub fn retirar(etiqueta: &str) {
    toast::mandar(toast::Ordem::Retirar(etiqueta.to_string()));
}

/// No Linux, a do `notify-send` fica até sumir sozinha.
#[cfg(not(windows))]
pub fn retirar(_etiqueta: &str) {}

/// O toast do Windows (`Windows.UI.Notifications`), numa thread própria (MTA): guarda as notificações vivas (o
/// `Activated` só chega enquanto o objeto existe) e manda o clique para a interface.
#[cfg(windows)]
mod toast {
    use super::{AUMID, Pedido};
    use std::collections::HashMap;
    use std::sync::OnceLock;
    use std::sync::mpsc::{Sender, channel};
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::Foundation::TypedEventHandler;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager, ToastNotifier};
    use windows::core::{HSTRING, IInspectable, h};

    const GRUPO: &str = "escritorio";

    pub enum Ordem {
        Mostrar(Pedido),
        Retirar(String),
    }

    pub fn mandar(o: Ordem) {
        static FILA: OnceLock<Sender<Ordem>> = OnceLock::new();
        let fila = FILA.get_or_init(|| {
            let (tx, rx) = channel();
            let _ = std::thread::Builder::new().name("notificacoes".into()).spawn(move || rodar(rx));
            tx
        });
        let _ = fila.send(o);
    }

    /// A etiqueta do Windows tem até 64 caracteres: o id do agente vira 16 hex.
    fn tag(etiqueta: &str) -> HSTRING {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        etiqueta.hash(&mut h);
        HSTRING::from(format!("{:016x}", h.finish()))
    }

    fn rodar(rx: std::sync::mpsc::Receiver<Ordem>) {
        // SAFETY: inicia o COM (multithread) nesta thread, que é só das notificações.
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let notificador = match ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID)) {
            Ok(n) => n,
            Err(e) => {
                log::warn!("notificações do Windows indisponíveis: {e}");
                return;
            }
        };
        let mut vivas: HashMap<String, ToastNotification> = HashMap::new();
        for ordem in rx {
            match ordem {
                Ordem::Mostrar(p) => {
                    if let Some(antiga) = vivas.remove(&p.etiqueta) {
                        let _ = notificador.Hide(&antiga);
                    }
                    match mostrar(&notificador, &p) {
                        Ok(t) => {
                            vivas.insert(p.etiqueta, t);
                        }
                        Err(e) => log::warn!("não deu para mostrar a notificação: {e}"),
                    }
                }
                Ordem::Retirar(etiqueta) => {
                    if let Some(t) = vivas.remove(&etiqueta) {
                        let _ = notificador.Hide(&t);
                    }
                    if let Ok(h) = ToastNotificationManager::History() {
                        let _ = h.RemoveGroupedTagWithId(&tag(&etiqueta), &HSTRING::from(GRUPO), &HSTRING::from(AUMID));
                    }
                }
            }
        }
    }

    fn mostrar(notificador: &ToastNotifier, p: &Pedido) -> windows::core::Result<ToastNotification> {
        let doc = XmlDocument::new()?;
        let toast = doc.CreateElement(h!("toast"))?;
        doc.AppendChild(&toast)?;
        let visual = doc.CreateElement(h!("visual"))?;
        toast.AppendChild(&visual)?;
        let binding = doc.CreateElement(h!("binding"))?;
        binding.SetAttribute(h!("template"), h!("ToastGeneric"))?;
        visual.AppendChild(&binding)?;
        for texto in [&p.titulo, &p.corpo] {
            let e = doc.CreateElement(h!("text"))?;
            e.SetInnerText(&HSTRING::from(texto.as_str()))?;
            binding.AppendChild(&e)?;
        }
        let audio = doc.CreateElement(h!("audio"))?;
        audio.SetAttribute(h!("silent"), h!("true"))?;
        toast.AppendChild(&audio)?;
        let t = ToastNotification::CreateToastNotification(&doc)?;
        t.SetTag(&tag(&p.etiqueta))?;
        t.SetGroup(&HSTRING::from(GRUPO))?;
        let etiqueta = p.etiqueta.clone();
        t.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(move |_, _| {
            super::clicou(etiqueta.clone());
            Ok(())
        }))?;
        notificador.Show(&t)?;
        Ok(t)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn aviso(level: NoticeLevel, agente: &str, texto: &str) -> Notice {
        Notice { id: "n".into(), level, text: texto.into(), agent_id: Some(agente.into()), room_id: None, at: 0 }
    }

    fn p(etiqueta: &str, tipo: Tipo) -> Pedido {
        Pedido { etiqueta: etiqueta.into(), titulo: etiqueta.to_uppercase(), corpo: String::new(), tipo }
    }

    #[test]
    fn o_texto_vem_do_aviso_da_janela() {
        // os textos de `nucleo::modelo::office` (precisa de você, concluiu)
        let n = aviso(NoticeLevel::Alert, "a", "✋ Ana Souza precisa de você em loja: aprovar Bash");
        let q = pedido(&n, None).unwrap();
        assert_eq!((q.titulo.as_str(), q.corpo.as_str(), q.tipo), ("Ana Souza", "Precisa de você em loja: aprovar Bash", Tipo::Precisa));
        let n = aviso(NoticeLevel::Alert, "a", "✋ Ana precisa de você em loja: ");
        assert_eq!(pedido(&n, None).unwrap().corpo, "Precisa de você em loja");
        let n = aviso(NoticeLevel::Success, "a", "✅ Ana concluiu em loja");
        let q = pedido(&n, None).unwrap();
        assert_eq!((q.titulo.as_str(), q.corpo.as_str(), q.tipo), ("Ana", "Concluiu em loja", Tipo::Concluiu));
        // os outros avisos ficam só na janela
        assert!(pedido(&aviso(NoticeLevel::Success, "a", "✅ Ana: shell terminou em loja — Build"), None).is_none());
        assert!(pedido(&aviso(NoticeLevel::Success, "a", "📦 Ana entregou o trabalho para Bia"), None).is_none());
        assert!(pedido(&aviso(NoticeLevel::Info, "a", "🚪 Ana encerrou a sessão"), None).is_none());
    }

    #[test]
    fn o_clique_chega_pelo_canal() {
        let mut rx = cliques().expect("o canal dos cliques");
        assert!(cliques().is_none(), "só uma janela recebe os cliques");
        clicou("agente-1".into());
        assert_eq!(rx.try_recv().ok().as_deref(), Some("agente-1"));
    }

    #[test]
    fn uma_por_evento_e_varias_juntas_viram_resumo() {
        let mut l = Limite::default();
        let t0 = Instant::now();
        assert_eq!(l.filtrar(vec![p("a", Tipo::Precisa)], t0).len(), 1);
        // o mesmo evento do mesmo agente, de novo logo depois: nada
        assert!(l.filtrar(vec![p("a", Tipo::Precisa)], t0 + Duration::from_secs(5)).is_empty());
        // outro evento do mesmo agente passa
        assert_eq!(l.filtrar(vec![p("a", Tipo::Concluiu)], t0 + Duration::from_secs(6)).len(), 1);
        // três de uma vez: um resumo só
        let r = l.filtrar(vec![p("b", Tipo::Precisa), p("c", Tipo::Precisa), p("d", Tipo::Concluiu)], t0 + Duration::from_secs(7));
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].etiqueta, RESUMO);
        assert_eq!(r[0].titulo, "2 precisam de você, 1 concluiu");
        assert_eq!(r[0].corpo, "B, C, D");
        // quatro no minuto: a quinta vira resumo; "concluiu" sozinho sem espaço não aparece
        assert_eq!(l.filtrar(vec![p("e", Tipo::Precisa)], t0 + Duration::from_secs(8)).len(), 1);
        assert!(l.filtrar(vec![p("f", Tipo::Concluiu)], t0 + Duration::from_secs(9)).is_empty());
        let r = l.filtrar(vec![p("g", Tipo::Precisa)], t0 + Duration::from_secs(10));
        assert_eq!((r.len(), r[0].etiqueta.as_str(), r[0].titulo.as_str()), (1, RESUMO, "1 agente precisa de você"));
        // passado o minuto, volta ao normal
        assert_eq!(l.filtrar(vec![p("h", Tipo::Concluiu)], t0 + Duration::from_secs(80)), vec![p("h", Tipo::Concluiu)]);
    }
}
