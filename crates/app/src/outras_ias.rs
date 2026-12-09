//! Outras IAs no Claude Code (o ChatGPT pelo Codex CLI, o Gemini pelo Antigravity CLI do usuário ou, sem ele, pelo
//! Gemini CLI, e o Nemotron da NVIDIA pelo Codex CLI com a chave da pessoa numa variável de ambiente): o que o app passa ao `claude` ao abrir cada sessão (o servidor MCP `escritorio-ias` pelo `--mcp-config`
//! e o guia pelo `--append-system-prompt`; ver o crate `ponte-ias`), os programas achados para as Configurações e os
//! campos delas.
//! As ferramentas de imagem locais (`pixelizar_imagem` e `comparar_imagens`, sem IA) vêm do mesmo servidor e estão
//! ligadas por padrão: com elas, o servidor vai às sessões mesmo sem nenhuma IA ligada. Tudo desligado (ou sem os
//! programas e sem as ferramentas de imagem): nenhum argumento, e o Claude Code abre como sempre.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui::{AppContext, Context, Entity, Subscription, Window};
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use ponte_ias::Ia;

use crate::preferencias::{OutrasIas, Preferencias};

/// A pasta de dados das outras IAs (`<dados>/outras-ias`): o arquivo do `--mcp-config`, a contagem do dia, o registro.
pub fn pasta_de_dados() -> PathBuf {
    nucleo::Config::padrao().dados.join("outras-ias")
}

/// O programa do servidor: `ESCRITORIO_IAS_BIN`, senão o `escritorio-ias` ao lado do programa do app.
pub fn servidor() -> Option<PathBuf> {
    if let Some(b) = std::env::var_os("ESCRITORIO_IAS_BIN").filter(|b| !b.is_empty()) {
        return Some(PathBuf::from(b));
    }
    Some(std::env::current_exe().ok()?.parent()?.join(ponte_ias::EXECUTAVEL))
}

/// Onde procurar o `codex`, o `agy` e o `gemini`: o PATH do app, a pasta onde o instalador deixa o `agy` (que pode não
/// estar no PATH) e, no Windows, a pasta global do npm (o app aberto antes de a pessoa instalar um deles ainda tem o
/// PATH de antes).
pub fn path_de_busca() -> Option<std::ffi::OsString> {
    ponte_ias::sessao::path_de_busca(std::env::var_os("PATH").as_deref(), &|k| std::env::var_os(k))
}

/// O programa de uma sessão de outra IA (`id`: `chatgpt`, `gemini`, `nemotron`; o `Config::programa_de_outra_ia` das
/// sessões), montado na hora pelo `ponte-ias`: o Codex CLI, o `agy` ou o Codex com o provedor da NVIDIA e o modelo das
/// Configurações. `None`: o programa (ou, no Nemotron, a variável da chave) não está neste computador. Uma IA que a
/// pessoa acrescentar entra aqui com o `ponte_ias::sessao::codex_com_provedor`.
pub fn programa_da_sessao(id: &str) -> Option<sessoes::ProgramaDeOutraIa> {
    let ia = Ia::TODAS.into_iter().find(|ia| ia.chave() == id)?;
    let modelo = Preferencias::carregar().outras_ias.modelo_nemotron();
    let s = ponte_ias::sessao::montar(ia, path_de_busca().as_deref(), &ponte_ias::sessao::tem_var_no_processo, &modelo)?;
    Some(sessoes::ProgramaDeOutraIa { ia: outra_ia(ia), programa: s.programa, args: s.args, env: s.env })
}

/// A IA como vai com a sessão e com o agente do escritório (o tipo, o nome e a cor da camisa).
pub fn outra_ia(ia: Ia) -> nucleo::tipos::OutraIa {
    nucleo::tipos::OutraIa { id: ia.chave().to_string(), nome: ia.nome().to_string(), cor: ponte_ias::sessao::cor(ia).to_string() }
}

/// As IAs que dá para abrir numa sessão agora (o Codex achado; o `agy` achado; o Codex e a variável da chave da
/// NVIDIA), para o Nova sessão: procuradas de novo a cada poucos segundos (quem desenha pergunta a cada quadro).
pub fn sessoes_prontas() -> Vec<Ia> {
    #[cfg(test)]
    if let Some(v) = PRONTAS_DE_TESTE.with(|p| p.borrow().clone()) {
        return v;
    }
    static PRONTAS: Mutex<Option<(Instant, Vec<Ia>)>> = Mutex::new(None);
    let mut g = PRONTAS.lock().unwrap_or_else(|e| e.into_inner());
    if g.as_ref().is_none_or(|(quando, _)| quando.elapsed() > Duration::from_secs(5)) {
        *g = Some((Instant::now(), ponte_ias::sessao::prontas(path_de_busca().as_deref(), &ponte_ias::sessao::tem_var_no_processo)));
    }
    g.as_ref().map(|(_, v)| v.clone()).unwrap_or_default()
}

#[cfg(test)]
thread_local! {
    /// As IAs prontas nos testes da interface (sem procurar programas de verdade).
    pub static PRONTAS_DE_TESTE: std::cell::RefCell<Option<Vec<Ia>>> = const { std::cell::RefCell::new(None) };
}

/// Os argumentos das outras IAs para uma sessão (o `Config::outras_ias` das sessões): lidos das Configurações a cada
/// abertura.
pub fn args_do_claude(_cwd: &str) -> Vec<String> {
    let p = Preferencias::carregar();
    let ajustes = p.outras_ias.ajustes(pasta_de_dados(), &p.idioma, planos(&p.outras_ias));
    ponte_ias::config::args_do_claude(ajustes, &p.outras_ias.guia, servidor().as_deref(), path_de_busca().as_deref())
}

/// A variável da chave da NVIDIA existe no ambiente do app (o Nemotron)? Só a presença: o valor não é lido nem
/// guardado. Uma variável criada com `setx` só chega aos programas abertos depois: o app tem de ser reaberto.
pub fn tem_chave(ia: Ia) -> bool {
    ia.variavel_da_chave().is_none() || ponte_ias::ajustes::tem_chave_nvidia()
}

/// Os programas achados (as Configurações perguntam a cada desenho: procurados de novo a cada poucos segundos).
pub fn achado(ia: Ia) -> Option<PathBuf> {
    static ACHADOS: Mutex<Option<(Instant, [Option<PathBuf>; Ia::TODAS.len()])>> = Mutex::new(None);
    let mut g = ACHADOS.lock().unwrap_or_else(|e| e.into_inner());
    if g.as_ref().is_none_or(|(quando, _)| quando.elapsed() > Duration::from_secs(5)) {
        let path = path_de_busca();
        *g = Some((Instant::now(), Ia::TODAS.map(|i| ponte_ias::ajustes::achar(i, path.as_deref()))));
    }
    let i = Ia::TODAS.iter().position(|x| *x == ia).unwrap_or(0);
    g.as_ref().and_then(|(_, v)| v[i].clone())
}

/// Os planos que valem (os escolhidos; sem escolha, pelo programa instalado).
pub fn planos(p: &OutrasIas) -> ponte_ias::roteamento::Planos {
    p.planos(|ia| achado(ia).is_some())
}

/// A situação para a tabela de quem faz o quê nas Configurações: os planos e as IAs ligadas, instaladas e (o Nemotron)
/// com a chave.
pub fn situacao(p: &OutrasIas) -> ponte_ias::roteamento::Situacao {
    let ajustes = p.ajustes(pasta_de_dados(), "", planos(p));
    let prontas: Vec<(Ia, PathBuf)> = Ia::TODAS.into_iter().filter(|ia| p.modo(*ia).ligado() && tem_chave(*ia)).filter_map(|ia| achado(ia).map(|c| (ia, c))).collect();
    ponte_ias::roteamento::Situacao::de(&ajustes, prontas.iter().map(|(ia, c)| (*ia, c.as_path())))
}

/// Quantas chamadas a IA teve hoje (somadas as de todas as sessões).
pub fn usadas_hoje(ia: Ia) -> u32 {
    ponte_ias::contagem::usadas(&pasta_de_dados(), ia, &ponte_ias::contagem::hoje())
}

/// O número digitado no limite do dia (vazio = 0, sem limite; o que não é número fica de fora).
pub fn limite_digitado(texto: &str) -> Option<u32> {
    let t = texto.trim();
    if t.is_empty() { Some(0) } else { t.parse().ok() }
}

/// Os campos das Configurações > Outras IAs: o limite de cada IA, o modelo "Outro" do Nemotron e o guia.
pub struct Campos {
    pub limite_chatgpt: Entity<InputState>,
    pub limite_gemini: Entity<InputState>,
    pub limite_nemotron: Entity<InputState>,
    pub modelo_nemotron: Entity<InputState>,
    pub guia: Entity<TextareaState>,
}

impl Campos {
    pub fn limite(&self, ia: Ia) -> &Entity<InputState> {
        match ia {
            Ia::Chatgpt => &self.limite_chatgpt,
            Ia::Gemini => &self.limite_gemini,
            Ia::Nemotron => &self.limite_nemotron,
        }
    }

    /// Os campos com o que está gravado, e as assinaturas que gravam o que for digitado.
    pub fn novo<T: 'static>(window: &mut Window, cx: &mut Context<T>) -> (Campos, Vec<Subscription>) {
        let p = Preferencias::global(cx).outras_ias.clone();
        let mut subs = Vec::new();
        let mut limite = |ia: Ia, window: &mut Window, cx: &mut Context<T>| {
            let valor = p.da(ia).limite_diario.to_string();
            let campo = cx.new(|cx| InputState::new(window, cx).default_value(valor));
            subs.push(cx.subscribe(&campo, move |_, campo, ev: &InputEvent, cx| {
                if let InputEvent::Change = ev
                    && let Some(n) = limite_digitado(campo.read(cx).value().as_ref())
                {
                    Preferencias::mudar(cx, |p| p.outras_ias.da_mut(ia).limite_diario = n);
                }
            }));
            campo
        };
        let limite_chatgpt = limite(Ia::Chatgpt, window, cx);
        let limite_gemini = limite(Ia::Gemini, window, cx);
        let limite_nemotron = limite(Ia::Nemotron, window, cx);
        let outro = p.modelo_nemotron_outro.clone();
        let modelo_nemotron = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("org/modelo")).default_value(outro));
        subs.push(cx.subscribe(&modelo_nemotron, |_, campo, ev: &InputEvent, cx| {
            if let InputEvent::Change = ev {
                let v = campo.read(cx).value().trim().to_string();
                Preferencias::mudar(cx, move |p| p.outras_ias.modelo_nemotron_outro = v);
            }
        }));
        let texto = p.texto_do_guia().to_string();
        let guia = cx.new(|cx| {
            let mut s = TextareaState::new(window, cx).auto_grow(6, 18);
            s.set_value(texto, window, cx);
            s
        });
        subs.push(cx.subscribe(&guia, |_, campo, ev: &InputEvent, cx| {
            if let InputEvent::Change = ev {
                let v = campo.read(cx).value().to_string();
                Preferencias::mudar(cx, |p| p.outras_ias.mudar_guia(&v));
            }
        }));
        (Campos { limite_chatgpt, limite_gemini, limite_nemotron, modelo_nemotron, guia }, subs)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn limite_digitado_aceita_so_numero() {
        assert_eq!(limite_digitado(" 15 "), Some(15));
        assert_eq!(limite_digitado(""), Some(0));
        assert_eq!(limite_digitado("dez"), None);
        assert_eq!(limite_digitado("-1"), None);
    }

    #[test]
    fn o_servidor_fica_ao_lado_do_app() {
        let s = servidor().unwrap();
        if std::env::var_os("ESCRITORIO_IAS_BIN").is_none() {
            assert_eq!(s.file_name().unwrap(), ponte_ias::EXECUTAVEL);
        }
    }
}
