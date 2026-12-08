//! "Clonar repositório…" com o mouse e o teclado de verdade, de um repositório bare local em `target/teste` (sem rede):
//! o nome da pasta tirado do endereço, a pasta escolhida no seletor (fingido) e guardada para a próxima vez, o aviso da
//! pasta ocupada, o erro legível do repositório que não existe, o clone que vira projeto fixo e o clone dentro de um
//! projeto vazio. O `interface.json` (e o `clonar.json` ao lado) vão para uma pasta só deste teste.

use super::testes_arrasto::{janela, snapshot};
use super::*;
use crate::ide::git;
use crate::ide::testes_arrasto::{caixa, redesenhar};
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};
use std::path::{Path, PathBuf};

fn clicar(vcx: &mut VisualTestContext, seletor: &str) {
    let p = caixa(vcx, seletor.into()).center();
    vcx.simulate_mouse_move(p, None, Modifiers::none());
    vcx.simulate_click(p, Modifiers::none());
    redesenhar(vcx);
}

fn clique_direito(vcx: &mut VisualTestContext, seletor: &str) {
    let p = caixa(vcx, seletor.into()).center();
    vcx.simulate_mouse_move(p, None, Modifiers::none());
    vcx.simulate_mouse_down(p, MouseButton::Right, Modifiers::none());
    vcx.simulate_mouse_up(p, MouseButton::Right, Modifiers::none());
    redesenhar(vcx);
}

fn tem(vcx: &mut VisualTestContext, seletor: &str) -> bool {
    let s: &'static str = Box::leak(seletor.to_string().into_boxed_str());
    vcx.debug_bounds(s).is_some()
}

fn g(dir: &Path, args: &[&str]) {
    let o = git::comando().args(args).current_dir(dir).env("GIT_TERMINAL_PROMPT", "0").output().unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
}

fn pasta(nome: &str) -> PathBuf {
    let d = git::pasta_de_testes().join("git-clonar-ui").join(format!("{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// O "servidor": um repositório bare com um commit.
fn servidor(base: &Path) -> PathBuf {
    let fonte = base.join("fonte");
    std::fs::create_dir_all(&fonte).unwrap();
    g(&fonte, &["init", "-q", "-b", "main"]);
    for (k, v) in [("user.name", "Teste"), ("user.email", "teste@exemplo.invalid"), ("commit.gpgsign", "false"), ("core.hooksPath", "sem-hooks")] {
        g(&fonte, &["config", "--local", k, v]);
    }
    std::fs::write(fonte.join("leia.txt"), "oi\n").unwrap();
    g(&fonte, &["add", "-A"]);
    g(&fonte, &["commit", "-q", "-m", "Início"]);
    g(base, &["clone", "-q", "--bare", "fonte", "projeto.git"]);
    base.join("projeto.git")
}

fn valor(p: &Entity<Principal>, vcx: &mut VisualTestContext, f: impl Fn(&clonar::Clonar) -> Entity<InputState>) -> Option<String> {
    p.read_with(vcx, |p, cx| p.clonar.as_ref().map(|c| f(c).read(cx).value().to_string()))
}

#[gpui::test]
fn clonar_um_repositorio_local(cx: &mut TestAppContext) {
    let base = pasta("clonar");
    let srv = servidor(&base);
    let copias = base.join("copias");
    let outras = base.join("outras");
    std::fs::create_dir_all(&outras).unwrap();
    let raiz = base.join("sala");
    std::fs::create_dir_all(&raiz).unwrap();
    let (p, vcx) = janela(cx, snapshot(&raiz, &["ag1"]), Lugar::Embaixo);
    let dados = tempfile::tempdir().unwrap();
    // a última pasta usada começa na pasta deste teste (nunca na pasta pessoal de quem roda os testes)
    std::fs::write(dados.path().join("clonar.json"), serde_json::json!({ "pasta": copias.to_string_lossy() }).to_string()).unwrap();
    p.update(vcx, |p, cx| {
        p.arquivo_interface = dados.path().join("interface.json");
        p.vazios.clear();
        p.recolhidas.clear();
        cx.notify();
    });
    redesenhar(vcx);

    // o "+" da barra lateral: Clonar repositório…
    clicar(vcx, "adicionar-sala");
    clicar(vcx, "menu:Clonar repositório…");
    assert!(tem(vcx, "clonar"));
    assert_eq!(valor(&p, vcx, |c| c.pasta.clone()), Some(copias.to_string_lossy().to_string()));
    // o endereço sugere o nome da pasta; o botão Clonar fica parado até ter os dois
    assert!(!p.read_with(vcx, |p, cx| p.pode_clonar(cx)));
    vcx.simulate_input(&srv.to_string_lossy());
    redesenhar(vcx);
    assert_eq!(valor(&p, vcx, |c| c.nome.clone()), Some("projeto".into()));
    // a pasta escolhida no seletor do sistema
    clicar(vcx, "clonar-escolher");
    assert!(vcx.did_prompt_for_paths());
    let o2 = outras.clone();
    vcx.simulate_path_prompt_response(move |o| {
        assert!(o.directories && !o.files && !o.multiple);
        Some(vec![o2.clone()])
    });
    redesenhar(vcx);
    assert_eq!(valor(&p, vcx, |c| c.pasta.clone()), Some(outras.to_string_lossy().to_string()));
    assert!(p.read_with(vcx, |p, cx| p.pode_clonar(cx)));
    clicar(vcx, "clonar-sim");
    redesenhar(vcx);
    let destino = outras.join("projeto");
    assert!(destino.join(".git").is_dir() && destino.join("leia.txt").is_file());
    assert!(p.read_with(vcx, |p, _| p.clonar.is_none()), "a caixa fecha");
    assert_eq!(p.read_with(vcx, |p, _| p.fixadas_no_teste.clone()), [destino.to_string_lossy().to_string()]);
    // a pasta fica guardada para a próxima vez
    let guardado: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dados.path().join("clonar.json")).unwrap()).unwrap();
    assert_eq!(guardado["pasta"], serde_json::json!(outras.to_string_lossy()));

    // de novo: a pasta é a última; o mesmo nome já existe e não está vazio, o aviso aparece e o botão para
    clicar(vcx, "adicionar-sala");
    clicar(vcx, "menu:Clonar repositório…");
    assert_eq!(valor(&p, vcx, |c| c.pasta.clone()), Some(outras.to_string_lossy().to_string()));
    vcx.simulate_input(&srv.to_string_lossy());
    redesenhar(vcx);
    assert!(tem(vcx, "clonar-destino"));
    assert!(!p.read_with(vcx, |p, cx| p.pode_clonar(cx)));
    clicar(vcx, "clonar-sim");
    assert_eq!(p.read_with(vcx, |p, _| p.fixadas_no_teste.len()), 1, "nada roda com a pasta ocupada");
    // Esc fecha
    vcx.simulate_keystrokes("escape");
    redesenhar(vcx);
    assert!(p.read_with(vcx, |p, _| p.clonar.is_none()));
    // o repositório que não existe: o erro legível, e nada fica no disco
    clicar(vcx, "adicionar-sala");
    clicar(vcx, "menu:Clonar repositório…");
    vcx.simulate_input(&base.join("nao-existe.git").to_string_lossy());
    redesenhar(vcx);
    assert_eq!(valor(&p, vcx, |c| c.nome.clone()), Some("nao-existe".into()));
    clicar(vcx, "clonar-sim");
    redesenhar(vcx);
    let erro = p.read_with(vcx, |p, _| p.clonar.as_ref().and_then(|c| c.erro.clone()));
    assert!(erro.as_ref().is_some_and(|(t, _)| t.starts_with("Repositório não encontrado")), "{erro:?}");
    assert!(!outras.join("nao-existe").exists());
    clicar(vcx, "clonar-cancelar");
    assert!(p.read_with(vcx, |p, _| p.clonar.is_none()), "parado, o botão fecha");

    // no menu de um projeto vazio: o clone entra nele
    let id = p.update(vcx, |p, cx| {
        let id = crate::vazios::criar(&mut p.vazios, "Clientes", 1).expect("criado");
        cx.notify();
        id
    });
    redesenhar(vcx);
    clique_direito(vcx, &format!("vazio:{id}"));
    clicar(vcx, "menu:Clonar repositório aqui…");
    vcx.simulate_input(&srv.to_string_lossy());
    redesenhar(vcx);
    // o nome mudado à mão fica, mesmo com o endereço mudando
    let nome = p.read_with(vcx, |p, _| p.clonar.as_ref().map(|c| c.nome.clone())).unwrap();
    vcx.update(|w, cx| nome.update(cx, |c, cx| c.set_value("cliente-a", w, cx)));
    redesenhar(vcx);
    vcx.simulate_input("/");
    redesenhar(vcx);
    assert_eq!(valor(&p, vcx, |c| c.nome.clone()), Some("cliente-a".into()));
    clicar(vcx, "clonar-sim");
    redesenhar(vcx);
    let dentro = outras.join("cliente-a");
    assert!(dentro.join("leia.txt").is_file());
    let id_sala = nucleo::modelo::salas::normalize_cwd(&dentro.to_string_lossy());
    assert!(p.read_with(vcx, |p, _| p.vazios.iter().any(|v| v.id == id && v.salas.contains(&id_sala))), "o clone entrou no projeto vazio");
}
