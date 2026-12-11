//! Sessões de outras IAs: num terminal daqui, o programa interativo da própria IA no lugar do Claude Code (o Codex
//! CLI do ChatGPT, o `agy` do Gemini, o Codex CLI com o provedor da NVIDIA do Nemotron; quem monta o programa é o app,
//! pelo `ponte-ias`). Mesmo guardião, mesma tela e mesmo limite dos terminais do Claude; os argumentos vão numa lista
//! (sem shell) e o processo encerra só pelo PID. A IA trabalha com as aprovações e a conta dela, como se a pessoa a
//! abrisse num terminal: nada aqui passa opções que pulam aprovações ([`pula_aprovacao`]).
//!
//! Nada do Claude Code vale nelas: sem conversa nativa, transcript, retomar, bifurcar, assumir nem trocar de modo. O
//! estado (trabalhando ou pronto) vem da saída do terminal ([`Sessoes::sessoes_de_outras_ias`]).
//!
//! Guardadas em [`Config::outras_ias_guardadas`] (o tipo, a pasta e a conta): o app fechado e aberto de novo reencontra
//! o guardião (a mesma sessão, com a tela); o computador reiniciado, o guardião morreu e a sessão volta **nova**, com o
//! programa da IA aberto de novo na mesma pasta ([`Sessoes::restaurar_outras_ias`]). Não retoma a conversa de antes: o
//! `codex resume --last` não é claramente só desta pasta (pode pegar a sessão mais recente do Codex de outra), e o `agy`
//! não tem um jeito documentado.

use super::*;
use nucleo::modelo::office::SessaoDeOutraIa;
use nucleo::tipos::{OutraIa, PREFIXO_OUTRA_IA};
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;

/// Saída que chega até este tempo depois de uma tecla (ou de mudar o tamanho) é o eco dela: não conta como trabalho.
pub const ECO_MS: Ms = 500;
/// Saiu algo no terminal há menos que isto: a IA está trabalhando.
pub const TRABALHANDO_MS: Ms = 3_000;

/// O programa de uma sessão de outra IA, pronto para abrir (o app monta pelo `ponte-ias`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramaDeOutraIa {
    pub ia: OutraIa,
    /// O executável (caminho absoluto; roda direto, sem shell).
    pub programa: PathBuf,
    pub args: Vec<String>,
    /// Variáveis a mais (as do `codex.exe` do npm, por exemplo).
    pub env: Vec<(String, String)>,
}

/// O programa de cada tipo de sessão (`chatgpt`, `gemini`, `nemotron`...), ou `None` se ele não está pronto.
pub type ProgramaDeOutraIaFn = Arc<dyn Fn(&str) -> Option<ProgramaDeOutraIa> + Send + Sync>;

/// Uma opção que pula as aprovações da IA (o "yolo", o `--dangerously-*`, o `approval_policy=never`): recusada.
pub fn pula_aprovacao(arg: &str) -> bool {
    let a = arg.to_ascii_lowercase();
    a.contains("dangerously") || a.contains("yolo") || a.contains("bypass") || (a.contains("approval_policy") && a.contains("never")) || a == "--full-auto"
}

/// Uma sessão guardada no arquivo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Guardada {
    pty: String,
    ia: String,
    cwd: String,
    #[serde(default)]
    conta: String,
}

impl Sessoes {
    /// Abre uma sessão de outra IA (`ia`: o tipo, ver [`Config::programa_de_outra_ia`]) na pasta, só no terminal.
    pub fn criar_outra_ia(&self, cwd: &str, conta: Option<&str>, ia: &str, cols: Option<u16>, rows: Option<u16>) -> Result<PtyInfo, Erro> {
        let prog = self.int.cfg.programa_de_outra_ia.as_ref().and_then(|f| f(ia)).ok_or_else(|| Erro::novo(503, trf!("o programa desta IA não está pronto neste computador ({ia})", ia)))?;
        let nome = prog.ia.nome.clone();
        if !prog.programa.is_absolute() || !e_executavel(&prog.programa) {
            return Err(Erro::novo(503, trf!("o programa de {nome} não roda: {programa}", nome, programa = prog.programa.display())));
        }
        if prog.args.iter().any(|a| pula_aprovacao(a)) {
            return Err(Erro::novo(400, tr!("opção que pula as aprovações da IA: recusada")));
        }
        let (plano, _vaga) = self.planejar_pasta(cwd, conta, cols, rows)?;
        let env = self.ambiente_de_outra_ia(&prog.env);
        let spec = Spec { file: prog.programa.to_string_lossy().into_owned(), args: prog.args.clone(), cwd: plano.cwd.clone(), cols: plano.cols, rows: plano.rows, env, dir: self.int.cfg.pasta.clone(), modo: None };
        let proc = (self.int.abridor)(&spec).map_err(|e| Erro::novo(500, trf!("não consegui abrir {nome}: {e}", nome, e)))?;
        let pid = proc.pid();
        let info = PtyInfo {
            id: self.proximo_id(pid),
            pid,
            cwd: plano.cwd.clone(),
            account: plano.conta.id.clone(),
            agent_id: format!("{PREFIXO_OUTRA_IA}{}:{pid}", prog.ia.id),
            resumed: None,
            from_agent: None,
            forked_from: None,
            nativo: false,
            shell: false,
            started_at: self.agora(),
            exited_at: None,
            exit_code: None,
            outra_ia: Some(prog.ia),
        };
        self.inserir_terminal(info.clone(), proc, plano.cols, plano.rows);
        self.int.eventos.emitir(Evento::Lista);
        self.guardar_outras_ias(&self.listar_sem_guardar());
        Ok(info)
    }

    /// O ambiente do programa da IA: o do app (sem as variáveis de uma sessão do Claude Code nem as das sessões daqui),
    /// o terminal colorido e as variáveis do programa.
    fn ambiente_de_outra_ia(&self, extra: &[(String, String)]) -> BTreeMap<String, String> {
        let mut env: BTreeMap<String, String> = match &self.int.cfg.env {
            Some(e) => e.clone(),
            None => std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?))).collect(),
        };
        env.insert("TERM".into(), "xterm-256color".into());
        env.insert("COLORTERM".into(), "truecolor".into());
        for k in INHERITED_SESSION_VARS {
            env.remove(k);
        }
        env.remove(VAR_NATIVO);
        for (k, v) in extra {
            env.insert(k.clone(), v.clone());
        }
        env
    }

    /// As sessões de outras IAs vivas, para o escritório: trabalhando se saiu algo no terminal há menos de
    /// [`TRABALHANDO_MS`] (sem contar o eco das teclas).
    pub fn sessoes_de_outras_ias(&self) -> Vec<SessaoDeOutraIa> {
        let agora = self.agora();
        let l = trava(&self.int.lista);
        l.ptys
            .iter()
            .filter_map(|(_, p)| {
                let p = trava(p);
                let ia = p.info.outra_ia.clone().filter(|_| p.info.exited_at.is_none())?;
                Some(SessaoDeOutraIa {
                    agente: p.info.agent_id.clone(),
                    conta: p.info.account.clone(),
                    cwd: p.info.cwd.clone(),
                    ia,
                    inicio: p.info.started_at,
                    trabalhando: p.saida_em > 0 && agora - p.saida_em < TRABALHANDO_MS,
                })
            })
            .collect()
    }

    /// Ao abrir o app, depois do [`Sessoes::adotar`]: as sessões de outras IAs guardadas cujo guardião não existe mais
    /// (o computador reiniciou) abrem de novo, novas, na mesma pasta (`restaurar` desligado: só saem da lista). Daí em
    /// diante o arquivo acompanha as abertas. Devolve as que abriram.
    pub fn restaurar_outras_ias(&self, restaurar: bool) -> Vec<PtyInfo> {
        let guardadas: Vec<Guardada> = self.int.cfg.outras_ias_guardadas.as_ref().and_then(|a| std::fs::read(a).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let existentes: HashSet<String> = trava(&self.int.lista).ptys.iter().map(|(id, _)| id.clone()).collect();
        let contas: Vec<String> = (self.int.cfg.contas)().into_iter().map(|c| c.id).collect();
        let mut abertas = Vec::new();
        for g in guardadas.iter().filter(|g| restaurar && !existentes.contains(&g.pty) && Path::new(&g.cwd).is_dir()) {
            let conta = Some(g.conta.as_str()).filter(|c| contas.iter().any(|x| x == c));
            if let Ok(p) = self.criar_outra_ia(&g.cwd, conta, &g.ia, None, None) {
                abertas.push(p);
            }
        }
        self.int.outras_prontas.store(true, Ordering::SeqCst);
        self.guardar_outras_ias(&self.listar_sem_guardar());
        abertas
    }

    fn listar_sem_guardar(&self) -> Vec<PtyInfo> {
        trava(&self.int.lista).ptys.iter().map(|(_, p)| trava(p).info.clone()).collect()
    }

    /// Grava as sessões de outras IAs vivas (só depois de [`Sessoes::restaurar_outras_ias`], e só quando mudam).
    pub(super) fn guardar_outras_ias(&self, lista: &[PtyInfo]) {
        let Some(arquivo) = self.int.cfg.outras_ias_guardadas.as_ref() else { return };
        if !self.int.outras_prontas.load(Ordering::SeqCst) {
            return;
        }
        let vivas: Vec<Guardada> = lista
            .iter()
            .filter(|p| p.exited_at.is_none())
            .filter_map(|p| Some(Guardada { pty: p.id.clone(), ia: p.outra_ia.as_ref()?.id.clone(), cwd: p.cwd.clone(), conta: p.account.clone() }))
            .collect();
        let Ok(json) = serde_json::to_string_pretty(&vivas) else { return };
        let mut g = trava(&self.int.outras_gravadas);
        if g.as_deref() == Some(json.as_str()) {
            return;
        }
        if let Some(pasta) = arquivo.parent() {
            let _ = std::fs::create_dir_all(pasta);
        }
        let tmp = arquivo.with_extension("json.tmp");
        if std::fs::write(&tmp, &json).is_ok() && std::fs::rename(&tmp, arquivo).is_ok() {
            *g = Some(json);
        }
    }
}
