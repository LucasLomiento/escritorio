//! O terminal encaixado embaixo da IDE (como o painel do VS Code): as abas abertas nele (as sessões do Claude e os
//! terminais comuns), qual fica à vista depois de fechar uma e a altura do painel. Só a lógica: quem desenha é a
//! conversa (`conversa.rs`, a mesma vista da janela flutuante) e a principal (o lugar e a borda de arrastar).

use crate::lugar_conversa::Lugar;
use serde::{Deserialize, Serialize};

/// Uma aba do painel: a sessão do Claude de um agente ou um terminal comum (o id do pty do shell).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tipo", content = "id", rename_all = "camelCase")]
pub enum Aba {
    Claude(String),
    Shell(String),
}

/// Põe a aba no fim, se ainda não estiver aberta (abrir de novo só a mostra).
pub fn abrir(abas: &mut Vec<Aba>, aba: Aba) {
    if !abas.contains(&aba) {
        abas.push(aba);
    }
}

/// A aba que fica à vista depois de fechar `fechada`: a atual, se for outra; senão a da direita e, na ponta, a da
/// esquerda (como no VS Code). `None`: não sobrou nenhuma.
pub fn depois_de_fechar(abas: &[Aba], fechada: &Aba, atual: Option<&Aba>) -> Option<Aba> {
    if let Some(a) = atual.filter(|a| *a != fechada && abas.contains(a)) {
        return Some(a.clone());
    }
    let restantes: Vec<&Aba> = abas.iter().filter(|a| *a != fechada).collect();
    let i = abas.iter().position(|a| a == fechada).unwrap_or(0);
    // a da direita ocupa o índice da fechada; sem ela, a última (a da esquerda)
    restantes.get(i).or(restantes.last()).map(|a| (*a).clone())
}

/// O id da aba no arrasto (`crate::ide::ArrastoAba`, o mesmo das abas do editor): a sessão do Claude é
/// `conversa:<agente>`, como a aba dela no editor (arrastada para lá, vira uma); o terminal comum, `shell:<pty>`.
pub fn id_de_arrasto(a: &Aba) -> String {
    match a {
        Aba::Claude(id) => crate::ide::id_da_conversa(id),
        Aba::Shell(id) => format!("shell:{id}"),
    }
}

/// A aba de volta pelo id do arrasto.
pub fn aba_do_arrasto(id: &str) -> Option<Aba> {
    if let Some(a) = crate::ide::agente_do_id(id) {
        return Some(Aba::Claude(a.to_string()));
    }
    id.strip_prefix("shell:").filter(|a| !a.is_empty()).map(|a| Aba::Shell(a.to_string()))
}

/// Onde a aba arrastada cai: antes desta aba ou, `None`, no fim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alvo {
    pub antes: Option<Aba>,
}

/// O alvo de soltar sobre a aba `i` das que aparecem: na metade da esquerda, antes dela; na da direita, antes da
/// seguinte (ou no fim).
pub fn alvo_sobre(visiveis: &[Aba], i: usize, metade_direita: bool) -> Alvo {
    let j = if metade_direita { i + 1 } else { i };
    Alvo { antes: visiveis.get(j).cloned() }
}

/// Leva `qual` para o alvo, na lista toda (as abas que não aparecem ficam onde estão). `false`: nada mudou.
pub fn mover(abas: &mut Vec<Aba>, qual: &Aba, alvo: &Alvo) -> bool {
    let Some(de) = abas.iter().position(|a| a == qual) else { return false };
    if alvo.antes.as_ref() == Some(qual) {
        return false;
    }
    let antes = abas.clone();
    let a = abas.remove(de);
    let pos = alvo.antes.as_ref().and_then(|x| abas.iter().position(|b| b == x)).unwrap_or(abas.len());
    abas.insert(pos, a);
    *abas != antes
}

/// As abas que "Fechar as outras" fecha: todas as que aparecem menos `qual`.
pub fn outras(visiveis: &[Aba], qual: &Aba) -> Vec<Aba> {
    visiveis.iter().filter(|a| *a != qual).cloned().collect()
}

/// As abas que "Fechar as da direita" fecha: as que aparecem depois de `qual`.
pub fn a_direita(visiveis: &[Aba], qual: &Aba) -> Vec<Aba> {
    visiveis.iter().skip_while(|a| *a != qual).skip(1).cloned().collect()
}

/// As abas que "Fechar todos os terminais" fecha: as dos terminais comuns (as sessões do Claude ficam).
pub fn terminais(visiveis: &[Aba]) -> Vec<Aba> {
    visiveis.iter().filter(|a| matches!(a, Aba::Shell(_))).cloned().collect()
}

/// O que fica de um terminal comum para abrir outro igual: o reaberto com "Reabrir aba fechada" (Ctrl+Shift+T; o shell
/// foi encerrado ao fechar) e o guardado com as abas (no `interface.json` e no `ide-abas.json`) que volta novo quando o
/// shell dele não existe mais ao reabrir o app (reiniciou o computador, o guardião caiu), como o "persistent sessions"
/// do VS Code. A pasta é a de abertura, a conta, o nome dado, o shell com que abriu (o programa e os argumentos;
/// `None`: o das Configurações) e a cor e o ícone da aba.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TerminalGuardado {
    pub cwd: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conta: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nome: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "ou_nada")]
    pub shell: Option<(std::path::PathBuf, Vec<String>)>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "ou_nada")]
    pub cor: Option<CorTerminal>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "ou_nada")]
    pub icone: Option<IconeTerminal>,
}

impl TerminalGuardado {
    /// A cor e o ícone da aba.
    pub fn marca(&self) -> Marca {
        Marca { cor: self.cor, icone: self.icone }
    }
}

/// Um valor que esta versão não entende (uma cor de uma versão mais nova, um shell escrito de outro jeito) vira `None`,
/// sem estragar o resto do que foi guardado.
pub fn ou_nada<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(v).ok())
}

/// A cor de uma aba de terminal ("Change Color" do VS Code): uma das cores ANSI do tema do terminal. Pinta o ícone e
/// uma risca embaixo da aba, no painel e no editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CorTerminal {
    Vermelho,
    Verde,
    Amarelo,
    Azul,
    Roxo,
    Ciano,
}

impl CorTerminal {
    pub const TODAS: [CorTerminal; 6] = [CorTerminal::Vermelho, CorTerminal::Verde, CorTerminal::Amarelo, CorTerminal::Azul, CorTerminal::Roxo, CorTerminal::Ciano];

    /// O nome no menu, em português (`traducao::traduzir` ao mostrar).
    pub fn nome(self) -> &'static str {
        match self {
            CorTerminal::Vermelho => tm!("Vermelho"),
            CorTerminal::Verde => tm!("Verde"),
            CorTerminal::Amarelo => tm!("Amarelo"),
            CorTerminal::Azul => tm!("Azul"),
            CorTerminal::Roxo => tm!("Roxo"),
            CorTerminal::Ciano => tm!("Ciano"),
        }
    }

    /// A cor ANSI do tema do terminal (1 vermelho … 6 ciano, como o `terminal.ansiRed`… do VS Code).
    pub fn indice_ansi(self) -> usize {
        match self {
            CorTerminal::Vermelho => 1,
            CorTerminal::Verde => 2,
            CorTerminal::Amarelo => 3,
            CorTerminal::Azul => 4,
            CorTerminal::Roxo => 5,
            CorTerminal::Ciano => 6,
        }
    }
}

/// O ícone de uma aba de terminal ("Change Icon" do VS Code): os do Lucide que vêm com o gpui-kit (`icons/<nome>.svg`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IconeTerminal {
    Terminal,
    Servidor,
    Rodar,
    Teste,
    Build,
    Banco,
    Globo,
    Bug,
}

impl IconeTerminal {
    pub const TODOS: [IconeTerminal; 8] = [
        IconeTerminal::Terminal,
        IconeTerminal::Servidor,
        IconeTerminal::Rodar,
        IconeTerminal::Teste,
        IconeTerminal::Build,
        IconeTerminal::Banco,
        IconeTerminal::Globo,
        IconeTerminal::Bug,
    ];

    /// O nome no menu, em português (`traducao::traduzir` ao mostrar).
    pub fn nome(self) -> &'static str {
        match self {
            IconeTerminal::Terminal => tm!("Terminal"),
            IconeTerminal::Servidor => tm!("Servidor"),
            IconeTerminal::Rodar => tm!("Rodar"),
            IconeTerminal::Teste => tm!("Teste"),
            IconeTerminal::Build => tm!("Build"),
            IconeTerminal::Banco => tm!("Banco de dados"),
            IconeTerminal::Globo => tm!("Globo"),
            IconeTerminal::Bug => tm!("Bug"),
        }
    }

    /// O arquivo do ícone (os do gpui-kit: `gpui_kit::assets::AllAssets`).
    pub fn svg(self) -> &'static str {
        match self {
            IconeTerminal::Terminal => "icons/square-terminal.svg",
            IconeTerminal::Servidor => "icons/server.svg",
            IconeTerminal::Rodar => "icons/play.svg",
            IconeTerminal::Teste => "icons/flask-conical.svg",
            IconeTerminal::Build => "icons/hammer.svg",
            IconeTerminal::Banco => "icons/database.svg",
            IconeTerminal::Globo => "icons/globe.svg",
            IconeTerminal::Bug => "icons/bug.svg",
        }
    }
}

/// A cor e o ícone dados a uma aba de terminal (os dois `None`: os de sempre).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Marca {
    pub cor: Option<CorTerminal>,
    pub icone: Option<IconeTerminal>,
}

impl Marca {
    pub fn vazia(&self) -> bool {
        self.cor.is_none() && self.icone.is_none()
    }
}

/// O que fazer com um terminal guardado (nas abas do painel ou do editor) que ainda não tem a tela aqui.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decisao {
    /// A lista dos terminais ainda não está completa (o app acabou de abrir e procura os guardiões): esperar.
    Esperar,
    /// O shell existe (o guardião segurou): volta o mesmo, com a tela.
    Volta,
    /// O shell não existe mais: volta um terminal novo, igual (a pasta, o nome, o shell, a cor, o ícone e o lugar).
    Novo,
    /// O shell não existe mais e "Restaurar terminais ao abrir o app" está desligado: a aba sai.
    Sai,
}

/// O terminal guardado que ainda não tem a tela: `existe` (vivo na lista dos terminais), `pronta` (a lista já tem os
/// guardiões achados ao abrir o app) e `restaurar` (a preferência).
pub fn decidir(existe: bool, pronta: bool, restaurar: bool) -> Decisao {
    match (existe, pronta, restaurar) {
        (true, _, _) => Decisao::Volta,
        (false, false, _) => Decisao::Esperar,
        (false, true, true) => Decisao::Novo,
        (false, true, false) => Decisao::Sai,
    }
}

/// O terminal novo (`novo`) toma o lugar do guardado que não voltou (`velho`): a mesma aba (a posição) ou o mesmo lugar
/// no grupo dividido (com a largura e, se era ele, o ativo).
pub fn trocar_terminal(abas: &mut [Aba], divs: &mut [Divisao], velho: &str, novo: &str) {
    trocar_aba(abas, &Aba::Shell(velho.to_string()), Aba::Shell(novo.to_string()));
    for d in divs.iter_mut() {
        for t in d.terminais.iter_mut().filter(|t| *t == velho) {
            *t = novo.to_string();
        }
        if d.ativo == velho {
            d.ativo = novo.to_string();
        }
    }
}

/// O que se guarda de cada terminal do painel, lido do `interface.json`: o `terminais` (desde esta versão) e, das
/// versões anteriores, só o nome (`nomesTerminais`). Só os das abas (`ids`); sem nada guardado, um vazio (a pasta fica
/// para quem restaura: a do projeto).
pub fn guardados_do_painel(
    terminais: &std::collections::HashMap<String, TerminalGuardado>,
    nomes: &std::collections::HashMap<String, String>,
    ids: &[String],
) -> std::collections::HashMap<String, TerminalGuardado> {
    ids.iter()
        .map(|id| {
            let mut g = terminais.get(id).cloned().unwrap_or_default();
            if g.nome.is_none() {
                g.nome = nomes.get(id).cloned();
            }
            (id.clone(), g)
        })
        .collect()
}

/// Quantas abas fechadas ficam guardadas para reabrir (as mais antigas saem).
pub const MAX_FECHADAS: usize = 20;

/// Guarda a aba fechada no topo da pilha (a próxima a reabrir), com no máximo `MAX_FECHADAS`.
pub fn guardar_fechada<T>(pilha: &mut Vec<T>, fechada: T) {
    pilha.push(fechada);
    let n = pilha.len();
    if n > MAX_FECHADAS {
        pilha.drain(..n - MAX_FECHADAS);
    }
}

/// O tamanho máximo do nome dado a uma aba de terminal.
pub const NOME_MAX: usize = 60;

/// O nome digitado em "Renomear…" da aba do terminal: sem os espaços das pontas, numa linha, até `NOME_MAX`
/// caracteres. Vazio (`None`): a aba volta ao nome da pasta.
pub fn nome_dado(texto: &str) -> Option<String> {
    let limpo: String = texto.split_whitespace().collect::<Vec<_>>().join(" ");
    let limpo: String = limpo.chars().take(NOME_MAX).collect();
    (!limpo.is_empty()).then_some(limpo)
}

/// Uma opção do menu do botão direito numa aba (do painel ou, a de uma sessão do Claude, do editor). `Sep` é o
/// separador. Quem monta o menu dá o texto e a ação de cada uma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opcao {
    Sep,
    // ---- a aba de um terminal comum
    Renomear,
    /// "Mudar cor…" e "Mudar ícone…" (o "Change Color" e o "Change Icon" do VS Code): abrem o menu das cores / dos
    /// ícones no lugar deste.
    MudarCor,
    MudarIcone,
    /// Dividir o terminal (outro lado a lado, na mesma pasta).
    Dividir,
    Limpar,
    CopiarPasta,
    Fechar,
    /// Fecha todos os terminais do grupo (a aba dividida).
    FecharGrupo,
    FecharOutras,
    FecharDireita,
    FecharTerminais,
    /// O terminal comum vai para uma aba da área dos editores ("Move Terminal into Editor Area" do VS Code).
    MoverParaEditor,
    /// O terminal comum da aba do editor volta para o painel de baixo.
    MoverParaPainel,
    /// "Reabrir aba fechada" (Ctrl+Shift+T): a última fechada ali (no editor, o arquivo, a conversa ou o terminal; no
    /// painel, o terminal).
    Reabrir,
    // ---- a aba de uma sessão do Claude
    MoverPara(Lugar),
    /// A sessão no terminal daqui vai para a conversa (só com o Claude parado entre turnos: `esperar` o desliga).
    AbrirNaConversa { esperar: bool },
    /// A conversa nativa vai para o terminal (o mesmo `esperar`).
    AbrirNoTerminal { esperar: bool },
    RenomearSessao,
    Bifurcar,
    Continuar,
    /// O segundo clique (`confirmando`) é que encerra, como o botão da barra.
    Encerrar { confirmando: bool },
    CopiarId,
    Revelar,
    FecharAba,
    FecharOutrasAbas,
}

/// Onde está a aba do terminal, para o menu dela.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TerminalNaFaixa {
    /// Há outras abas (de qualquer tipo) / alguma à direita dela.
    pub outras: bool,
    pub a_direita: bool,
    /// Ele está vivo aqui (com a tela: dá para limpar e dividir).
    pub com_tela: bool,
    /// A aba é um grupo de terminais divididos (o "Fechar" fecha o ativo; "Fechar o grupo", todos).
    pub dividido: bool,
    /// A área dos editores está aberta (o terminal pode ir para uma aba dela).
    pub editor: bool,
    /// Há aba fechada para reabrir.
    pub reabrir: bool,
}

/// O menu da aba de um terminal comum: Renomear…, Mudar cor…, Mudar ícone…, Dividir, Limpar terminal, Copiar caminho da pasta e os de fechar
/// (só os que fecham alguma coisa). Numa aba dividida, valem para o terminal ativo dela.
pub fn opcoes_do_terminal(t: TerminalNaFaixa) -> Vec<Opcao> {
    use Opcao::*;
    let mut v = vec![Renomear, MudarCor, MudarIcone, Sep];
    if t.com_tela {
        v.extend([Dividir, Limpar]);
    }
    v.push(CopiarPasta);
    if t.editor && t.com_tela {
        v.extend([Sep, MoverParaEditor]);
    }
    v.extend([Sep, Fechar]);
    if t.dividido {
        v.push(FecharGrupo);
    }
    if t.outras {
        v.push(FecharOutras);
    }
    if t.a_direita {
        v.push(FecharDireita);
    }
    v.push(FecharTerminais);
    if t.reabrir {
        v.extend([Sep, Reabrir]);
    }
    sem_sobras(v)
}

/// O menu da aba de um terminal comum na área dos editores: Renomear…, Mudar cor…, Mudar ícone…, Limpar terminal, Copiar caminho da pasta, Mover
/// para o painel, Fechar (encerra o shell), Fechar as outras abas (as do grupo) e Reabrir aba fechada. Sem dividir: no
/// editor, cada terminal fica numa aba (como no VS Code).
pub fn opcoes_do_terminal_no_editor(com_tela: bool, outras: bool, reabrir: bool) -> Vec<Opcao> {
    use Opcao::*;
    let mut v = vec![Renomear, MudarCor, MudarIcone, Sep];
    if com_tela {
        v.push(Limpar);
    }
    v.extend([CopiarPasta, Sep]);
    if com_tela {
        v.extend([MoverParaPainel, Sep]);
    }
    v.push(Fechar);
    if outras {
        v.push(FecharOutrasAbas);
    }
    if reabrir {
        v.extend([Sep, Reabrir]);
    }
    sem_sobras(v)
}

/// Em que modo a sessão roda neste app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modo {
    /// O Claude Code de verdade num terminal daqui.
    Terminal,
    /// A conversa nativa (como a extensão do VS Code).
    Conversa,
}

/// O que o menu da aba de uma sessão do Claude precisa saber dela.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EstadoSessao {
    /// Onde a aba está (o "Mover para" oferece os outros dois lugares).
    pub lugar: Lugar,
    /// Dá para mudar de lugar (a conversa sabe pedir à principal).
    pub mover: bool,
    /// O agente principal de uma sessão do Claude (não um subagente, nem o Codex): as ações de sessão valem.
    pub claude: bool,
    /// A sessão acabou (o agente está parado na sala).
    pub parado: bool,
    /// Trabalhando agora (a troca de modo espera o turno acabar).
    pub trabalhando: bool,
    /// O modo da sessão viva aberta neste app (`None`: aberta fora dele, ou parada).
    pub modo: Option<Modo>,
    /// Tem o id da sessão do Claude Code.
    pub com_id: bool,
    /// A principal sabe renomear e revelar o agente (fora da janela separada).
    pub renomear: bool,
    pub revelar: bool,
    /// Há outras abas onde ela está (para "Fechar as outras abas").
    pub outras: bool,
    /// "Encerrar sessão" já foi clicado uma vez (o menu volta pedindo a confirmação).
    pub confirmando: bool,
    /// Sessão de outra IA (o programa dela no terminal, no lugar do Claude Code): das ações de sessão, só Encerrar.
    pub outra_ia: bool,
}

/// O menu da aba de uma sessão do Claude: Mover para, a troca de modo, Renomear sessão…, Bifurcar, Continuar (só
/// parada) ou Encerrar (só rodando), Copiar id da sessão, Revelar no escritório e os de fechar a aba (a sessão continua).
pub fn opcoes_da_sessao(e: &EstadoSessao) -> Vec<Opcao> {
    use Opcao::*;
    let mut v = Vec::new();
    if e.mover {
        v.extend(Lugar::TODOS.into_iter().filter(|l| *l != e.lugar).map(MoverPara));
        v.push(Sep);
    }
    if e.claude && !e.parado {
        match e.modo {
            Some(Modo::Terminal) => v.push(AbrirNaConversa { esperar: e.trabalhando }),
            Some(Modo::Conversa) => v.push(AbrirNoTerminal { esperar: e.trabalhando }),
            None => {}
        }
    }
    if e.claude && e.renomear {
        v.push(RenomearSessao);
    }
    v.push(Sep);
    if e.claude {
        v.push(Bifurcar);
        v.push(if e.parado { Continuar } else { Encerrar { confirmando: e.confirmando } });
        v.push(Sep);
    } else if e.outra_ia && !e.parado {
        v.push(Encerrar { confirmando: e.confirmando });
        v.push(Sep);
    }
    if e.com_id {
        v.push(CopiarId);
    }
    if e.revelar {
        v.push(Revelar);
    }
    v.extend([Sep, FecharAba]);
    if e.outras {
        v.push(FecharOutrasAbas);
    }
    sem_sobras(v)
}

/// Sem separador no começo, no fim nem dois seguidos.
fn sem_sobras(v: Vec<Opcao>) -> Vec<Opcao> {
    let mut out: Vec<Opcao> = Vec::with_capacity(v.len());
    for o in v {
        if o == Opcao::Sep && out.last().is_none_or(|u| *u == Opcao::Sep) {
            continue;
        }
        out.push(o);
    }
    if out.last() == Some(&Opcao::Sep) {
        out.pop();
    }
    out
}

// ------------------------------------------------------------ terminais divididos lado a lado

/// Terminais comuns divididos lado a lado numa aba do painel (o "Split Terminal" do VS Code): os ptys da esquerda para
/// a direita, a fração da largura de cada um (somam 1) e o ativo (o último clicado; o teclado vai para ele). A aba é a
/// do primeiro (`Aba::Shell(terminais[0])`); com um só, o grupo deixa de existir e a aba volta a ser a de um terminal.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Divisao {
    pub terminais: Vec<String>,
    pub larguras: Vec<f32>,
    #[serde(default)]
    pub ativo: String,
}

impl Divisao {
    /// O terminal que dá nome (e id) à aba.
    pub fn cabeca(&self) -> &str {
        &self.terminais[0]
    }

    /// O ativo do grupo (o primeiro, se o guardado não está mais nele).
    pub fn ativo(&self) -> &str {
        if self.terminais.contains(&self.ativo) { &self.ativo } else { self.cabeca() }
    }
}

/// O valor do arrasto da divisória entre dois terminais divididos (onde começou fica na conversa).
#[derive(Clone, Copy, Debug)]
pub struct ArrastoDivisoria;

/// A largura da divisória entre dois terminais (a faixa que pega o mouse; a linha no meio tem 1 px).
pub const LARGURA_DIVISORIA: f32 = 7.;
/// O mínimo de cada terminal dividido, ao arrastar a divisória.
pub const LARGURA_MIN_TERMINAL: f32 = 80.;

/// O grupo em que o terminal está.
pub fn grupo_de<'a>(divs: &'a [Divisao], id: &str) -> Option<&'a Divisao> {
    divs.iter().find(|d| d.terminais.iter().any(|t| t == id))
}

/// A aba do terminal: a do grupo dele (o primeiro) ou ele mesmo.
pub fn cabeca_de(divs: &[Divisao], id: &str) -> String {
    grupo_de(divs, id).map(|d| d.cabeca().to_string()).unwrap_or_else(|| id.to_string())
}

/// Os terminais da aba de `cabeca`, da esquerda para a direita (só ele, fora de um grupo).
pub fn terminais_da_aba(divs: &[Divisao], cabeca: &str) -> Vec<String> {
    match divs.iter().find(|d| d.cabeca() == cabeca) {
        Some(d) => d.terminais.clone(),
        None => vec![cabeca.to_string()],
    }
}

/// Todos os terminais comuns das abas (os divididos também), na ordem das abas.
pub fn todos_os_terminais(abas: &[Aba], divs: &[Divisao]) -> Vec<String> {
    abas.iter().filter_map(|a| if let Aba::Shell(id) = a { Some(terminais_da_aba(divs, id)) } else { None }).flatten().collect()
}

/// "Dividir": o terminal `novo` entra logo à direita do `ativo`, com metade da largura dele (como no VS Code), e fica
/// ativo. Fora de um grupo, os dois formam um, meio a meio.
pub fn dividir(divs: &mut Vec<Divisao>, ativo: &str, novo: &str) {
    match divs.iter_mut().find(|d| d.terminais.iter().any(|t| t == ativo)) {
        Some(d) => {
            let i = d.terminais.iter().position(|t| t == ativo).unwrap_or(0);
            let metade = d.larguras.get(i).copied().unwrap_or(0.5) / 2.;
            if let Some(l) = d.larguras.get_mut(i) {
                *l = metade;
            }
            d.terminais.insert(i + 1, novo.to_string());
            d.larguras.insert((i + 1).min(d.larguras.len()), metade);
            d.larguras = normalizar(&d.larguras, d.terminais.len());
            d.ativo = novo.to_string();
        }
        None => divs.push(Divisao { terminais: vec![ativo.to_string(), novo.to_string()], larguras: vec![0.5, 0.5], ativo: novo.to_string() }),
    }
}

/// O que fica de um grupo depois de tirar um dos terminais dele.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saida {
    /// Saiu o primeiro: a aba passa a ser deste.
    pub nova_cabeca: Option<String>,
    /// O que fica ativo no lugar dele (o da esquerda; na ponta, o da direita).
    pub vizinho: String,
}

/// Tira o terminal do grupo dele: a largura vai para o vizinho; com um só sobrando, o grupo some. `None`: não estava
/// num grupo.
pub fn tirar(divs: &mut Vec<Divisao>, id: &str) -> Option<Saida> {
    let g = divs.iter().position(|d| d.terminais.iter().any(|t| t == id))?;
    let d = &mut divs[g];
    let i = d.terminais.iter().position(|t| t == id)?;
    d.terminais.remove(i);
    let l = if i < d.larguras.len() { d.larguras.remove(i) } else { 0. };
    let v = i.saturating_sub(1);
    if let Some(x) = d.larguras.get_mut(v) {
        *x += l;
    }
    d.larguras = normalizar(&d.larguras, d.terminais.len());
    let vizinho = d.terminais.get(v).cloned().unwrap_or_default();
    if d.ativo == id {
        d.ativo = vizinho.clone();
    }
    let nova_cabeca = (i == 0).then(|| d.terminais.first().cloned()).flatten();
    if d.terminais.len() < 2 {
        divs.remove(g);
    }
    Some(Saida { nova_cabeca, vizinho })
}

/// A aba `de` passa a ser `para`, no mesmo lugar (o primeiro terminal do grupo fechou).
pub fn trocar_aba(abas: &mut [Aba], de: &Aba, para: Aba) {
    if let Some(a) = abas.iter_mut().find(|a| *a == de) {
        *a = para;
    }
}

/// As larguras arrumadas: uma por terminal, nenhuma vazia, somando 1 (as do arquivo podem vir erradas).
pub fn normalizar(larguras: &[f32], n: usize) -> Vec<f32> {
    if n == 0 {
        return Vec::new();
    }
    let mut v: Vec<f32> = (0..n).map(|i| larguras.get(i).copied().filter(|l| l.is_finite() && *l > 0.).unwrap_or(1. / n as f32)).collect();
    let soma: f32 = v.iter().sum();
    v.iter_mut().for_each(|l| *l /= soma);
    v
}

/// As larguras depois de arrastar a divisória `i` (entre o terminal `i` e o `i + 1`) por `dx` px, numa área de
/// `total` px para os terminais: só os dois vizinhos mudam, e nenhum fica com menos de `LARGURA_MIN_TERMINAL` (ou da
/// metade dos dois, numa área estreita).
pub fn arrastar_divisoria(larguras: &[f32], i: usize, dx: f32, total: f32) -> Vec<f32> {
    let mut l = larguras.to_vec();
    if i + 1 >= l.len() || total <= 0. || !dx.is_finite() {
        return l;
    }
    let par = l[i] + l[i + 1];
    let min = (LARGURA_MIN_TERMINAL / total).min(par / 2.);
    let esq = (l[i] + dx / total).clamp(min, par - min);
    l[i] = esq;
    l[i + 1] = par - esq;
    l
}

/// Os grupos guardados que ainda valem com as abas: os de uma aba de terminal aberta, sem terminal repetido, com as
/// larguras arrumadas.
pub fn divisoes_validas(divs: &[Divisao], abas: &[Aba]) -> Vec<Divisao> {
    let mut vistos = std::collections::HashSet::new();
    divs.iter()
        .filter(|d| d.terminais.len() >= 2 && abas.contains(&Aba::Shell(d.terminais[0].clone())))
        .filter(|d| d.terminais.iter().all(|t| vistos.insert(t.clone())))
        .map(|d| Divisao { larguras: normalizar(&d.larguras, d.terminais.len()), ..d.clone() })
        .collect()
}

/// O valor do arrasto da borda de cima do painel (a altura no começo fica na principal).
#[derive(Clone, Copy, Debug)]
pub struct ArrastoPainel;

/// Altura do painel ao ligar pela primeira vez.
pub const ALTURA_PADRAO: f32 = 340.;
/// O mínimo do painel (a barra, as ferramentas e umas linhas do terminal).
pub const ALTURA_MIN: f32 = 140.;
/// O que fica do editor acima do painel, no mínimo.
pub const EDITOR_MIN: f32 = 120.;

/// A altura do painel cabendo em `disponivel` (a área central): nem menor que o mínimo, nem cobrindo o editor todo.
pub fn limitar_altura(altura: f32, disponivel: f32) -> f32 {
    let max = (disponivel - EDITOR_MIN).max(ALTURA_MIN);
    if altura.is_finite() { altura.clamp(ALTURA_MIN, max) } else { ALTURA_PADRAO.clamp(ALTURA_MIN, max) }
}

/// O nome curto do terminal comum: a última pasta do caminho (no Windows ou fora dele).
pub fn nome_da_pasta(cwd: &str) -> String {
    let limpo = cwd.trim_end_matches(['/', '\\']);
    let nome = limpo.rsplit(['/', '\\']).next().unwrap_or(limpo);
    if nome.is_empty() { cwd.to_string() } else { nome.to_string() }
}

/// Os números para nomes repetidos, na ordem: `None` na primeira vez, 2, 3… a partir da segunda.
pub fn numerar<'a>(nomes: impl IntoIterator<Item = &'a str>) -> Vec<Option<usize>> {
    let mut vistos: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    nomes
        .into_iter()
        .map(|n| {
            let c = vistos.entry(n).or_insert(0);
            *c += 1;
            (*c > 1).then_some(*c)
        })
        .collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    fn c(id: &str) -> Aba {
        Aba::Claude(id.into())
    }
    fn s(id: &str) -> Aba {
        Aba::Shell(id.into())
    }

    #[test]
    fn abrir_de_novo_nao_repete_a_aba() {
        let mut v = vec![c("a")];
        abrir(&mut v, s("1"));
        abrir(&mut v, c("a"));
        assert_eq!(v, vec![c("a"), s("1")]);
    }

    #[test]
    fn fechar_a_atual_passa_para_a_da_direita_e_na_ponta_para_a_da_esquerda() {
        let v = vec![c("a"), s("1"), c("b")];
        assert_eq!(depois_de_fechar(&v, &s("1"), Some(&s("1"))), Some(c("b")));
        assert_eq!(depois_de_fechar(&v, &c("b"), Some(&c("b"))), Some(s("1")));
        assert_eq!(depois_de_fechar(&v, &c("a"), Some(&c("a"))), Some(s("1")));
        // fechar outra mantém a atual
        assert_eq!(depois_de_fechar(&v, &c("a"), Some(&c("b"))), Some(c("b")));
        // sem atual, a vizinha da fechada
        assert_eq!(depois_de_fechar(&v, &c("a"), None), Some(s("1")));
        assert_eq!(depois_de_fechar(&[c("a")], &c("a"), Some(&c("a"))), None);
    }

    #[test]
    fn altura_fica_entre_o_minimo_e_o_que_deixa_o_editor() {
        assert_eq!(limitar_altura(50., 800.), ALTURA_MIN);
        assert_eq!(limitar_altura(5000., 800.), 800. - EDITOR_MIN);
        assert_eq!(limitar_altura(300., 800.), 300.);
        // janela baixa demais: o mínimo vence
        assert_eq!(limitar_altura(300., 200.), ALTURA_MIN);
        assert_eq!(limitar_altura(f32::NAN, 800.), ALTURA_PADRAO);
    }

    #[test]
    fn nome_do_shell_e_a_ultima_pasta() {
        assert_eq!(nome_da_pasta(r"C:\writechoice\escritorio\"), "escritorio");
        assert_eq!(nome_da_pasta("/home/eu/projeto"), "projeto");
        assert_eq!(nome_da_pasta("/"), "/");
    }

    #[test]
    fn nomes_repetidos_ganham_numero() {
        assert_eq!(numerar(["a", "b", "a", "a"]), vec![None, None, Some(2), Some(3)]);
    }

    #[test]
    fn arrastar_muda_a_ordem() {
        let mut v = vec![c("a"), s("1"), c("b")];
        // "a" sobre a metade da direita do "1": depois dele
        let alvo = alvo_sobre(&v, 1, true);
        assert_eq!(alvo, Alvo { antes: Some(c("b")) });
        assert!(mover(&mut v, &c("a"), &alvo));
        assert_eq!(v, vec![s("1"), c("a"), c("b")]);
        // "b" para o começo
        let alvo = alvo_sobre(&v, 0, false);
        assert!(mover(&mut v, &c("b"), &alvo));
        assert_eq!(v, vec![c("b"), s("1"), c("a")]);
        // "b" para o fim
        let alvo = alvo_sobre(&v, 2, true);
        assert!(mover(&mut v, &c("b"), &alvo));
        assert_eq!(v, vec![s("1"), c("a"), c("b")]);
        // no mesmo lugar: nada muda
        let (alvo1, alvo2) = (alvo_sobre(&v, 1, false), alvo_sobre(&v, 0, true));
        assert!(!mover(&mut v, &c("a"), &alvo1));
        assert!(!mover(&mut v, &c("a"), &alvo2));
        assert!(!mover(&mut v, &c("b"), &Alvo { antes: None }));
        assert_eq!(v, vec![s("1"), c("a"), c("b")]);
    }

    #[test]
    fn abas_escondidas_ficam_no_lugar() {
        // "x" não aparece (a sessão sumiu): mover "b" para antes de "a" não mexe nela
        let mut v = vec![c("a"), c("x"), c("b")];
        let visiveis = vec![c("a"), c("b")];
        assert!(mover(&mut v, &c("b"), &alvo_sobre(&visiveis, 0, false)));
        assert_eq!(v, vec![c("b"), c("a"), c("x")]);
    }

    #[test]
    fn id_do_arrasto_ida_e_volta() {
        for a in [c("ag1"), s("7")] {
            assert_eq!(aba_do_arrasto(&id_de_arrasto(&a)), Some(a.clone()));
        }
        // a sessão no painel tem o mesmo id da aba dela no editor
        assert_eq!(id_de_arrasto(&c("ag1")), crate::ide::id_da_conversa("ag1"));
        assert_eq!(aba_do_arrasto("arquivo:a.rs"), None);
        assert_eq!(aba_do_arrasto("conversa:"), None);
        assert_eq!(aba_do_arrasto("conversa"), None);
    }

    #[test]
    fn fechar_as_outras_as_da_direita_e_os_terminais() {
        let v = vec![c("a"), s("1"), c("b"), s("2")];
        assert_eq!(outras(&v, &c("b")), vec![c("a"), s("1"), s("2")]);
        assert_eq!(a_direita(&v, &s("1")), vec![c("b"), s("2")]);
        assert_eq!(a_direita(&v, &s("2")), Vec::<Aba>::new());
        // a que não está nas abas: nada à direita
        assert_eq!(a_direita(&v, &s("9")), Vec::<Aba>::new());
        assert_eq!(terminais(&v), vec![s("1"), s("2")]);
        assert_eq!(outras(&[s("1")], &s("1")), Vec::<Aba>::new());
    }

    #[test]
    fn nome_dado_a_aba_do_terminal() {
        assert_eq!(nome_dado("  servidor   web \n"), Some("servidor web".into()));
        assert_eq!(nome_dado("   "), None);
        assert_eq!(nome_dado(&"é".repeat(80)).map(|n| n.chars().count()), Some(NOME_MAX));
    }

    #[test]
    fn menu_do_terminal_so_com_o_que_fecha_alguma_coisa() {
        use Opcao::*;
        let sozinho = opcoes_do_terminal(TerminalNaFaixa { outras: false, a_direita: false, com_tela: true, dividido: false, ..Default::default() });
        assert_eq!(sozinho, vec![Renomear, MudarCor, MudarIcone, Sep, Dividir, Limpar, CopiarPasta, Sep, Fechar, FecharTerminais]);
        let no_meio = opcoes_do_terminal(TerminalNaFaixa { outras: true, a_direita: true, com_tela: true, dividido: false, ..Default::default() });
        assert_eq!(no_meio, vec![Renomear, MudarCor, MudarIcone, Sep, Dividir, Limpar, CopiarPasta, Sep, Fechar, FecharOutras, FecharDireita, FecharTerminais]);
        // o guardado que ainda não voltou (sem a tela): limpar e dividir ficam de fora
        let ultimo = opcoes_do_terminal(TerminalNaFaixa { outras: true, a_direita: false, com_tela: false, dividido: false, ..Default::default() });
        assert_eq!(ultimo, vec![Renomear, MudarCor, MudarIcone, Sep, CopiarPasta, Sep, Fechar, FecharOutras, FecharTerminais]);
        // a aba dividida: fechar o ativo ou o grupo todo
        let grupo = opcoes_do_terminal(TerminalNaFaixa { outras: false, a_direita: false, com_tela: true, dividido: true, ..Default::default() });
        assert_eq!(grupo, vec![Renomear, MudarCor, MudarIcone, Sep, Dividir, Limpar, CopiarPasta, Sep, Fechar, FecharGrupo, FecharTerminais]);
        // com a área dos editores aberta, "Mover para o editor"; com uma fechada, "Reabrir aba fechada"
        let tudo = opcoes_do_terminal(TerminalNaFaixa { outras: false, a_direita: false, com_tela: true, dividido: false, editor: true, reabrir: true });
        assert_eq!(tudo, vec![Renomear, MudarCor, MudarIcone, Sep, Dividir, Limpar, CopiarPasta, Sep, MoverParaEditor, Sep, Fechar, FecharTerminais, Sep, Reabrir]);
        // o guardado que ainda não voltou não vai para o editor
        let sem_tela = opcoes_do_terminal(TerminalNaFaixa { com_tela: false, editor: true, ..Default::default() });
        assert!(!sem_tela.contains(&MoverParaEditor));
    }

    #[test]
    fn menu_do_terminal_no_editor() {
        use Opcao::*;
        assert_eq!(opcoes_do_terminal_no_editor(true, false, false), vec![Renomear, MudarCor, MudarIcone, Sep, Limpar, CopiarPasta, Sep, MoverParaPainel, Sep, Fechar]);
        assert_eq!(opcoes_do_terminal_no_editor(true, true, true), vec![Renomear, MudarCor, MudarIcone, Sep, Limpar, CopiarPasta, Sep, MoverParaPainel, Sep, Fechar, FecharOutrasAbas, Sep, Reabrir]);
        // esperando o shell guardado voltar: nem limpar, nem mover
        assert_eq!(opcoes_do_terminal_no_editor(false, false, false), vec![Renomear, MudarCor, MudarIcone, Sep, CopiarPasta, Sep, Fechar]);
    }

    #[test]
    fn pilha_das_fechadas_guarda_as_ultimas_vinte() {
        let mut p: Vec<usize> = Vec::new();
        for i in 0..(MAX_FECHADAS + 5) {
            guardar_fechada(&mut p, i);
        }
        assert_eq!(p.len(), MAX_FECHADAS);
        // as mais antigas saíram; a última fechada é a primeira a voltar
        assert_eq!(p.first(), Some(&5));
        assert_eq!(p.pop(), Some(MAX_FECHADAS + 4));
        assert_eq!(p.pop(), Some(MAX_FECHADAS + 3));
    }

    fn soma(l: &[f32]) -> f32 {
        l.iter().sum()
    }

    #[test]
    fn dividir_poe_o_novo_ao_lado_do_ativo_com_metade_da_largura() {
        let mut d = Vec::new();
        dividir(&mut d, "1", "2");
        assert_eq!(d, vec![Divisao { terminais: vec!["1".into(), "2".into()], larguras: vec![0.5, 0.5], ativo: "2".into() }]);
        // dividir o primeiro de novo: o novo fica entre os dois, com metade do primeiro
        dividir(&mut d, "1", "3");
        assert_eq!(d[0].terminais, vec!["1", "3", "2"]);
        assert_eq!(d[0].larguras, vec![0.25, 0.25, 0.5]);
        assert_eq!(d[0].ativo(), "3");
        assert!((soma(&d[0].larguras) - 1.).abs() < 1e-6);
        // outro terminal fora do grupo forma outro grupo
        dividir(&mut d, "9", "10");
        assert_eq!(d.len(), 2);
        assert_eq!(cabeca_de(&d, "2"), "1");
        assert_eq!(cabeca_de(&d, "10"), "9");
        assert_eq!(cabeca_de(&d, "7"), "7");
        assert_eq!(terminais_da_aba(&d, "1"), vec!["1", "3", "2"]);
        assert_eq!(terminais_da_aba(&d, "7"), vec!["7"]);
        let abas = vec![c("a"), s("1"), s("7"), s("9")];
        assert_eq!(todos_os_terminais(&abas, &d), vec!["1", "3", "2", "7", "9", "10"]);
    }

    #[test]
    fn fechar_um_do_grupo_deixa_os_outros_e_o_ultimo_desfaz_o_grupo() {
        let mut d = Vec::new();
        dividir(&mut d, "1", "2");
        dividir(&mut d, "2", "3");
        assert_eq!(d[0].larguras, vec![0.5, 0.25, 0.25]);
        // o do meio, ativo: a largura e o ativo vão para o da esquerda
        d[0].ativo = "2".into();
        assert_eq!(tirar(&mut d, "2"), Some(Saida { nova_cabeca: None, vizinho: "1".into() }));
        assert_eq!(d[0].terminais, vec!["1", "3"]);
        assert_eq!(d[0].larguras, vec![0.75, 0.25]);
        assert_eq!(d[0].ativo(), "1");
        // o primeiro: a aba passa a ser do vizinho da direita; sobrou um, o grupo some
        assert_eq!(tirar(&mut d, "1"), Some(Saida { nova_cabeca: Some("3".into()), vizinho: "3".into() }));
        assert!(d.is_empty());
        // fora de um grupo
        assert_eq!(tirar(&mut d, "3"), None);
        // a aba muda de dono no mesmo lugar
        let mut abas = vec![c("a"), s("1"), c("b")];
        trocar_aba(&mut abas, &s("1"), s("3"));
        assert_eq!(abas, vec![c("a"), s("3"), c("b")]);
    }

    #[test]
    fn divisoria_muda_so_os_vizinhos_e_respeita_o_minimo() {
        let l = vec![0.5, 0.25, 0.25];
        // 100 px para a direita numa área de 1000: o primeiro ganha 0,1 do segundo
        let v = arrastar_divisoria(&l, 0, 100., 1000.);
        assert!((v[0] - 0.6).abs() < 1e-6 && (v[1] - 0.15).abs() < 1e-6 && v[2] == 0.25);
        // longe demais: para no mínimo de 80 px do segundo
        let v = arrastar_divisoria(&l, 0, 900., 1000.);
        assert!((v[1] - 0.08).abs() < 1e-6 && (v[0] - 0.67).abs() < 1e-6);
        let v = arrastar_divisoria(&l, 1, -900., 1000.);
        assert!((v[1] - 0.08).abs() < 1e-6 && (v[2] - 0.42).abs() < 1e-6 && v[0] == 0.5);
        // área estreita: meio a meio entre os dois, no máximo
        let v = arrastar_divisoria(&[0.5, 0.5], 0, 500., 100.);
        assert_eq!(v, vec![0.5, 0.5]);
        // divisória que não existe, área vazia: nada muda
        assert_eq!(arrastar_divisoria(&l, 2, 10., 1000.), l);
        assert_eq!(arrastar_divisoria(&l, 0, 10., 0.), l);
        assert!((soma(&arrastar_divisoria(&l, 1, 37., 640.)) - 1.).abs() < 1e-6);
    }

    #[test]
    fn grupos_guardados_so_com_a_aba_aberta_e_larguras_arrumadas() {
        let abas = vec![s("1"), c("a")];
        let d = vec![
            Divisao { terminais: vec!["1".into(), "2".into()], larguras: vec![3., 1.], ativo: "2".into() },
            // a aba fechou
            Divisao { terminais: vec!["5".into(), "6".into()], larguras: vec![0.5, 0.5], ativo: String::new() },
            // um só: não é grupo
            Divisao { terminais: vec!["1".into()], larguras: vec![1.], ativo: String::new() },
        ];
        let v = divisoes_validas(&d, &abas);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].larguras, vec![0.75, 0.25]);
        assert_eq!(normalizar(&[], 2), vec![0.5, 0.5]);
        assert_eq!(normalizar(&[f32::NAN, -1.], 2), vec![0.5, 0.5]);
        let j = serde_json::to_string(&v[0]).unwrap();
        assert_eq!(serde_json::from_str::<Divisao>(&j).unwrap(), v[0]);
    }

    fn sessao() -> EstadoSessao {
        EstadoSessao {
            lugar: Lugar::Embaixo,
            mover: true,
            claude: true,
            parado: false,
            trabalhando: false,
            modo: Some(Modo::Terminal),
            com_id: true,
            renomear: true,
            revelar: true,
            outras: true,
            confirmando: false,
            outra_ia: false,
        }
    }

    #[test]
    fn menu_da_sessao_rodando_no_terminal_do_painel() {
        use Opcao::*;
        assert_eq!(
            opcoes_da_sessao(&sessao()),
            vec![
                MoverPara(Lugar::Editor),
                MoverPara(Lugar::Janela),
                Sep,
                AbrirNaConversa { esperar: false },
                RenomearSessao,
                Sep,
                Bifurcar,
                Encerrar { confirmando: false },
                Sep,
                CopiarId,
                Revelar,
                Sep,
                FecharAba,
                FecharOutrasAbas,
            ]
        );
    }

    #[test]
    fn menu_da_sessao_muda_com_o_estado() {
        use Opcao::*;
        // parada: Continuar no lugar de Encerrar, sem troca de modo
        let v = opcoes_da_sessao(&EstadoSessao { parado: true, modo: None, ..sessao() });
        assert!(v.contains(&Continuar));
        assert!(!v.iter().any(|o| matches!(o, Encerrar { .. } | AbrirNaConversa { .. } | AbrirNoTerminal { .. })));
        // na conversa nativa, trabalhando: "Abrir no terminal" espera o turno
        let v = opcoes_da_sessao(&EstadoSessao { modo: Some(Modo::Conversa), trabalhando: true, ..sessao() });
        assert!(v.contains(&AbrirNoTerminal { esperar: true }));
        // aberta fora do app: sem troca de modo, mas Encerrar continua
        let v = opcoes_da_sessao(&EstadoSessao { modo: None, ..sessao() });
        assert!(!v.iter().any(|o| matches!(o, AbrirNaConversa { .. } | AbrirNoTerminal { .. })));
        assert!(v.contains(&Encerrar { confirmando: false }));
        // o segundo clique em Encerrar
        assert!(opcoes_da_sessao(&EstadoSessao { confirmando: true, ..sessao() }).contains(&Encerrar { confirmando: true }));
        // na aba do editor: mover para o painel ou a janela solta
        let v = opcoes_da_sessao(&EstadoSessao { lugar: Lugar::Editor, ..sessao() });
        assert_eq!(&v[..2], &[MoverPara(Lugar::Embaixo), MoverPara(Lugar::Janela)]);
        // aba única, sem id e sem a principal por perto
        let v = opcoes_da_sessao(&EstadoSessao { outras: false, com_id: false, renomear: false, revelar: false, ..sessao() });
        assert!(!v.iter().any(|o| matches!(o, FecharOutrasAbas | CopiarId | RenomearSessao | Revelar)));
        assert_eq!(v.last(), Some(&FecharAba));
        // um subagente ou o Codex: só mudar de lugar, o id e fechar
        let v = opcoes_da_sessao(&EstadoSessao { claude: false, mover: false, revelar: false, ..sessao() });
        assert_eq!(v, vec![CopiarId, Sep, FecharAba, FecharOutrasAbas]);
        // a sessão de outra IA: mudar de lugar e Encerrar (sem troca de modo, renomear, bifurcar, continuar nem id)
        let v = opcoes_da_sessao(&EstadoSessao { claude: false, outra_ia: true, com_id: false, ..sessao() });
        assert_eq!(v, vec![MoverPara(Lugar::Editor), MoverPara(Lugar::Janela), Sep, Encerrar { confirmando: false }, Sep, Revelar, Sep, FecharAba, FecharOutrasAbas]);
        let v = opcoes_da_sessao(&EstadoSessao { claude: false, outra_ia: true, com_id: false, parado: true, ..sessao() });
        assert!(!v.iter().any(|o| matches!(o, Encerrar { .. } | Continuar | Bifurcar)));
    }

    #[test]
    fn abas_guardadas_em_json() {
        let v = vec![c("x"), s("7")];
        let j = serde_json::to_string(&v).unwrap();
        assert_eq!(j, r#"[{"tipo":"claude","id":"x"},{"tipo":"shell","id":"7"}]"#);
        assert_eq!(serde_json::from_str::<Vec<Aba>>(&j).unwrap(), v);
    }

    #[test]
    fn o_que_se_guarda_de_um_terminal() {
        let g = TerminalGuardado {
            cwd: "/projeto".into(),
            conta: Some("acc".into()),
            nome: Some("servidor".into()),
            shell: Some(("/usr/bin/zsh".into(), vec!["-l".into()])),
            cor: Some(CorTerminal::Verde),
            icone: Some(IconeTerminal::Servidor),
        };
        let j = serde_json::to_value(&g).unwrap();
        assert_eq!(j, serde_json::json!({ "cwd": "/projeto", "conta": "acc", "nome": "servidor", "shell": ["/usr/bin/zsh", ["-l"]], "cor": "verde", "icone": "servidor" }));
        assert_eq!(serde_json::from_value::<TerminalGuardado>(j).unwrap(), g);
        assert_eq!(g.marca(), Marca { cor: Some(CorTerminal::Verde), icone: Some(IconeTerminal::Servidor) });
        // sem nada além da pasta, só a pasta é escrita
        let so_pasta = TerminalGuardado { cwd: "/p".into(), ..Default::default() };
        assert_eq!(serde_json::to_string(&so_pasta).unwrap(), r#"{"cwd":"/p"}"#);
        // o que esta versão não entende (uma cor nova, um shell escrito de outro jeito) vira nada, o resto fica
        let futuro: TerminalGuardado = serde_json::from_str(r#"{"cwd":"/p","nome":"x","cor":"laranja","icone":42,"shell":"zsh","outra":1}"#).unwrap();
        assert_eq!(futuro, TerminalGuardado { cwd: "/p".into(), nome: Some("x".into()), ..Default::default() });
        // todas as cores e ícones vão e voltam pelo nome
        for c in CorTerminal::TODAS {
            assert_eq!(serde_json::from_value::<CorTerminal>(serde_json::to_value(c).unwrap()).unwrap(), c);
        }
        for i in IconeTerminal::TODOS {
            assert_eq!(serde_json::from_value::<IconeTerminal>(serde_json::to_value(i).unwrap()).unwrap(), i);
            assert!(i.svg().starts_with("icons/") && i.svg().ends_with(".svg"));
        }
    }

    #[test]
    fn terminal_guardado_volta_igual_volta_novo_ou_sai() {
        use Decisao::*;
        // o shell existe: volta o mesmo (com a tela), com ou sem a preferência
        assert_eq!(decidir(true, false, true), Volta);
        assert_eq!(decidir(true, true, false), Volta);
        // a lista dos terminais ainda não veio (o app procura os guardiões): espera
        assert_eq!(decidir(false, false, true), Esperar);
        assert_eq!(decidir(false, false, false), Esperar);
        // não existe mais: um novo igual; com "Restaurar terminais ao abrir o app" desligado, a aba sai
        assert_eq!(decidir(false, true, true), Novo);
        assert_eq!(decidir(false, true, false), Sai);
    }

    #[test]
    fn terminal_novo_toma_o_lugar_do_que_nao_voltou() {
        // a aba sozinha: no mesmo lugar
        let mut abas = vec![c("a"), s("1"), s("2")];
        let mut divs = Vec::new();
        trocar_terminal(&mut abas, &mut divs, "1", "9");
        assert_eq!(abas, vec![c("a"), s("9"), s("2")]);
        // no grupo dividido: a aba (era o primeiro), a posição, a largura e o ativo
        let mut abas = vec![s("1"), s("4")];
        let mut divs = vec![Divisao { terminais: vec!["1".into(), "2".into(), "3".into()], larguras: vec![0.5, 0.3, 0.2], ativo: "1".into() }];
        trocar_terminal(&mut abas, &mut divs, "1", "8");
        trocar_terminal(&mut abas, &mut divs, "3", "9");
        assert_eq!(abas, vec![s("8"), s("4")]);
        assert_eq!(divs, vec![Divisao { terminais: vec!["8".into(), "2".into(), "9".into()], larguras: vec![0.5, 0.3, 0.2], ativo: "8".into() }]);
        // um que não está em lugar nenhum: nada muda
        trocar_terminal(&mut abas, &mut divs, "x", "y");
        assert_eq!(abas, vec![s("8"), s("4")]);
    }

    #[test]
    fn migracao_dos_terminais_guardados_da_versao_anterior() {
        use std::collections::HashMap;
        // a versão anterior guardava só os nomes (nomesTerminais); esta guarda tudo (terminais)
        let nomes: HashMap<String, String> = [("1".to_string(), "servidor".to_string()), ("velho".to_string(), "x".to_string())].into();
        let novo = TerminalGuardado { cwd: "/p".into(), cor: Some(CorTerminal::Azul), ..Default::default() };
        let terminais: HashMap<String, TerminalGuardado> = [("2".to_string(), novo.clone())].into();
        let ids = vec!["1".to_string(), "2".to_string(), "3".to_string()];
        let g = guardados_do_painel(&terminais, &nomes, &ids);
        assert_eq!(g.len(), 3, "um por aba, o de fora das abas não");
        assert_eq!(g["1"], TerminalGuardado { nome: Some("servidor".into()), ..Default::default() });
        assert_eq!(g["2"], novo);
        assert_eq!(g["3"], TerminalGuardado::default());
        // o nome dos dois lados: vale o do guardado
        let terminais: HashMap<String, TerminalGuardado> = [("1".to_string(), TerminalGuardado { nome: Some("novo".into()), ..Default::default() })].into();
        assert_eq!(guardados_do_painel(&terminais, &nomes, &ids)["1"].nome.as_deref(), Some("novo"));
    }
}
