//! As sessões de outras IAs no gerente, com processos falsos: o programa, os argumentos, o ambiente e a pasta de cada
//! tipo, o que o Claude Code tem e elas não, o "trabalhando" pela saída do terminal, e o guardar e restaurar.

use super::*;
use crate::gerente::{ProgramaDeOutraIa, outras_ias::pula_aprovacao};
use nucleo::tipos::OutraIa;

fn ia(id: &str) -> OutraIa {
    let (nome, cor) = match id {
        "chatgpt" => ("ChatGPT", "#10a37f"),
        "gemini" => ("Gemini", "#4285f4"),
        _ => ("Nemotron", "#76b900"),
    };
    OutraIa { id: id.into(), nome: nome.into(), cor: cor.into() }
}

/// Os programas de mentira (o executável do teste no lugar do codex e do agy: os processos são falsos, nada roda).
fn programas(id: &str) -> Option<ProgramaDeOutraIa> {
    let args: Vec<String> = match id {
        "chatgpt" | "gemini" => Vec::new(),
        "nemotron" => ["-c", "model_provider=nvidia", "-c", "model_providers.nvidia.env_key=NVIDIA_API_KEY", "-m", "nvidia/modelo"].map(String::from).to_vec(),
        _ => return None,
    };
    let env = if id == "gemini" { Vec::new() } else { vec![("CODEX_MANAGED_BY_NPM".to_string(), "1".to_string())] };
    Some(ProgramaDeOutraIa { ia: ia(id), programa: executavel(), args, env })
}

fn banco_ias(guardar: bool, com: impl FnOnce(&mut Config)) -> Banco {
    banco(|c| {
        c.programa_de_outra_ia = Some(Arc::new(programas));
        if let Some(e) = c.env.as_mut() {
            // a chave de mentira, só no ambiente do teste (nada do ambiente de verdade)
            e.insert("NVIDIA_API_KEY".into(), "chave-de-teste".into());
            e.insert("CLAUDE_CODE_SESSION_ID".into(), "x".into());
        }
        if guardar {
            c.outras_ias_guardadas = Some(c.pasta.parent().unwrap().join("dados").join("sessoes-de-outras-ias.json"));
        }
        com(c);
    })
}

fn arquivo(b: &Banco) -> PathBuf {
    b.tmp.path().join("dados").join("sessoes-de-outras-ias.json")
}

#[test]
fn cada_ia_abre_o_programa_dela_na_pasta_so_no_terminal() {
    let b = banco_ias(false, |_| {});
    for (i, tipo) in ["chatgpt", "gemini", "nemotron"].into_iter().enumerate() {
        let info = b.sessoes.criar_outra_ia(&b.cwd(), None, tipo, Some(120), Some(40)).unwrap();
        let s = b.spec(i);
        let p = programas(tipo).unwrap();
        assert_eq!(s.file, p.programa.to_string_lossy());
        assert_eq!(s.args, p.args);
        assert_eq!((s.cwd.as_str(), s.cols, s.rows, s.modo.as_deref()), (b.cwd().as_str(), 120, 40, None));
        // o ambiente: sem as variáveis de uma sessão do Claude Code nem a da conversa nativa; o terminal colorido; a
        // chave (de mentira) passa como está, para o Codex ler
        assert!(!s.env.contains_key("CLAUDECODE") && !s.env.contains_key("CLAUDE_CODE_SESSION_ID") && !s.env.contains_key(VAR_NATIVO));
        assert_eq!(s.env.get("TERM").map(String::as_str), Some("xterm-256color"));
        assert_eq!(s.env.get("NVIDIA_API_KEY").map(String::as_str), Some("chave-de-teste"));
        assert_eq!(s.env.contains_key("CODEX_MANAGED_BY_NPM"), tipo != "gemini");
        assert!(!s.env.contains_key("CLAUDE_CONFIG_DIR"));
        assert!(s.args.iter().all(|a| !pula_aprovacao(a)));
        assert_eq!(info.outra_ia, Some(ia(tipo)));
        assert_eq!(info.agent_id, format!("outra-ia:{tipo}:{}", info.pid));
        assert!(nucleo::tipos::e_de_outra_ia(&info.agent_id));
        assert!(!info.nativo && !info.shell);
        // a tela é a de um terminal
        assert!(b.sessoes.assinar(&info.id).is_ok());
    }
}

#[test]
fn abre_sem_o_claude_code_e_recusa_o_que_nao_esta_pronto_ou_pula_aprovacoes() {
    let b = banco_ias(false, |c| c.claude_bin = PathBuf::from("/nao/existe/claude"));
    assert!(b.sessoes.criar_outra_ia(&b.cwd(), None, "chatgpt", None, None).is_ok());
    assert_eq!(b.sessoes.criar_outra_ia(&b.cwd(), None, "outra", None, None).unwrap_err().status, 503);
    assert_eq!(b.sessoes.criar_outra_ia("relativa", None, "chatgpt", None, None).unwrap_err().status, 400);
    let b = banco_ias(false, |c| {
        c.programa_de_outra_ia = Some(Arc::new(|_: &str| Some(ProgramaDeOutraIa { ia: ia("chatgpt"), programa: PathBuf::from("codex"), args: vec![], env: vec![] })));
    });
    assert_eq!(b.sessoes.criar_outra_ia(&b.cwd(), None, "chatgpt", None, None).unwrap_err().status, 503);
    for proibida in ["--dangerously-bypass-approvals-and-sandbox", "--yolo", "approval_policy=never"] {
        let b = banco_ias(false, |c| {
            c.programa_de_outra_ia = Some(Arc::new(move |_: &str| Some(ProgramaDeOutraIa { ia: ia("chatgpt"), programa: executavel(), args: vec!["-c".into(), proibida.into()], env: vec![] })));
        });
        assert_eq!(b.sessoes.criar_outra_ia(&b.cwd(), None, "chatgpt", None, None).unwrap_err().status, 400, "{proibida}");
        assert!(b.specs.lock().unwrap().is_empty());
    }
}

#[test]
fn o_que_e_do_claude_code_nao_vale_e_encerrar_e_pelo_pid() {
    let b = banco_ias(false, |_| {});
    let info = b.sessoes.criar_outra_ia(&b.cwd(), None, "gemini", None, None).unwrap();
    // trocar para a conversa nativa: não
    assert_eq!(b.sessoes.trocar_modo(&info.id, Abrir::default()).unwrap_err().status, 409);
    // o escritório conhece o agente dela, sem conversa do Claude: retomar e bifurcar não abrem nada
    b.agentes.lock().unwrap().insert(info.agent_id.clone(), AgenteRef { id: info.agent_id.clone(), principal: true, conta: "acc".into(), session_id: info.agent_id.clone(), cwd: Some(b.cwd()), pai: None });
    assert!(b.sessoes.retomar(&info.agent_id, Abrir::default()).is_err());
    assert!(b.sessoes.bifurcar(&info.agent_id, Abrir::default()).is_err());
    assert_eq!(b.specs.lock().unwrap().len(), 1);
    // as teclas vão para o terminal
    b.sessoes.entrada(&info.id, "oi\r").unwrap();
    assert_eq!(b.proc(0).escrito.lock().unwrap().as_slice(), ["oi\r"]);
    // encerrar: o processo dele (pelo PID, no guardião)
    b.sessoes.encerrar_agente(&info.agent_id).unwrap();
    assert!(b.proc(0).morto.load(Ordering::SeqCst));
    assert!(esperar(2_000, || b.sessoes.listar()[0].exited_at.is_some()));
    assert!(b.sessoes.sessoes_de_outras_ias().is_empty());
}

#[test]
fn trabalhando_pela_saida_do_terminal_sem_contar_o_eco() {
    let b = banco_ias(false, |_| {});
    let info = b.sessoes.criar_outra_ia(&b.cwd(), Some("acc"), "chatgpt", None, None).unwrap();
    let estado = || b.sessoes.sessoes_de_outras_ias()[0].trabalhando;
    let v = &b.sessoes.sessoes_de_outras_ias()[0];
    assert_eq!((v.agente.as_str(), v.conta.as_str(), v.cwd.as_str(), v.ia.id.as_str()), (info.agent_id.as_str(), "acc", b.cwd().as_str(), "chatgpt"));
    assert!(!estado());
    b.relogio.fetch_add(10_000, Ordering::SeqCst);
    b.proc(0).bruto("pensando…");
    assert!(estado());
    b.relogio.fetch_add(2_000, Ordering::SeqCst);
    assert!(estado());
    b.relogio.fetch_add(1_500, Ordering::SeqCst);
    assert!(!estado());
    // a tecla e o eco dela logo depois: continua pronto
    b.sessoes.entrada(&info.id, "a").unwrap();
    b.relogio.fetch_add(100, Ordering::SeqCst);
    b.proc(0).bruto("a");
    assert!(!estado());
    // mudar o tamanho redesenha a tela: também não
    b.relogio.fetch_add(10_000, Ordering::SeqCst);
    b.sessoes.redimensionar(&info.id, 90, 30).unwrap();
    b.proc(0).bruto("\x1b[2J tela");
    assert!(!estado());
    // a resposta, depois do eco
    b.relogio.fetch_add(800, Ordering::SeqCst);
    b.proc(0).bruto("resposta");
    assert!(estado());
}

#[test]
fn guardadas_voltam_novas_depois_de_reiniciar_e_o_tipo_vai_com_o_guardiao() {
    let b = banco_ias(true, |_| {});
    // antes do restaurar: nada é gravado (a lista ainda não tem as que vão voltar)
    let info = b.sessoes.criar_outra_ia(&b.cwd(), Some("acc"), "nemotron", None, None).unwrap();
    assert!(!arquivo(&b).exists());
    assert!(b.sessoes.restaurar_outras_ias(true).is_empty());
    let gravado: Value = serde_json::from_slice(&std::fs::read(arquivo(&b)).unwrap()).unwrap();
    assert_eq!(gravado, json!([{ "pty": info.id, "ia": "nemotron", "cwd": b.cwd(), "conta": "acc" }]));
    // o tipo vai com o terminal para o guardião (volta igual quando o app reabre e o guardião ainda roda)
    let ida: PtyInfo = serde_json::from_value(serde_json::to_value(&info).unwrap()).unwrap();
    assert_eq!(ida, info);
    assert_eq!(serde_json::to_value(&info).unwrap()["outraIa"], json!({"id": "nemotron", "nome": "Nemotron", "cor": "#76b900"}));
    // o app fecha (o guardião fica): o arquivo continua como estava
    b.sessoes.soltar();
    assert!(b.sessoes.listar().is_empty());
    assert_eq!(serde_json::from_slice::<Value>(&std::fs::read(arquivo(&b)).unwrap()).unwrap(), gravado);

    // o app abre de novo com o guardião vivo: a mesma sessão, nada abre
    let b2 = banco_ias(true, |c| c.pasta = b.tmp.path().join("g"));
    std::fs::create_dir_all(b2.tmp.path().join("dados")).unwrap();
    let gravado2 = json!([{ "pty": info.id, "ia": "nemotron", "cwd": b.cwd(), "conta": "acc" }]);
    std::fs::write(arquivo(&b2), gravado2.to_string()).unwrap();
    let proc = Falso::novo(info.pid, None);
    assert_eq!(b2.sessoes.adotar_processos(vec![(info.clone(), proc as Arc<dyn Processo>, 100, 30)]), 1);
    assert!(b2.sessoes.restaurar_outras_ias(true).is_empty());
    assert!(b2.specs.lock().unwrap().is_empty());
    assert_eq!(b2.sessoes.sessoes_de_outras_ias()[0].ia, ia("nemotron"));

    // o computador reiniciou (nenhum guardião): volta nova, na mesma pasta, com o mesmo tipo
    let b3 = banco_ias(true, |_| {});
    std::fs::create_dir_all(b3.tmp.path().join("dados")).unwrap();
    std::fs::write(arquivo(&b3), json!([{ "pty": "p9-1", "ia": "nemotron", "cwd": b3.cwd(), "conta": "acc" }, { "pty": "p9-2", "ia": "chatgpt", "cwd": "/nao/existe", "conta": "acc" }]).to_string()).unwrap();
    let voltaram = b3.sessoes.restaurar_outras_ias(true);
    assert_eq!(voltaram.len(), 1);
    assert_eq!(voltaram[0].outra_ia, Some(ia("nemotron")));
    assert_eq!(b3.spec(0).args, programas("nemotron").unwrap().args);
    let regravado: Value = serde_json::from_slice(&std::fs::read(arquivo(&b3)).unwrap()).unwrap();
    assert_eq!(regravado, json!([{ "pty": voltaram[0].id, "ia": "nemotron", "cwd": b3.cwd(), "conta": "acc" }]));
    // a sessão acaba (a pessoa sai da IA): sai do arquivo
    b3.proc(0).sair(0);
    b3.sessoes.listar();
    assert_eq!(serde_json::from_slice::<Value>(&std::fs::read(arquivo(&b3)).unwrap()).unwrap(), json!([]));

    // "Restaurar terminais ao abrir o app" desligado: não abre, e a lista esvazia
    let b4 = banco_ias(true, |_| {});
    std::fs::create_dir_all(b4.tmp.path().join("dados")).unwrap();
    std::fs::write(arquivo(&b4), json!([{ "pty": "p9-1", "ia": "chatgpt", "cwd": b4.cwd(), "conta": "acc" }]).to_string()).unwrap();
    assert!(b4.sessoes.restaurar_outras_ias(false).is_empty());
    assert!(b4.specs.lock().unwrap().is_empty());
    assert_eq!(serde_json::from_slice::<Value>(&std::fs::read(arquivo(&b4)).unwrap()).unwrap(), json!([]));
}
