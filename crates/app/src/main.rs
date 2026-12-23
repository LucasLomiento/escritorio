//! Escritório em Rust: a barra lateral com os agentes do Claude Code, a IDE e os terminais, num app só (GPUI).

// No Windows, um programa de janela: abrir o app não abre um console junto (e os guardiões, o mesmo programa, também
// rodam sem console; o terminal deles é o pseudoconsole).
#![cfg_attr(windows, windows_subsystem = "windows")]

// os textos da interface: tr!, trf!, trn! e tm! (crates/traducao)
#[macro_use]
extern crate traducao;

mod ajuda;
mod atalhos;
#[cfg(windows)]
mod ativacao;
mod atualizacao;
mod avatar;
mod avisos;
// o ícone na bandeja (StatusNotifierItem, só no Linux)
#[cfg(target_os = "linux")]
mod bandeja;
mod colagem;
mod configuracoes;
mod ditado;
mod editor_externo;
mod fatiador;
mod conversa;
mod dica;
mod escritorio;
mod fontes;
mod gaveta;
mod historico_pasta;
mod hypr;
mod icone_emoji;
mod ide;
mod janela_conversa;
mod janela_movel;
mod janela_principal;
mod links_ui;
mod markdown;
mod menu;
mod meu_dia;
mod modelo;
mod nativo_formas;
mod nativo_paineis;
mod nativo_ui;
mod personagem;
mod plugins;
mod notificacoes;
mod ordem_lateral;
mod outras_ias;
mod novo_agente;
mod lugar_conversa;
mod marca;
mod painel;
// "Corrigir com o Claude" e "Resolver conflitos com o Claude" (o pedido que a IDE manda à conversa)
mod pedir_ao_claude;
mod panico;
mod preferencias;
mod principal;
mod selecao;
mod seletor_pasta;
mod tarefas;
mod tema;
mod tema_semantico;
mod tema_vscode;
mod terminal_externo;
mod terminal_ui;
// um Office só por pasta de dados: abrir de novo entrega o pedido ao aberto (só no Linux; no Windows, `ativacao`)
#[cfg(target_os = "linux")]
mod unica;
mod vazios;

use gpui::{px, size, AnyWindowHandle, App, AppContext, Bounds, Entity, TitlebarOptions, WindowBackgroundAppearance, WindowBounds, WindowOptions};

/// Mensagens da GPUI e do wgpu no stderr, só com `ESCRITORIO_RS_LOG` (error, warn, info, debug ou trace): para
/// entender uma janela que não desenha numa máquina diferente.
struct Registro(log::LevelFilter);

impl log::Log for Registro {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= self.0
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            eprintln!("[{} {}] {}", r.level(), r.target(), r.args());
        }
    }
    fn flush(&self) {}
}

fn ligar_registro() {
    let Ok(nivel) = std::env::var("ESCRITORIO_RS_LOG") else { return };
    // sem console próprio no Windows: aberto de um terminal, as mensagens vão para ele (se a saída de erros não foi
    // redirecionada, o que já funciona sozinho)
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn AttachConsole(processo: u32) -> i32;
        }
        const DO_PAI: u32 = u32::MAX;
        // SAFETY: só liga este processo ao console de quem o abriu, se houver um; sem console, não faz nada.
        unsafe { AttachConsole(DO_PAI) };
    }
    let filtro = nivel.trim().parse().unwrap_or(log::LevelFilter::Warn);
    if log::set_boxed_logger(Box::new(Registro(filtro))).is_ok() {
        log::set_max_level(filtro);
    }
}

fn main() {
    // O atualizador testa o binário novo antes de trocar a instalação. Sem janela nem dados do usuário.
    if std::env::args_os().nth(1).is_some_and(|a| a == "--version") {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return;
    }
    // um panic vira registro em <dados>/panico.txt (no Windows, um panic no wndproc da GPUI fecha o app sem mensagem)
    panico::instalar();
    // o PATH de agora: o app que se atualiza sozinho herda o ambiente da versão de antes (pelo instalador), que pode ser
    // de dias atrás; as pastas novas do PATH do usuário (o npm com o Claude Code, o git) entram no fim
    #[cfg(windows)]
    // SAFETY: o começo do main, antes de qualquer thread (a GPUI, o guardião, o registro ainda não começaram)
    unsafe {
        std::env::set_var("PATH", sessoes::ambiente::path_atual());
    }
    // o modo guardião (o processo que segura um terminal vivo) vem antes de tudo: antes de qualquer thread ou da GPUI
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    // o idioma das Configurações já vale para o guardião (que o guarda até a sessão acabar) e para o que vem antes da janela
    traducao::definir(traducao::da_preferencia(&preferencias::Preferencias::carregar().idioma));
    if args.get(1).is_some_and(|a| a == "guardiao") {
        sessoes::guardiao::rodar(&args[2..]);
    }
    // aberto pelo clique numa notificação (`escritorio-rs://agente/…`): com o app já aberto, entrega o clique a ele e
    // sai (sem segunda janela); senão, este processo vira o app e seleciona o agente
    #[cfg(windows)]
    let ativado = ativacao::da_linha_de_comando(&args);
    ligar_registro();
    // com um Office já aberto (na bandeja, com a janela fechada, por exemplo), ele mostra a janela e este sai
    #[cfg(target_os = "linux")]
    let dono = match unica::comecar(&unica::base(&nucleo::Config::padrao().dados)) {
        unica::Inicio::Entregue => return,
        unica::Inicio::Dono(d) => Some(d),
        unica::Inicio::Sem => None,
    };
    #[cfg(windows)]
    {
        if let Some(url) = &ativado {
            if ativacao::entregar_ao_aberto(url) {
                return;
            }
            // aberto pelo Windows, a pasta atual seria a dele: a pessoal, como no atalho do instalador
            let _ = std::env::set_current_dir(nucleo::caminhos::casa());
        }
        ativacao::ouvir();
        if let Some(c) = ativado.as_deref().and_then(notificacoes::ler_ativacao) {
            notificacoes::clicou(c);
        }
    }
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        terminal::registrar_teclas(cx);
        // os atalhos de teclado (os trocados em Configurações > Atalhos de teclado, de <dados>/atalhos.json)
        atalhos::iniciar(cx);
        // as teclas do painel da busca no arquivo (F3, Alt+C, Alt+W, Alt+R, Alt+L, Ctrl+Alt+Enter, Alt+Enter)
        ide::vista::localizar::ligar_teclas(cx);
        fontes::carregar(cx);
        let preferencias = preferencias::Preferencias::carregar();
        // os nomes das IAs cadastradas, para os cartões, a atividade e as permissões (o núcleo não lê as Configurações)
        nucleo::conversa::definir_nomes_das_ias(preferencias.outras_ias.nomes_das_ias());
        cx.set_global(preferencias);
        // o idioma da interface (o do app e o dos componentes do gpui-kit), antes de abrir qualquer janela
        preferencias::aplicar_idioma(cx);
        tema::carregar(cx);
        // trocar o tema no VS Code (ou no Zed) troca aqui
        tema::vigiar(cx);
        // no Windows, o AppUserModelID (o toast das notificações precisa dele); antes de abrir a janela
        notificacoes::iniciar(cx);
        // os servidores de linguagem da IDE (abrem quando um arquivo da linguagem abre)
        ide::iniciar_linguagens(cx);
        // GitHub ou, no Windows, a pasta de instaladores escolhida nas Configurações.
        principal::atualizacao_ui::iniciar(cx);
        let escritorio = escritorio::Escritorio::novo(cx);
        abrir_principal(escritorio.clone(), cx).expect("abrir a janela");
        // o clique nas notificações e os avisos com a janela fechada
        janela_principal::ligar(&escritorio, cx);
        #[cfg(target_os = "linux")]
        bandeja::ligar(escritorio, dono, cx);
        #[cfg(not(target_os = "linux"))]
        let _ = escritorio;
    });
}

/// A janela principal (na abertura do app e de novo, pela bandeja ou pelo clique numa notificação, se ela foi fechada).
pub(crate) fn abrir_principal(escritorio: Entity<escritorio::Escritorio>, cx: &mut App) -> Option<AnyWindowHandle> {
    let tamanho = size(px(1600.), px(1000.));
    let opcoes = WindowOptions {
        // no Windows abre maximizada (a tela toda, com a barra de tarefas; restaurada, volta a 1600x1000 no meio); no
        // Linux, do tamanho de sempre (num gerenciador lado a lado, maximizar cobre os vizinhos); nos testes, sem
        // maximizar (a janela de teste da GPUI não sabe)
        window_bounds: Some(if cfg!(windows) && !cfg!(test) { WindowBounds::Maximized(Bounds::centered(None, tamanho, cx)) } else { WindowBounds::Windowed(Bounds::centered(None, tamanho, cx)) }),
        titlebar: Some(TitlebarOptions { title: Some("Office".into()), ..Default::default() }),
        window_background: WindowBackgroundAppearance::Transparent,
        app_id: Some("escritorio-rs".into()),
        ..Default::default()
    };
    gpui_kit::open_window(opcoes, cx, move |window, cx| {
        // o logo no ícone da janela
        marca::icone_da_janela(window);
        cx.new(|cx| principal::Principal::novo(escritorio, window, cx))
    })
    .ok()
    .map(|(janela, _)| janela)
}
