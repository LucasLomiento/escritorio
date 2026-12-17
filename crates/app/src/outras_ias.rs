//! Outras IAs no Claude Code (o ChatGPT pelo Codex CLI, o Gemini pelo Antigravity CLI do usuário ou, sem ele, pelo
//! Gemini CLI, o Nemotron da NVIDIA e as IAs que a pessoa cadastrar pelo Codex CLI, com a chave dela numa variável de
//! ambiente): o que o app passa ao `claude` ao abrir cada sessão (o servidor MCP `escritorio-ias` pelo `--mcp-config` e
//! o guia pelo `--append-system-prompt`; ver o crate `ponte-ias`), os programas achados para as Configurações e os
//! campos delas.
//! As ferramentas de imagem locais (`pixelizar_imagem` e `comparar_imagens`, sem IA) vêm do mesmo servidor e estão
//! desligadas por padrão: ligadas, o servidor vai às sessões mesmo sem nenhuma IA ligada. Tudo desligado (ou sem os
//! programas e sem as ferramentas de imagem): nenhum argumento, e o Claude Code abre como sempre.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui::{AppContext, Context, Entity, Subscription, Window};
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use ponte_ias::Ia;

use crate::preferencias::{OutrasIas, PrefIa, PrefPropria, Preferencias};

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

/// Os ajustes das outras IAs das Configurações, para as sessões (os modelos e as cadastradas).
fn ajustes_das_sessoes() -> ponte_ias::ajustes::Ajustes {
    let p = Preferencias::carregar();
    p.outras_ias.ajustes(pasta_de_dados(), &p.idioma, planos(&p.outras_ias))
}

/// O programa de uma sessão de outra IA (`id`: `chatgpt`, `gemini`, `nemotron` ou o de uma cadastrada; o
/// `Config::programa_de_outra_ia` das sessões), montado na hora pelo `ponte-ias`: o Codex CLI, o `agy` ou o Codex com o
/// provedor da NVIDIA (ou o da cadastrada), com o modelo das Configurações. `None`: o programa (ou a variável da chave)
/// não está neste computador.
pub fn programa_da_sessao(id: &str) -> Option<sessoes::ProgramaDeOutraIa> {
    let a = ajustes_das_sessoes();
    let ia = a.todas().into_iter().find(|ia| ia.chave() == id)?;
    let s = ponte_ias::sessao::montar(ia, &a, path_de_busca().as_deref(), &ponte_ias::sessao::tem_var_no_processo)?;
    let mut oi = outra_ia(ia);
    oi.nome = a.nome(ia).to_string();
    Some(sessoes::ProgramaDeOutraIa { ia: oi, programa: s.programa, args: s.args, env: s.env })
}

/// A cor do Claude Code ao lado das outras IAs (a bolinha do botão "Nova sessão" e do menu dele).
pub fn cor_do_claude() -> gpui::Hsla {
    crate::tema::cor("#d97757").unwrap_or_else(gpui::black)
}

/// A IA como vai com a sessão e com o agente do escritório (o tipo, o nome e a cor da camisa).
pub fn outra_ia(ia: Ia) -> nucleo::tipos::OutraIa {
    nucleo::tipos::OutraIa { id: ia.chave().to_string(), nome: ia.nome().to_string(), cor: ponte_ias::sessao::cor(ia).to_string() }
}

/// As IAs que dá para abrir numa sessão agora (o Codex achado; o `agy` achado; o Codex e a variável da chave da
/// NVIDIA ou da cadastrada), para o Nova sessão: procuradas de novo a cada poucos segundos (quem desenha pergunta a cada quadro).
pub fn sessoes_prontas() -> Vec<Ia> {
    #[cfg(test)]
    if let Some(v) = PRONTAS_DE_TESTE.with(|p| p.borrow().clone()) {
        return v;
    }
    static PRONTAS: Mutex<Option<(Instant, Vec<Ia>)>> = Mutex::new(None);
    let mut g = PRONTAS.lock().unwrap_or_else(|e| e.into_inner());
    if g.as_ref().is_none_or(|(quando, _)| quando.elapsed() > Duration::from_secs(5)) {
        *g = Some((Instant::now(), ponte_ias::sessao::prontas(&ajustes_das_sessoes(), path_de_busca().as_deref(), &ponte_ias::sessao::tem_var_no_processo)));
    }
    g.as_ref().map(|(_, v)| v.clone()).unwrap_or_default()
}

#[cfg(test)]
thread_local! {
    /// As IAs prontas nos testes da interface (sem procurar programas de verdade).
    pub static PRONTAS_DE_TESTE: std::cell::RefCell<Option<Vec<Ia>>> = const { std::cell::RefCell::new(None) };
}

/// Os argumentos que o app soma a cada sessão do Claude (o `Config::outras_ias` das sessões), lidos das Configurações
/// a cada abertura: o servidor do Office (as outras IAs, as ferramentas de imagem e o controle do computador) e o
/// `--chrome` (o Claude in Chrome).
pub fn args_do_claude(_cwd: &str) -> Vec<String> {
    let p = Preferencias::carregar();
    let ajustes = p.outras_ias.ajustes(pasta_de_dados(), &p.idioma, planos(&p.outras_ias));
    let mut v = ponte_ias::config::args_do_claude(ajustes, &p.outras_ias.guia, servidor().as_deref(), path_de_busca().as_deref());
    if p.chrome() {
        v.push("--chrome".into());
    }
    v
}

/// A variável da chave existe no ambiente do app (a da NVIDIA no Nemotron, a de cada cadastrada)? Só a presença: o valor
/// não é lido nem guardado. Uma variável criada com `setx` só chega aos programas abertos depois: o app tem de ser
/// reaberto. As outras IAs não precisam de chave.
pub fn tem_chave(p: &OutrasIas, ia: Ia) -> bool {
    match ia {
        Ia::Nemotron => ponte_ias::ajustes::tem_chave_nvidia(),
        Ia::Propria(id) => p.propria(id.texto()).is_some_and(|x| ponte_ias::ajustes::tem_variavel(x.variavel.trim())),
        Ia::Chatgpt | Ia::Gemini => true,
    }
}

/// Os programas achados (as Configurações perguntam a cada desenho: procurados de novo a cada poucos segundos).
pub fn achado(ia: Ia) -> Option<PathBuf> {
    static ACHADOS: Mutex<Option<(Instant, [Option<PathBuf>; Ia::TODAS.len()])>> = Mutex::new(None);
    let mut g = ACHADOS.lock().unwrap_or_else(|e| e.into_inner());
    if g.as_ref().is_none_or(|(quando, _)| quando.elapsed() > Duration::from_secs(5)) {
        let path = path_de_busca();
        *g = Some((Instant::now(), Ia::TODAS.map(|i| ponte_ias::ajustes::achar(i, path.as_deref()))));
    }
    // as cadastradas vão pelo Codex, como o ChatGPT
    let i = Ia::TODAS.iter().position(|x| *x == ia).unwrap_or(0);
    g.as_ref().and_then(|(_, v)| v[i].clone())
}

/// Os planos que valem (os escolhidos; sem escolha, pelo programa instalado).
pub fn planos(p: &OutrasIas) -> ponte_ias::roteamento::Planos {
    p.planos(|ia| achado(ia).is_some())
}

/// A situação para a tabela de quem faz o quê nas Configurações: os planos e as IAs ligadas, instaladas e (o Nemotron e
/// as cadastradas) com a chave; as cadastradas, também com o cadastro certo.
pub fn situacao(p: &OutrasIas) -> ponte_ias::roteamento::Situacao {
    let ajustes = p.ajustes(pasta_de_dados(), "", planos(p));
    let prontas: Vec<(Ia, PathBuf)> = ajustes
        .todas()
        .into_iter()
        .filter(|ia| p.modo(*ia).ligado() && tem_chave(p, *ia) && ajustes.propria(*ia).is_none_or(|x| x.conferir().is_ok()))
        .filter_map(|ia| achado(ia).map(|c| (ia, c)))
        .collect();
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

/// O formulário de Suas IAs (Adicionar IA ou Editar): o que não é campo de texto.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rascunho {
    /// O formulário está aberto.
    pub aberto: bool,
    /// O id da cadastrada que está sendo editada (`None`: uma nova).
    pub editando: Option<String>,
    /// Entende imagens.
    pub imagens: bool,
    /// O erro do último Salvar.
    pub erro: Option<String>,
}

/// Os campos das Configurações > Outras IAs: o limite de cada IA, o modelo "Outro" do Nemotron, do ChatGPT e do
/// Gemini, o formulário de Suas IAs e o guia.
#[derive(Clone)]
pub struct Campos {
    pub limite_chatgpt: Entity<InputState>,
    pub limite_gemini: Entity<InputState>,
    pub limite_nemotron: Entity<InputState>,
    pub modelo_nemotron: Entity<InputState>,
    pub modelo_chatgpt: Entity<InputState>,
    pub modelo_gemini: Entity<InputState>,
    pub guia: Entity<TextareaState>,
    /// Suas IAs: o formulário (um só, para Adicionar e para Editar).
    pub ia_nome: Entity<InputState>,
    pub ia_url: Entity<InputState>,
    pub ia_variavel: Entity<InputState>,
    pub ia_modelo: Entity<InputState>,
    pub ia_para_que: Entity<InputState>,
    pub ia_limite: Entity<InputState>,
    pub rascunho: Rc<RefCell<Rascunho>>,
}

/// O que se digitou no formulário de Suas IAs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Digitado {
    pub nome: String,
    pub url: String,
    pub variavel: String,
    pub modelo: String,
    pub para_que: String,
    pub limite: String,
}

/// Confere o formulário e devolve a cadastrada pronta para gravar: a nova (o id tirado do nome, sem repetir as que já
/// existem) ou a editada (o id, o modo e o que não está no formulário continuam). O erro vai para a pessoa.
pub fn cadastrar(p: &OutrasIas, editando: Option<&str>, d: &Digitado, imagens: bool) -> Result<PrefPropria, String> {
    use ponte_ias::ajustes::{self as aj, MAX_PROPRIAS};
    let anterior = editando.and_then(|id| p.propria(id));
    if anterior.is_none() && p.proprias.len() >= MAX_PROPRIAS {
        return Err(trf!("no máximo {n} IAs cadastradas", n = MAX_PROPRIAS));
    }
    let limite = limite_digitado(&d.limite).ok_or_else(|| tr!("o limite de chamadas por dia precisa ser um número (0 = sem limite)").to_string())?;
    let id = match anterior {
        Some(a) => a.id.clone(),
        None => {
            let usados: Vec<&str> = p.proprias.iter().map(|x| x.id.as_str()).collect();
            aj::id_do_nome(&d.nome, &usados)
        }
    };
    let nova = PrefPropria {
        id,
        nome: d.nome.trim().to_string(),
        url: d.url.trim().trim_end_matches('/').to_string(),
        variavel: d.variavel.trim().to_string(),
        modelo: d.modelo.trim().to_string(),
        imagens,
        para_que: crate::outras_ias::uma_linha(&d.para_que),
        ia: PrefIa { modo: anterior.map(|a| a.ia.modo.clone()).unwrap_or_default(), limite_diario: limite },
    };
    nova.cadastro().conferir()?;
    Ok(nova)
}

/// O texto numa linha só, cortado no tamanho do "para que serve".
pub fn uma_linha(t: &str) -> String {
    ponte_ias::cortar(&t.split_whitespace().collect::<Vec<_>>().join(" "), ponte_ias::ajustes::MAX_PARA_QUE)
}

/// Grava a cadastrada (a nova no fim; a editada no lugar dela).
pub fn gravar_propria(p: &mut OutrasIas, nova: PrefPropria) {
    match p.proprias.iter_mut().find(|x| x.id == nova.id) {
        Some(x) => *x = nova,
        None => p.proprias.push(nova),
    }
}

/// Remove a cadastrada e as escolhas de Quem faz o quê que a citam.
pub fn remover_propria(p: &mut OutrasIas, id: &str) {
    p.proprias.retain(|x| x.id != id);
    for e in p.quem_faz_o_que.values_mut() {
        if e.principal.is_some_and(|i| i.chave() == id) {
            e.principal = None;
        }
        if e.alternativa.is_some_and(|i| i.chave() == id) {
            e.alternativa = None;
        }
    }
}

impl Campos {
    /// O campo do limite do dia de uma das três (as cadastradas têm o limite no formulário).
    pub fn limite(&self, ia: Ia) -> Option<&Entity<InputState>> {
        match ia {
            Ia::Chatgpt => Some(&self.limite_chatgpt),
            Ia::Gemini => Some(&self.limite_gemini),
            Ia::Nemotron => Some(&self.limite_nemotron),
            Ia::Propria(_) => None,
        }
    }

    /// O campo do modelo "Outro" de uma das três.
    pub fn modelo_outro(&self, ia: Ia) -> Option<&Entity<InputState>> {
        match ia {
            Ia::Chatgpt => Some(&self.modelo_chatgpt),
            Ia::Gemini => Some(&self.modelo_gemini),
            Ia::Nemotron => Some(&self.modelo_nemotron),
            Ia::Propria(_) => None,
        }
    }

    /// O que está digitado no formulário de Suas IAs.
    pub fn digitado(&self, cx: &gpui::App) -> Digitado {
        let v = |c: &Entity<InputState>| c.read(cx).value().to_string();
        Digitado { nome: v(&self.ia_nome), url: v(&self.ia_url), variavel: v(&self.ia_variavel), modelo: v(&self.ia_modelo), para_que: v(&self.ia_para_que), limite: v(&self.ia_limite) }
    }

    /// Abre o formulário: vazio (Adicionar IA) ou com uma cadastrada (Editar).
    pub fn abrir_formulario(&self, propria: Option<&PrefPropria>, window: &mut Window, cx: &mut gpui::App) {
        let limite = propria.map(|p| p.ia.limite_diario).unwrap_or(ponte_ias::ajustes::LIMITE_PADRAO).to_string();
        let valores = [
            (&self.ia_nome, propria.map(|p| p.nome.clone()).unwrap_or_default()),
            (&self.ia_url, propria.map(|p| p.url.clone()).unwrap_or_default()),
            (&self.ia_variavel, propria.map(|p| p.variavel.clone()).unwrap_or_default()),
            (&self.ia_modelo, propria.map(|p| p.modelo.clone()).unwrap_or_default()),
            (&self.ia_para_que, propria.map(|p| p.para_que.clone()).unwrap_or_default()),
            (&self.ia_limite, limite),
        ];
        for (campo, valor) in valores {
            campo.update(cx, |c, cx| c.set_value(valor, window, cx));
        }
        *self.rascunho.borrow_mut() = Rascunho { aberto: true, editando: propria.map(|p| p.id.clone()), imagens: propria.is_some_and(|p| p.imagens), erro: None };
        cx.refresh_windows();
    }

    /// Fecha o formulário sem gravar.
    pub fn fechar_formulario(&self, cx: &mut gpui::App) {
        *self.rascunho.borrow_mut() = Rascunho::default();
        cx.refresh_windows();
    }

    /// Salva o formulário: confere, grava e fecha; com erro, o formulário fica aberto e mostra o erro.
    pub fn salvar_formulario(&self, cx: &mut gpui::App) {
        let d = self.digitado(cx);
        let (editando, imagens) = {
            let r = self.rascunho.borrow();
            (r.editando.clone(), r.imagens)
        };
        let p = Preferencias::global(cx).outras_ias.clone();
        match cadastrar(&p, editando.as_deref(), &d, imagens) {
            Ok(nova) => {
                Preferencias::mudar(cx, move |p| gravar_propria(&mut p.outras_ias, nova));
                *self.rascunho.borrow_mut() = Rascunho::default();
            }
            Err(e) => self.rascunho.borrow_mut().erro = Some(e),
        }
        cx.refresh_windows();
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
                    Preferencias::mudar(cx, |p| {
                        if let Some(a) = p.outras_ias.da_mut(ia) {
                            a.limite_diario = n;
                        }
                    });
                }
            }));
            campo
        };
        let limite_chatgpt = limite(Ia::Chatgpt, window, cx);
        let limite_gemini = limite(Ia::Gemini, window, cx);
        let limite_nemotron = limite(Ia::Nemotron, window, cx);
        // o modelo "Outro" de cada uma das três
        let mut outro = |ia: Ia, valor: String, dica: &str, window: &mut Window, cx: &mut Context<T>| {
            let campo = cx.new(|cx| InputState::new(window, cx).placeholder(dica.to_string()).default_value(valor));
            subs.push(cx.subscribe(&campo, move |_, campo, ev: &InputEvent, cx| {
                if let InputEvent::Change = ev {
                    let v = campo.read(cx).value().trim().to_string();
                    Preferencias::mudar(cx, move |p| match ia {
                        Ia::Chatgpt => p.outras_ias.modelo_chatgpt_outro = v,
                        Ia::Gemini => p.outras_ias.modelo_gemini_outro = v,
                        _ => p.outras_ias.modelo_nemotron_outro = v,
                    });
                }
            }));
            campo
        };
        let modelo_nemotron = outro(Ia::Nemotron, p.modelo_nemotron_outro.clone(), tr!("org/modelo"), window, cx);
        let modelo_chatgpt = outro(Ia::Chatgpt, p.modelo_chatgpt_outro.clone(), "gpt-6.2-sol", window, cx);
        let modelo_gemini = outro(Ia::Gemini, p.modelo_gemini_outro.clone(), "gemini-4-hydrogen-high", window, cx);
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
        // o formulário de Suas IAs: só grava no Salvar
        let mut campo = |dica: &str| cx.new(|cx| InputState::new(window, cx).placeholder(dica.to_string()));
        let ia_nome = campo(tr!("por exemplo, DeepSeek"));
        let ia_url = campo("https://api.exemplo.com/v1");
        let ia_variavel = campo("DEEPSEEK_API_KEY");
        let ia_modelo = campo(tr!("o id do modelo no serviço"));
        let ia_para_que = campo(tr!("por exemplo: segunda opinião barata sobre código; traduções"));
        let ia_limite = campo("20");
        let campos = Campos {
            limite_chatgpt,
            limite_gemini,
            limite_nemotron,
            modelo_nemotron,
            modelo_chatgpt,
            modelo_gemini,
            guia,
            ia_nome,
            ia_url,
            ia_variavel,
            ia_modelo,
            ia_para_que,
            ia_limite,
            rascunho: Rc::default(),
        };
        (campos, subs)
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

    fn digitado(nome: &str) -> Digitado {
        Digitado {
            nome: nome.into(),
            url: " https://api.exemplo.com/v1/ ".into(),
            variavel: "EXEMPLO_API_KEY".into(),
            modelo: "exemplo-chat-v2".into(),
            para_que: "  resumos\n baratos ".into(),
            limite: "15".into(),
        }
    }

    #[test]
    fn cadastrar_editar_e_remover_uma_ia() {
        use ponte_ias::roteamento::Escolha;
        let mut p = OutrasIas::default();
        // nova: o id do nome, o endereço sem a barra do fim, desligada, o limite digitado
        let a = cadastrar(&p, None, &digitado("Exemplo IA"), true).unwrap();
        assert_eq!((a.id.as_str(), a.url.as_str(), a.para_que.as_str(), a.imagens, a.ia.limite_diario), ("exemplo_ia", "https://api.exemplo.com/v1", "resumos baratos", true, 15));
        assert_eq!(ponte_ias::Modo::da_chave(&a.ia.modo), ponte_ias::Modo::Desligado);
        gravar_propria(&mut p, a);
        // o mesmo nome de novo: outro id
        let b = cadastrar(&p, None, &digitado("Exemplo IA"), false).unwrap();
        assert_eq!(b.id, "exemplo_ia_2");
        gravar_propria(&mut p, b);
        // editar: o id e o modo continuam, mesmo com outro nome
        p.proprias[0].ia.modo = "auto".into();
        let mut d = digitado("Outro Nome");
        d.modelo = "exemplo-chat-v3".into();
        let e = cadastrar(&p, Some("exemplo_ia"), &d, true).unwrap();
        assert_eq!((e.id.as_str(), e.nome.as_str(), e.ia.modo.as_str(), e.modelo.as_str()), ("exemplo_ia", "Outro Nome", "auto", "exemplo-chat-v3"));
        gravar_propria(&mut p, e);
        assert_eq!(p.proprias.len(), 2);
        // os erros: o endereço, a variável, o modelo, o nome, o limite
        for (campo, valor, trecho) in [
            ("url", "http://api.exemplo.com", "https://"),
            ("url", "https://u:s@api.exemplo.com", "@"),
            ("variavel", "PATH", "sistema"),
            ("modelo", "a b", "modelo"),
            ("nome", "", "nome"),
            ("limite", "muitos", "número"),
        ] {
            let mut d = digitado("Mais Uma");
            match campo {
                "url" => d.url = valor.into(),
                "variavel" => d.variavel = valor.into(),
                "modelo" => d.modelo = valor.into(),
                "nome" => d.nome = valor.into(),
                _ => d.limite = valor.into(),
            }
            let erro = cadastrar(&p, None, &d, false).unwrap_err();
            assert!(erro.contains(trecho), "{campo}: {erro}");
        }
        // no máximo 8
        let mut cheia = OutrasIas::default();
        for n in 0..ponte_ias::ajustes::MAX_PROPRIAS {
            let x = cadastrar(&cheia, None, &digitado(&format!("IA {n}")), false).unwrap();
            gravar_propria(&mut cheia, x);
        }
        assert!(cadastrar(&cheia, None, &digitado("Nona"), false).unwrap_err().contains("no máximo"));
        assert!(cadastrar(&cheia, Some("ia_0"), &digitado("IA 0"), false).is_ok());
        // remover: sai das escolhas de Quem faz o quê
        let ia = ponte_ias::Ia::da_chave("exemplo_ia").unwrap();
        p.quem_faz_o_que.insert("volume".into(), Escolha { principal: Some(ia), alternativa: Some(ponte_ias::Ia::Nemotron) });
        remover_propria(&mut p, "exemplo_ia");
        assert_eq!(p.proprias.len(), 1);
        assert_eq!(p.quem_faz_o_que["volume"], Escolha { principal: None, alternativa: Some(ponte_ias::Ia::Nemotron) });
    }

    #[test]
    fn a_chave_de_cada_ia() {
        let mut p = OutrasIas::default();
        assert!(tem_chave(&p, Ia::Chatgpt) && tem_chave(&p, Ia::Gemini));
        // uma cadastrada sem cadastro, ou com uma variável que ninguém tem: sem chave
        let ia = Ia::da_chave("exemplo_chave").unwrap();
        assert!(!tem_chave(&p, ia));
        p.proprias.push(PrefPropria { id: "exemplo_chave".into(), variavel: "ESCRITORIO_TESTE_VARIAVEL_QUE_NAO_EXISTE".into(), ..Default::default() });
        assert!(!tem_chave(&p, ia));
    }
}
