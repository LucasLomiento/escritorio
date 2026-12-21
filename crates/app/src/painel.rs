//! O terminal encaixado embaixo da IDE (como o painel do VS Code): as abas das sessões do Claude e dos terminais comuns
//! abertos nele, qual fica
//! à vista depois de fechar uma e a altura do painel. Só a lógica: quem desenha é a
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

/// As abas guardadas no `interface.json`: uma de um tipo desconhecido fica de fora, sem estragar as outras.
pub fn abas_guardadas(v: &serde_json::Value) -> Vec<Aba> {
    v.as_array().map(|l| l.iter().filter_map(|a| serde_json::from_value(a.clone()).ok()).collect()).unwrap_or_default()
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

/// O id da aba no arrasto (`crate::ide::ArrastoAba`, o mesmo das abas do editor): `conversa:<agente>`, como a aba da
/// sessão no editor (arrastada para lá, vira uma).
/// O terminal comum é `shell:<pty>` (só muda de ordem no painel: a área dos editores não o recebe).
pub fn id_de_arrasto(a: &Aba) -> String {
    match a {
        Aba::Claude(id) => crate::ide::id_da_conversa(id),
        Aba::Shell(id) => format!("shell:{id}"),
    }
}

/// A aba de volta pelo id do arrasto.
pub fn aba_do_arrasto(id: &str) -> Option<Aba> {
    if let Some(s) = id.strip_prefix("shell:") {
        return Some(Aba::Shell(s.to_string()));
    }
    crate::ide::agente_do_id(id).map(|a| Aba::Claude(a.to_string()))
}

/// O nome da aba de um terminal comum: a última parte da pasta em que ele abriu.
pub fn nome_da_pasta(cwd: &str) -> String {
    let p = cwd.trim_end_matches(['/', '\\']);
    p.rsplit(['/', '\\']).next().filter(|n| !n.is_empty()).unwrap_or(p).to_string()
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

/// Uma opção do menu do botão direito na aba de uma sessão do Claude (no painel ou no editor). `Sep` é o separador. Quem
/// monta o menu dá o texto e a ação de cada uma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opcao {
    Sep,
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
pub(crate) fn sem_sobras(v: Vec<Opcao>) -> Vec<Opcao> {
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

    #[test]
    fn abrir_de_novo_nao_repete_a_aba() {
        let mut v = vec![c("a")];
        abrir(&mut v, c("b"));
        abrir(&mut v, c("a"));
        assert_eq!(v, vec![c("a"), c("b")]);
    }

    #[test]
    fn fechar_a_atual_passa_para_a_da_direita_e_na_ponta_para_a_da_esquerda() {
        let v = vec![c("a"), c("1"), c("b")];
        assert_eq!(depois_de_fechar(&v, &c("1"), Some(&c("1"))), Some(c("b")));
        assert_eq!(depois_de_fechar(&v, &c("b"), Some(&c("b"))), Some(c("1")));
        assert_eq!(depois_de_fechar(&v, &c("a"), Some(&c("a"))), Some(c("1")));
        // fechar outra mantém a atual
        assert_eq!(depois_de_fechar(&v, &c("a"), Some(&c("b"))), Some(c("b")));
        // sem atual, a vizinha da fechada
        assert_eq!(depois_de_fechar(&v, &c("a"), None), Some(c("1")));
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
    fn abas_escondidas_ficam_no_lugar() {
        // "x" não aparece (a sessão sumiu): mover "b" para antes de "a" não mexe nela
        let mut v = vec![c("a"), c("x"), c("b")];
        let visiveis = vec![c("a"), c("b")];
        assert!(mover(&mut v, &c("b"), &alvo_sobre(&visiveis, 0, false)));
        assert_eq!(v, vec![c("b"), c("a"), c("x")]);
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

    #[test]
    fn nomes_repetidos_ganham_numero() {
        assert_eq!(numerar(["a", "b", "a", "a"]), vec![None, None, Some(2), Some(3)]);
    }

    #[test]
    fn arrastar_muda_a_ordem() {
        let mut v = vec![c("a"), c("1"), c("b")];
        // "a" sobre a metade da direita do "1": depois dele
        let alvo = alvo_sobre(&v, 1, true);
        assert_eq!(alvo, Alvo { antes: Some(c("b")) });
        assert!(mover(&mut v, &c("a"), &alvo));
        assert_eq!(v, vec![c("1"), c("a"), c("b")]);
        // "b" para o começo
        let alvo = alvo_sobre(&v, 0, false);
        assert!(mover(&mut v, &c("b"), &alvo));
        assert_eq!(v, vec![c("b"), c("1"), c("a")]);
        // no mesmo lugar: nada muda
        assert!(!mover(&mut v, &c("a"), &Alvo { antes: None }));
        assert_eq!(v, vec![c("b"), c("1"), c("a")]);
    }

    #[test]
    fn id_do_arrasto_ida_e_volta() {
        assert_eq!(aba_do_arrasto(&id_de_arrasto(&c("ag1"))), Some(c("ag1")));
        // a sessão no painel tem o mesmo id da aba dela no editor
        assert_eq!(id_de_arrasto(&c("ag1")), crate::ide::id_da_conversa("ag1"));
        assert_eq!(aba_do_arrasto("arquivo:a.rs"), None);
        assert_eq!(aba_do_arrasto("conversa:"), None);
        // o terminal comum só muda de ordem no painel (a área dos editores não reconhece o id dele)
        assert_eq!(aba_do_arrasto("shell:7"), Some(Aba::Shell("7".into())));
        assert_eq!(crate::ide::agente_do_id("shell:7"), None);
    }

    #[test]
    fn fechar_as_outras() {
        let v = vec![c("a"), c("1"), c("b"), c("2")];
        assert_eq!(outras(&v, &c("b")), vec![c("a"), c("1"), c("2")]);
        assert_eq!(outras(&[c("1")], &c("1")), Vec::<Aba>::new());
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
    fn abas_guardadas_em_json_com_os_terminais_comuns() {
        let v = vec![c("x"), Aba::Shell("7".into()), c("y")];
        let j = serde_json::to_string(&v).unwrap();
        assert_eq!(j, r#"[{"tipo":"claude","id":"x"},{"tipo":"shell","id":"7"},{"tipo":"claude","id":"y"}]"#);
        assert_eq!(abas_guardadas(&serde_json::from_str(&j).unwrap()), v);
        // um tipo desconhecido sai; as outras ficam
        let outras: serde_json::Value = serde_json::from_str(r#"[{"tipo":"claude","id":"x"},{"tipo":"outra","id":"9"},{"tipo":"claude","id":"y"}]"#).unwrap();
        assert_eq!(abas_guardadas(&outras), vec![c("x"), c("y")]);
        assert!(abas_guardadas(&serde_json::json!({})).is_empty());
    }

    #[test]
    fn o_terminal_comum_vai_e_volta_pelo_arrasto_e_tem_o_nome_da_pasta() {
        let s = Aba::Shell("p7".into());
        assert_eq!(aba_do_arrasto(&id_de_arrasto(&s)), Some(s));
        assert_eq!(nome_da_pasta("C:\\proj\\meu-app\\"), "meu-app");
        assert_eq!(nome_da_pasta("/home/x/site"), "site");
    }
}
