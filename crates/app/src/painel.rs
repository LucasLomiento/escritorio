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
    Limpar,
    CopiarPasta,
    Fechar,
    FecharOutras,
    FecharDireita,
    FecharTerminais,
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
    /// Ele está vivo aqui (com a tela: dá para limpar).
    pub com_tela: bool,
}

/// O menu da aba de um terminal comum: Renomear…, Limpar terminal, Copiar caminho da pasta e os de fechar (só os que
/// fecham alguma coisa).
pub fn opcoes_do_terminal(t: TerminalNaFaixa) -> Vec<Opcao> {
    use Opcao::*;
    let mut v = vec![Renomear, Sep];
    if t.com_tela {
        v.push(Limpar);
    }
    v.extend([CopiarPasta, Sep, Fechar]);
    if t.outras {
        v.push(FecharOutras);
    }
    if t.a_direita {
        v.push(FecharDireita);
    }
    v.push(FecharTerminais);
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
        let sozinho = opcoes_do_terminal(TerminalNaFaixa { outras: false, a_direita: false, com_tela: true });
        assert_eq!(sozinho, vec![Renomear, Sep, Limpar, CopiarPasta, Sep, Fechar, FecharTerminais]);
        let no_meio = opcoes_do_terminal(TerminalNaFaixa { outras: true, a_direita: true, com_tela: true });
        assert_eq!(no_meio, vec![Renomear, Sep, Limpar, CopiarPasta, Sep, Fechar, FecharOutras, FecharDireita, FecharTerminais]);
        // o guardado que ainda não voltou (sem a tela): limpar fica de fora
        let ultimo = opcoes_do_terminal(TerminalNaFaixa { outras: true, a_direita: false, com_tela: false });
        assert_eq!(ultimo, vec![Renomear, Sep, CopiarPasta, Sep, Fechar, FecharOutras, FecharTerminais]);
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
    }

    #[test]
    fn abas_guardadas_em_json() {
        let v = vec![c("x"), s("7")];
        let j = serde_json::to_string(&v).unwrap();
        assert_eq!(j, r#"[{"tipo":"claude","id":"x"},{"tipo":"shell","id":"7"}]"#);
        assert_eq!(serde_json::from_str::<Vec<Aba>>(&j).unwrap(), v);
    }
}
