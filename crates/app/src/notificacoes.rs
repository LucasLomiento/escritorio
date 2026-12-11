//! Notificações do sistema: com a janela sem foco (ou minimizada), "precisa de você" e "concluiu" viram também uma
//! notificação do sistema (o toast do Windows, o `notify-send` no Linux). Aqui fica o que é igual nos dois: de qual
//! aviso sai uma notificação, o texto dela e o limite (uma por evento, várias juntas viram um resumo), o endereço do
//! clique (`escritorio-rs://agente/…`, que abre o app mesmo fechado) e de qual agente ele fala; e, no Windows, a
//! identidade do app (o AppUserModelID que o toast precisa) e o toast em si.

use nucleo::tipos::{AgentInfo, AgentKind, AgentStatus, Notice, NoticeLevel};
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

/// O esquema do endereço de ativação (o clique numa notificação abre `escritorio-rs://agente/<id>?conta=…&sessao=…`).
pub const ESQUEMA: &str = "escritorio-rs";
/// O de um Escritório de teste (outra pasta de dados): não mexe no registro do de verdade.
pub const ESQUEMA_TESTE: &str = "escritorio-rs-teste";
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
    /// A conta e a sessão do agente: o id dele muda se a sessão acabar até o clique ("guardado:<conta>:<sessão>").
    pub conta: String,
    pub sessao: String,
}

impl Pedido {
    pub fn clique(&self) -> Clique {
        Clique { etiqueta: self.etiqueta.clone(), conta: self.conta.clone(), sessao: self.sessao.clone() }
    }
}

/// Um clique numa notificação: a etiqueta (o id do agente, `RESUMO`, ou vazia: só trazer a janela) e a conta e a sessão
/// do agente, para achá-lo se o id mudou.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Clique {
    pub etiqueta: String,
    pub conta: String,
    pub sessao: String,
}

/// O endereço que o clique abre: `<esquema>://agente/<id>?conta=<conta>&sessao=<sessão>` (ou `<esquema>://resumo`).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn url_de_ativacao(esquema: &str, c: &Clique) -> String {
    if c.etiqueta == RESUMO {
        return format!("{esquema}://resumo");
    }
    if c.etiqueta.is_empty() {
        return format!("{esquema}://");
    }
    let mut u = format!("{esquema}://agente/{}", codificar(&c.etiqueta));
    let mut sep = '?';
    for (nome, v) in [("conta", &c.conta), ("sessao", &c.sessao)] {
        if !v.is_empty() {
            u.push_str(&format!("{sep}{nome}={}", codificar(v)));
            sep = '&';
        }
    }
    u
}

/// O clique de um endereço de ativação (dos dois esquemas, o de verdade e o de teste); `None` se não for um. Um caminho
/// desconhecido vira só "trazer a janela": o endereço pode vir de qualquer lugar (um link numa página) e só seleciona
/// um agente, nada além.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn ler_ativacao(url: &str) -> Option<Clique> {
    let (esquema, resto) = url.trim().split_once(':')?;
    if !esquema.eq_ignore_ascii_case(ESQUEMA) && !esquema.eq_ignore_ascii_case(ESQUEMA_TESTE) {
        return None;
    }
    let resto = resto.trim_start_matches('/');
    let (caminho, consulta) = resto.split_once('?').unwrap_or((resto, ""));
    let caminho = caminho.trim_end_matches('/');
    let (tipo, id) = caminho.split_once('/').unwrap_or((caminho, ""));
    let curto = |s: String| if s.chars().count() > 512 { String::new() } else { s };
    let mut c = Clique::default();
    if tipo.eq_ignore_ascii_case("resumo") {
        c.etiqueta = RESUMO.to_string();
    } else if tipo.eq_ignore_ascii_case("agente") {
        c.etiqueta = curto(terminal::links::decodificar_url(id));
        for (k, v) in consulta.split('&').filter_map(|kv| kv.split_once('=')) {
            match k {
                "conta" => c.conta = curto(terminal::links::decodificar_url(v)),
                "sessao" => c.sessao = curto(terminal::links::decodificar_url(v)),
                _ => {}
            }
        }
    }
    Some(c)
}

/// Bytes fora de `A-Z a-z 0-9 - . _ ~` viram `%XX`.
#[cfg_attr(not(windows), allow(dead_code))]
fn codificar(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// O agente de um clique: o do id; se ele sumiu (a sessão acabou e ele virou "guardado:<conta>:<sessão>", ou voltou
/// noutro processo), o principal da mesma conta e sessão (o vivo antes do guardado); no resumo, o primeiro que espera
/// por você.
pub fn resolver(c: &Clique, agentes: &[AgentInfo]) -> Option<String> {
    if c.etiqueta == RESUMO {
        return agentes.iter().find(|a| a.status == AgentStatus::Waiting).map(|a| a.id.clone());
    }
    if !c.etiqueta.is_empty() && agentes.iter().any(|a| a.id == c.etiqueta) {
        return Some(c.etiqueta.clone());
    }
    if c.sessao.is_empty() {
        return None;
    }
    agentes
        .iter()
        .filter(|a| a.kind == AgentKind::Main && a.session_id == c.sessao && (c.conta.is_empty() || a.account == c.conta))
        .min_by_key(|a| a.guardado)
        .map(|a| a.id.clone())
}

/// A notificação que sai de um aviso do escritório: "precisa de você" e "concluiu" (os outros ficam só na janela).
/// Título: o nome do agente; corpo: o resto do texto do aviso ("Precisa de você em loja: aprovar Bash", "Concluiu em
/// loja").
pub fn pedido(n: &Notice, agente: Option<&AgentInfo>) -> Option<Pedido> {
    let id = n.agent_id.as_ref()?;
    // o aviso vem do núcleo no idioma de quando aconteceu: a marca (o que fica entre o nome e a sala no modelo do
    // aviso) em português ou em inglês
    let (tipo, modelo) = match n.level {
        NoticeLevel::Alert => (Tipo::Precisa, tm!("✋ {nome} precisa de você em {room}: {r}")),
        NoticeLevel::Success => (Tipo::Concluiu, tm!("✅ {nome} concluiu em {room}")),
        _ => return None,
    };
    let i = [modelo, traducao::em_ingles(modelo)].into_iter().filter_map(marca).find_map(|m| n.text.find(m))?;
    // antes da marca, o emoji e o nome ("✋ Ana precisa de você em loja: …")
    let nome_do_texto = n.text[..i].split_once(' ').map_or(&n.text[..i], |(_, r)| r).trim();
    let titulo = agente.map(|a| a.name.trim()).filter(|s| !s.is_empty()).unwrap_or(nome_do_texto);
    let titulo = if titulo.is_empty() { "Office" } else { titulo };
    let mut corpo = maiuscula(n.text[i + 1..].trim_end_matches([' ', ':']));
    if let Some(p) = agente.and_then(|a| a.permission.as_ref()).filter(|_| tipo == Tipo::Precisa) {
        let o_que = if p.title.trim().is_empty() { p.tool.trim() } else { p.title.trim() };
        if !o_que.is_empty() {
            corpo = trf!("Pedido de permissão: {o_que}", o_que);
        }
    }
    let (conta, sessao) = agente.map(|a| (a.account.clone(), a.session_id.clone())).unwrap_or_default();
    Some(Pedido { etiqueta: id.clone(), titulo: titulo.to_string(), corpo, tipo, conta, sessao })
}

/// O texto entre o nome e a sala no modelo de um aviso ("✋ {nome} precisa de você em {room}: {r}" -> " precisa de
/// você em ").
fn marca(modelo: &str) -> Option<&str> {
    let ini = modelo.find('}')? + 1;
    let fim = ini + modelo[ini..].find('{')?;
    Some(&modelo[ini..fim]).filter(|m| !m.trim().is_empty())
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
        (0, n) => trn!(n, "{n} agente concluiu", "{n} agentes concluíram"),
        (n, 0) => trn!(n, "{n} agente precisa de você", "{n} agentes precisam de você"),
        (p, c) => format!("{}, {}", trn!(p, "{n} precisa de você", "{n} precisam de você"), trn!(c, "{n} concluiu", "{n} concluíram")),
    };
    let mut nomes: Vec<&str> = ps.iter().map(|p| p.titulo.as_str()).collect();
    nomes.dedup();
    let mut corpo = nomes.iter().take(4).copied().collect::<Vec<_>>().join(", ");
    if nomes.len() > 4 {
        corpo.push_str(&trf!(" e mais {n}", n = nomes.len() - 4));
    }
    let tipo = if precisam.is_empty() { Tipo::Concluiu } else { Tipo::Precisa };
    Pedido { etiqueta: RESUMO.to_string(), titulo, corpo, tipo, conta: String::new(), sessao: String::new() }
}

// ---------------------------------------------------------------- mostrar, tirar e o clique

/// Os cliques nas notificações, da thread delas (ou do cano da ativação) para a da interface.
struct Cliques {
    tx: futures::channel::mpsc::UnboundedSender<Clique>,
    rx: std::sync::Mutex<Option<futures::channel::mpsc::UnboundedReceiver<Clique>>>,
}

fn canal() -> &'static Cliques {
    static C: std::sync::OnceLock<Cliques> = std::sync::OnceLock::new();
    C.get_or_init(|| {
        let (tx, rx) = futures::channel::mpsc::unbounded();
        Cliques { tx, rx: std::sync::Mutex::new(Some(rx)) }
    })
}

/// Os cliques nas notificações: quem pega primeiro fica com eles (a janela principal). Os que chegam antes (o app
/// aberto por um clique) esperam no canal.
pub fn cliques() -> Option<futures::channel::mpsc::UnboundedReceiver<Clique>> {
    canal().rx.lock().ok()?.take()
}

pub fn clicou(c: Clique) {
    let _ = canal().tx.unbounded_send(c);
}

/// A identidade do app para o toast: o AppUserModelID do processo e o registro dele em
/// `HKCU\Software\Classes\AppUserModelId\<AUMID>` (nome "Office" e o ícone, o logo escolhido, gravado na pasta de
/// dados), para funcionar também sem o atalho do instalador; e o esquema `escritorio-rs:` do clique (ver `ativacao`).
/// Chamar antes de abrir a janela. Um Office de teste (outra pasta de dados) usa uma identidade só dele
/// (`Escritorio.EscritorioRs.Teste`, `escritorio-rs-teste:`) e nunca regrava a do de verdade.
#[cfg(windows)]
pub fn iniciar(cx: &mut gpui::App) {
    let id = crate::ativacao::identidade();
    let caminho = format!(r"Software\Classes\AppUserModelId\{}", id.aumid);
    let gravou = windows_registry::CURRENT_USER.create(&caminho).and_then(|k| k.set_string("DisplayName", id.nome));
    if let Err(e) = gravou {
        log::warn!("não deu para registrar o AppUserModelID das notificações: {e}");
    }
    icone();
    // os ícones de antes (o do Escritório, os dois logos do Bullpen e o do Crew): o Windows os guardava pelo caminho
    for velho in ["notificacao.png", "notificacao-campo.png", "notificacao-homeplate.png", "notificacao-crew.png"] {
        let _ = std::fs::remove_file(id.dados.join(velho));
    }
    crate::ativacao::registrar_protocolo();
    // o AppUserModelID do processo (SetCurrentProcessExplicitAppUserModelID): a barra de tarefas e o toast usam o mesmo
    cx.set_app_identity(id.aumid, id.nome);
}

#[cfg(not(windows))]
pub fn iniciar(_cx: &mut gpui::App) {}

/// O ícone das notificações: o PNG do logo na pasta de dados (o Windows guarda o ícone pelo caminho) e o `IconUri`
/// do AppUserModelID apontando para ele. Ao abrir.
#[cfg(windows)]
pub fn icone() {
    let id = crate::ativacao::identidade();
    let arquivo = id.dados.join(crate::marca::ARQUIVO_DA_NOTIFICACAO);
    if std::fs::read(&arquivo).ok().as_deref() != Some(crate::marca::PNG) {
        if let Some(d) = arquivo.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(&arquivo, crate::marca::PNG);
    }
    if !arquivo.is_file() {
        return;
    }
    let caminho = format!(r"Software\Classes\AppUserModelId\{}", id.aumid);
    if let Err(e) = windows_registry::CURRENT_USER.create(&caminho).and_then(|k| k.set_string("IconUri", arquivo.to_string_lossy())) {
        log::warn!("não deu para gravar o ícone das notificações: {e}");
    }
}


/// Mostra a notificação; o clique volta por `cliques()`. No Windows, o toast (sem som: o app toca o dele) numa thread
/// só dele: o `Show` do WinRT na thread da interface processa mensagens da janela no meio de uma atualização da GPUI.
#[cfg(windows)]
pub fn mostrar(p: &Pedido) {
    // os testes nunca mostram notificação na área de trabalho
    if cfg!(test) {
        return;
    }
    toast::mandar(toast::Ordem::Mostrar(p.clone()));
}

/// No Linux, o `notify-send` (numa thread: ele espera a notificação sumir).
#[cfg(not(windows))]
pub fn mostrar(p: &Pedido) {
    // os testes nunca mostram notificação na área de trabalho
    if cfg!(test) {
        return;
    }
    let p = p.clone();
    std::thread::spawn(move || {
        if crate::avisos::notificar(&p.titulo, &p.corpo, Some("utilities-terminal")) {
            clicou(p.clique());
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

/// O toast do Windows (`Windows.UI.Notifications`), numa thread própria (MTA). O clique abre o endereço
/// `escritorio-rs://agente/…` (ativação por protocolo): o Windows abre o programa registrado para o esquema, mesmo com o
/// app fechado, e esse segundo processo entrega o clique ao app aberto (ver `ativacao`). Sem o esquema registrado, o
/// clique volta pelo `Activated` do toast, que só chega com o app aberto (por isso as notificações vivas ficam
/// guardadas aqui).
#[cfg(windows)]
mod toast {
    use super::Pedido;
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
        let aumid = HSTRING::from(crate::ativacao::identidade().aumid);
        let notificador = match ToastNotificationManager::CreateToastNotifierWithId(&aumid) {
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
                        let _ = h.RemoveGroupedTagWithId(&tag(&etiqueta), &HSTRING::from(GRUPO), &aumid);
                    }
                }
            }
        }
    }

    fn mostrar(notificador: &ToastNotifier, p: &Pedido) -> windows::core::Result<ToastNotification> {
        let doc = XmlDocument::new()?;
        let toast = doc.CreateElement(h!("toast"))?;
        let protocolo = crate::ativacao::protocolo_registrado();
        if let Some(esquema) = protocolo {
            toast.SetAttribute(h!("launch"), &HSTRING::from(super::url_de_ativacao(esquema, &p.clique())))?;
            toast.SetAttribute(h!("activationType"), h!("protocol"))?;
        }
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
        if protocolo.is_none() {
            let clique = p.clique();
            t.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(move |_, _| {
                super::clicou(clique.clone());
                Ok(())
            }))?;
        }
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
        Pedido { etiqueta: etiqueta.into(), titulo: etiqueta.to_uppercase(), corpo: String::new(), tipo, conta: String::new(), sessao: String::new() }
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
        // um aviso que chegou em inglês (o modelo do catálogo, qualquer que seja o idioma agora)
        let en = traducao::formatar(traducao::em_ingles("✋ {nome} precisa de você em {room}: {r}"), &[("nome", &"Ana Souza"), ("room", &"loja"), ("r", &"Bash")]);
        let q = pedido(&aviso(NoticeLevel::Alert, "a", &en), None).unwrap();
        assert_eq!((q.titulo.as_str(), q.tipo), ("Ana Souza", Tipo::Precisa));
        assert!(q.corpo.ends_with("loja: Bash"), "{}", q.corpo);
        let en = traducao::formatar(traducao::em_ingles("✅ {nome} concluiu em {room}"), &[("nome", &"Ana"), ("room", &"loja")]);
        let q = pedido(&aviso(NoticeLevel::Success, "a", &en), None).unwrap();
        assert_eq!((q.titulo.as_str(), q.tipo), ("Ana", Tipo::Concluiu));
        assert!(q.corpo.ends_with("loja"), "{}", q.corpo);
    }

    #[test]
    fn o_clique_chega_pelo_canal() {
        let mut rx = cliques().expect("o canal dos cliques");
        assert!(cliques().is_none(), "só uma janela recebe os cliques");
        let c = Clique { etiqueta: "agente-1".into(), ..Default::default() };
        clicou(c.clone());
        assert_eq!(rx.try_recv().ok(), Some(c));
    }

    fn agente(id: &str, conta: &str, sessao: &str, status: &str, guardado: bool) -> AgentInfo {
        serde_json::from_value(serde_json::json!({
            "id": id, "kind": "main", "roomId": "/p", "name": "Conversa", "look": "f", "role": "Agente principal",
            "sessionId": sessao, "account": conta, "status": status, "statusSince": 0, "startedAt": 0, "lastEventAt": 0,
            "recent": [], "tasks": [], "stats": { "toolCalls": 0, "tokensIn": 0, "tokensOut": 0, "subagents": 0 }, "seed": 1,
            "guardado": guardado
        }))
        .unwrap()
    }

    #[test]
    fn o_endereco_do_clique_vai_e_volta() {
        let c = Clique { etiqueta: "pessoal:4242".into(), conta: "pessoal".into(), sessao: "9b1d-77e0".into() };
        let url = url_de_ativacao(ESQUEMA, &c);
        assert_eq!(url, "escritorio-rs://agente/pessoal%3A4242?conta=pessoal&sessao=9b1d-77e0");
        assert_eq!(ler_ativacao(&url), Some(c.clone()));
        // o Windows pode mandar com uma barra no fim, ou já decodificado; o esquema de teste também vale
        assert_eq!(ler_ativacao("ESCRITORIO-RS://agente/pessoal:4242/?conta=pessoal&sessao=9b1d-77e0"), Some(c.clone()));
        let t = url_de_ativacao(ESQUEMA_TESTE, &c);
        assert!(t.starts_with("escritorio-rs-teste://agente/"));
        assert_eq!(ler_ativacao(&t), Some(c));
        // acentos, espaço e o que separa o endereço vão codificados
        let c = Clique { etiqueta: "guardado:Conta Sé:s/1?&=".into(), conta: "Conta Sé".into(), sessao: String::new() };
        let url = url_de_ativacao(ESQUEMA, &c);
        let resto = url.split_once("://agente/").unwrap().1;
        assert!(!resto.contains([' ', ':', '/', '&']));
        assert_eq!((resto.matches('?').count(), resto.matches('=').count()), (1, 1));
        assert_eq!(ler_ativacao(&url), Some(c));
        // o resumo, o endereço sem nada (só trazer a janela) e o que não é dele
        let r = Clique { etiqueta: RESUMO.into(), ..Default::default() };
        assert_eq!(ler_ativacao(&url_de_ativacao(ESQUEMA, &r)), Some(r));
        assert_eq!(ler_ativacao("escritorio-rs://"), Some(Clique::default()));
        assert_eq!(ler_ativacao("escritorio-rs://outra-coisa/x?conta=a"), Some(Clique::default()));
        assert_eq!(ler_ativacao("https://agente/x"), None);
        assert_eq!(ler_ativacao(r"C:\pasta\arquivo.txt"), None);
        assert_eq!(ler_ativacao("--xdg-data-home"), None);
    }

    #[test]
    fn o_clique_acha_o_agente_mesmo_se_o_id_mudou() {
        let vivo = agente("pessoal:4242", "pessoal", "s1", "idle", false);
        let guardado = agente("guardado:pessoal:s1", "pessoal", "s1", "idle", true);
        let outro = agente("trabalho:7", "trabalho", "s1", "waiting", false);
        let c = Clique { etiqueta: "pessoal:4242".into(), conta: "pessoal".into(), sessao: "s1".into() };
        // o mesmo id
        assert_eq!(resolver(&c, &[outro.clone(), vivo.clone()]).as_deref(), Some("pessoal:4242"));
        // a sessão acabou: o guardado da mesma conta e sessão (não o da outra conta)
        assert_eq!(resolver(&c, &[outro.clone(), guardado.clone()]).as_deref(), Some("guardado:pessoal:s1"));
        // voltou noutro processo: o vivo antes do guardado
        let de_novo = agente("pessoal:5000", "pessoal", "s1", "working", false);
        assert_eq!(resolver(&c, &[guardado.clone(), de_novo]).as_deref(), Some("pessoal:5000"));
        // o guardado clicado depois de a sessão voltar ainda existe: ele mesmo
        let cg = Clique { etiqueta: "guardado:pessoal:s1".into(), conta: "pessoal".into(), sessao: "s1".into() };
        assert_eq!(resolver(&cg, std::slice::from_ref(&guardado)).as_deref(), Some("guardado:pessoal:s1"));
        // sem a sessão (ou sem ninguém dela), nada; ainda não carregou, nada
        let sem = Clique { etiqueta: "pessoal:1".into(), ..Default::default() };
        assert_eq!(resolver(&sem, std::slice::from_ref(&vivo)), None);
        assert_eq!(resolver(&c, &[]), None);
        // o resumo: o primeiro que espera por você
        let r = Clique { etiqueta: RESUMO.into(), ..Default::default() };
        assert_eq!(resolver(&r, &[vivo, outro]).as_deref(), Some("trabalho:7"));
        assert_eq!(resolver(&r, &[guardado]), None);
    }

    #[test]
    fn o_pedido_leva_conta_e_sessao() {
        let a = agente("pessoal:4242", "pessoal", "s1", "waiting", false);
        let n = aviso(NoticeLevel::Alert, "pessoal:4242", "✋ Ana precisa de você em loja: aprovar Bash");
        let q = pedido(&n, Some(&a)).unwrap();
        assert_eq!(q.clique(), Clique { etiqueta: "pessoal:4242".into(), conta: "pessoal".into(), sessao: "s1".into() });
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
