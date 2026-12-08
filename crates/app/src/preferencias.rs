//! As preferências da interface (as Configurações do app original), guardadas em `<dados>/preferencias.json`.

use gpui::{App, Global};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Preferencias {
    /// Cartões com o uso de 5 horas e da semana de cada conta, na barra de cima.
    pub mostrar_uso: bool,
    /// Quebra de linha automática no editor (Alt+Z).
    pub quebra_de_linha: bool,
    /// O texto das abas não salvas fica guardado ao fechar o app (e ~1,5 s depois de editar) e volta ao reabrir a sala,
    /// como o "hot exit" do VS Code (`ide/vista/nao_salvos.rs`). Desligado, fechar a janela pergunta.
    pub guardar_nao_salvos: bool,
    /// Notificação do sistema quando alguém precisa de você ou conclui e a janela está em segundo plano.
    pub notificacoes: bool,
    /// Sino quando alguém precisa de você; estalo quando uma tarefa termina.
    pub sons: bool,
    /// Volume dos sons (0 a 100).
    pub volume: u8,
    /// Idioma da interface: "auto", "pt", "en", "es" ou "fr".
    pub idioma: String,
    /// O editor externo do botão da barra da IDE: vazio (o primeiro instalado), "zed", "vscode", "cursor", "windsurf" ou "outro" (`editor_externo`).
    pub editor: String,
    /// O comando do editor "outro" (a pasta vai no fim).
    pub editor_comando: String,
    /// A preferência de antes do `lugar_conversa` (o terminal encaixado embaixo da IDE ou numa janela flutuante): vale
    /// enquanto o `lugar_conversa` estiver vazio e continua sendo gravada (uma versão antiga lê só ela).
    pub terminal_embaixo: bool,
    /// Onde as sessões do Claude abrem (`lugar_conversa::Lugar`): "editor" (uma aba na área dos editores), "embaixo"
    /// (uma aba do painel embaixo da IDE) ou "janela" (solta por cima da IDE). Vazio: o que diz o `terminal_embaixo`. Os
    /// terminais comuns ficam sempre no painel.
    pub lugar_conversa: String,
    /// O shell do terminal comum: vazio = automático; senão a chave de `sessoes::shells` ("pwsh", "gitbash", o caminho
    /// no Linux…). Um que sumiu do computador volta ao automático.
    pub shell: String,
    /// Os terminais comuns guardados com as abas (no painel e no editor) cujo shell não existe mais ao reabrir o app
    /// (reiniciou o computador, o guardião caiu) voltam como terminais novos, na mesma pasta, com o mesmo nome, shell,
    /// cor e ícone, no mesmo lugar (o "persistent sessions" do VS Code). Desligado, essas abas saem.
    pub restaurar_terminais: bool,
    /// Sessões abertas com o Remote Control do Claude Code (`--remote-control`): a conversa continua pelo app Claude no
    /// celular ou em claude.ai/code. O padrão do Novo agente, do Continuar conversa e de retomar.
    pub controle_remoto: bool,
    /// Onde as sessões do Claude abrem: "terminal" (o padrão: o Claude Code inteiro, a tela dele) ou "conversa" (a
    /// conversa nativa, desenhada pelo app, como a extensão do VS Code). Vale para as sessões abertas depois.
    pub abrir_sessoes: String,
    /// O modo de permissão das conversas novas (o `initialPermissionMode` da extensão do VS Code): vazio = o padrão do
    /// Claude Code (sem `--permission-mode`), ou "auto", "default", "acceptEdits", "plan". As conversas retomadas voltam
    /// no modo que tinham (`sessoes::memoria`).
    pub modo_inicial: String,
    /// Só no Windows: a pasta onde procurar instaladores novos (`Escritorio-<versão>-setup.exe`, ver `atualizacao`);
    /// vazia = desligado. O app não procura versões na internet.
    pub pasta_atualizacoes: String,
    /// O tema de cores (`tema::Origem`): vazio = automático (o Zed, se configurado; senão o VS Code, se instalado),
    /// "vscode" (o tema que o VS Code mostra), "vscode:<tema>" (um tema instalado no VS Code), "zed" ou "app".
    pub tema: String,
    /// O rigor da checagem de tipos do Python (o `typeCheckingMode` do pyright): vazio = segue o VS Code (o
    /// `python.analysis.typeCheckingMode` do settings.json dele; sem a chave, "off", o padrão do Pylance), ou "off",
    /// "basic", "standard", "strict".
    pub rigor_python: String,
    /// Mover arrastando na árvore da IDE pergunta antes ("Mover x para pasta?"), como o `explorer.confirmDragAndDrop`
    /// do VS Code; "Não perguntar de novo" desliga.
    pub confirmar_arrastar: bool,
    /// O logo do app (`marca::Logo`): vazio ou "campo" (o campo de beisebol, o padrão) ou "homeplate".
    pub logo: String,
    /// Como os agentes aparecem: "jogadores" (jogadores de beisebol, o boné na cor do estado e uma jogada para cada
    /// estado) ou "pessoas" (os bonecos do escritório). Outro valor (ou vazio) = jogadores.
    pub estilo_agentes: String,
    /// Na caixa da conversa nativa, o Ctrl+Enter envia e o Enter quebra a linha (como o `useCtrlEnterToSend` da extensão
    /// do VS Code). Desligado (o padrão): o Enter envia e o Shift+Enter quebra a linha; o Ctrl+Enter também envia.
    pub enviar_com_ctrl_enter: bool,
}

impl Default for Preferencias {
    fn default() -> Self {
        // os avisos ligados de saída: o sino e a notificação de "precisa de você" são o que traz você de volta
        Preferencias { mostrar_uso: false, quebra_de_linha: true, guardar_nao_salvos: true, notificacoes: true, sons: true, volume: 60, idioma: "auto".into(), editor: String::new(), editor_comando: String::new(), terminal_embaixo: true, lugar_conversa: String::new(), shell: String::new(), restaurar_terminais: true, controle_remoto: false, abrir_sessoes: "terminal".into(), modo_inicial: String::new(), pasta_atualizacoes: String::new(), tema: String::new(), rigor_python: String::new(), confirmar_arrastar: true, logo: String::new(), estilo_agentes: "jogadores".into(), enviar_com_ctrl_enter: false }
    }
}

impl Global for Preferencias {}

/// Os modos da preferência "Modo de permissão inicial" (vazio = o padrão do Claude Code; o bypass não entra).
pub const MODOS_INICIAIS: [&str; 5] = ["", "auto", "default", "acceptEdits", "plan"];

fn arquivo() -> std::path::PathBuf {
    nucleo::Config::padrao().dados.join("preferencias.json")
}

impl Preferencias {
    pub fn carregar() -> Preferencias {
        std::fs::read_to_string(arquivo()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn gravar(&self) {
        let arq = arquivo();
        if let Some(d) = arq.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let tmp = arq.with_extension("json.tmp");
        if std::fs::write(&tmp, serde_json::to_vec_pretty(self).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, &arq);
        }
    }

    /// O logo escolhido (o campo, se vazio ou desconhecido).
    pub fn logo(&self) -> crate::marca::Logo {
        crate::marca::Logo::da_chave(&self.logo)
    }

    /// As sessões novas abrem na conversa nativa (e não no terminal)?
    pub fn sessoes_na_conversa(&self) -> bool {
        self.abrir_sessoes == "conversa"
    }

    /// O modo de permissão das conversas novas, se é um dos oferecidos (senão, o padrão do Claude Code: vazio).
    pub fn modo_inicial(&self) -> &str {
        if MODOS_INICIAIS.contains(&self.modo_inicial.as_str()) { &self.modo_inicial } else { "" }
    }

    /// Onde a conversa fica (com as preferências de antes, o que dizia o `terminal_embaixo`).
    pub fn lugar(&self) -> crate::lugar_conversa::Lugar {
        crate::lugar_conversa::do_guardado(&self.lugar_conversa, self.terminal_embaixo)
    }

    /// Muda onde as sessões abrem (e a preferência de antes junto, para uma versão antiga abrir no lugar mais parecido).
    pub fn mudar_lugar(&mut self, l: crate::lugar_conversa::Lugar) {
        self.lugar_conversa = l.chave().to_string();
        self.terminal_embaixo = crate::lugar_conversa::terminal_embaixo(l);
    }

    /// Os agentes aparecem como jogadores de beisebol (e não como as pessoas do escritório)?
    pub fn jogadores(&self) -> bool {
        self.estilo_agentes != "pessoas"
    }

    pub fn global(cx: &App) -> &Preferencias {
        cx.global::<Preferencias>()
    }

    /// Muda e grava. Mudar o idioma troca o texto de todas as janelas na hora; mudar o logo, a marca e os ícones.
    pub fn mudar(cx: &mut App, f: impl FnOnce(&mut Preferencias)) {
        let mut p = cx.global::<Preferencias>().clone();
        let (idioma, logo, jogadores) = (p.idioma.clone(), p.logo(), p.jogadores());
        f(&mut p);
        p.gravar();
        let mudou_idioma = p.idioma != idioma;
        let mudou_logo = p.logo() != logo;
        let mudou_estilo = p.jogadores() != jogadores;
        cx.set_global(p);
        if mudou_idioma {
            aplicar_idioma(cx);
        }
        // o idioma troca o texto e o estilo dos agentes troca os bonecos em todas as janelas
        if mudou_idioma || mudou_estilo {
            cx.refresh_windows();
        }
        if mudou_logo {
            crate::marca::aplicar(cx);
        }
    }
}

/// Põe a interface no idioma da preferência ("auto" segue o do sistema): os textos do app (`traducao`) e os dos
/// componentes do gpui-kit (a busca no editor, as linhas recolhidas do diff).
pub fn aplicar_idioma(cx: &App) {
    let i = traducao::da_preferencia(&Preferencias::global(cx).idioma);
    traducao::definir(i);
    gpui_kit::component::set_locale(i.etiqueta());
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::lugar_conversa::Lugar;

    #[test]
    fn lugar_da_conversa_migra_do_terminal_embaixo() {
        // as preferências de uma versão anterior: só o terminalEmbaixo
        let antigas: Preferencias = serde_json::from_str(r#"{"terminalEmbaixo": false, "volume": 30}"#).unwrap();
        assert_eq!(antigas.lugar(), Lugar::Janela);
        assert_eq!(antigas.volume, 30);
        let antigas: Preferencias = serde_json::from_str(r#"{"terminalEmbaixo": true}"#).unwrap();
        assert_eq!(antigas.lugar(), Lugar::Embaixo);
        // sem nada: o painel embaixo (o padrão de sempre)
        assert_eq!(Preferencias::default().lugar(), Lugar::Embaixo);
        // mudar grava as duas chaves
        let mut p = antigas;
        p.mudar_lugar(Lugar::Editor);
        let j = serde_json::to_value(&p).unwrap();
        assert_eq!(j["lugarConversa"], "editor");
        assert_eq!(j["terminalEmbaixo"], true);
        let lida: Preferencias = serde_json::from_value(j).unwrap();
        assert_eq!(lida.lugar(), Lugar::Editor);
        p.mudar_lugar(Lugar::Janela);
        assert_eq!((p.lugar(), p.terminal_embaixo), (Lugar::Janela, false));
        // uma chave que esta versão não conhece não estraga as outras preferências
        let futura: Preferencias = serde_json::from_str(r#"{"lugarConversa": "lateral", "terminalEmbaixo": true, "volume": 10}"#).unwrap();
        assert_eq!((futura.lugar(), futura.volume), (Lugar::Embaixo, 10));
    }

    #[test]
    fn modo_inicial_padrao_do_claude_code_e_so_os_oferecidos() {
        assert_eq!(Preferencias::default().modo_inicial(), "");
        // as de uma versão anterior não têm a chave
        let antigas: Preferencias = serde_json::from_str(r#"{"shell": "pwsh"}"#).unwrap();
        assert_eq!(antigas.modo_inicial(), "");
        let auto: Preferencias = serde_json::from_str(r#"{"modoInicial": "auto"}"#).unwrap();
        assert_eq!(auto.modo_inicial(), "auto");
        assert_eq!(serde_json::to_value(&auto).unwrap()["modoInicial"], "auto");
        let bypass: Preferencias = serde_json::from_str(r#"{"modoInicial": "bypassPermissions"}"#).unwrap();
        assert_eq!(bypass.modo_inicial(), "");
    }

    #[test]
    fn estilo_dos_agentes_jogadores_por_padrao() {
        assert!(Preferencias::default().jogadores());
        // as preferências de antes não têm a chave: jogadores
        let antigas: Preferencias = serde_json::from_str(r#"{"volume": 30}"#).unwrap();
        assert!(antigas.jogadores());
        let pessoas: Preferencias = serde_json::from_str(r#"{"estiloAgentes": "pessoas"}"#).unwrap();
        assert!(!pessoas.jogadores());
        assert_eq!(serde_json::to_value(&pessoas).unwrap()["estiloAgentes"], "pessoas");
    }

    #[test]
    fn restaurar_terminais_ligado_por_padrao_e_nas_preferencias_antigas() {
        assert!(Preferencias::default().restaurar_terminais);
        // as de uma versão anterior não têm a chave: fica ligado
        let antigas: Preferencias = serde_json::from_str(r#"{"shell": "pwsh"}"#).unwrap();
        assert!(antigas.restaurar_terminais);
        let desligado: Preferencias = serde_json::from_str(r#"{"restaurarTerminais": false}"#).unwrap();
        assert!(!desligado.restaurar_terminais);
        assert_eq!(serde_json::to_value(&desligado).unwrap()["restaurarTerminais"], false);
    }

    #[test]
    fn enviar_com_enter_por_padrao_e_ctrl_enter_quando_escolhido() {
        assert!(!Preferencias::default().enviar_com_ctrl_enter);
        // as de uma versão anterior não têm a chave: o Enter envia
        let antigas: Preferencias = serde_json::from_str(r#"{"shell": "pwsh"}"#).unwrap();
        assert!(!antigas.enviar_com_ctrl_enter);
        let ctrl: Preferencias = serde_json::from_str(r#"{"enviarComCtrlEnter": true}"#).unwrap();
        assert!(ctrl.enviar_com_ctrl_enter);
        assert_eq!(serde_json::to_value(&ctrl).unwrap()["enviarComCtrlEnter"], true);
    }

    #[test]
    fn mover_arrastando_pergunta_por_padrao() {
        assert!(Preferencias::default().confirmar_arrastar);
        let antigas: Preferencias = serde_json::from_str(r#"{"shell": "pwsh"}"#).unwrap();
        assert!(antigas.confirmar_arrastar);
        let desligado: Preferencias = serde_json::from_str(r#"{"confirmarArrastar": false}"#).unwrap();
        assert!(!desligado.confirmar_arrastar);
    }
}
