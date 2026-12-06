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
    /// Terminal encaixado embaixo da IDE, com uma aba por terminal (como o VS Code); desligado, janela flutuante.
    pub terminal_embaixo: bool,
    /// O shell do terminal comum: vazio = automático; senão a chave de `sessoes::shells` ("pwsh", "gitbash", o caminho
    /// no Linux…). Um que sumiu do computador volta ao automático.
    pub shell: String,
    /// Sessões abertas com o Remote Control do Claude Code (`--remote-control`): a conversa continua pelo app Claude no
    /// celular ou em claude.ai/code. O padrão do Novo agente, do Continuar conversa e de retomar.
    pub controle_remoto: bool,
    /// Onde as sessões do Claude abrem: "terminal" (o padrão: o Claude Code inteiro, a tela dele) ou "conversa" (a
    /// conversa nativa, desenhada pelo app, como a extensão do VS Code). Vale para as sessões abertas depois.
    pub abrir_sessoes: String,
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
}

impl Default for Preferencias {
    fn default() -> Self {
        // os avisos ligados de saída: o sino e a notificação de "precisa de você" são o que traz você de volta
        Preferencias { mostrar_uso: false, quebra_de_linha: true, guardar_nao_salvos: true, notificacoes: true, sons: true, volume: 60, idioma: "auto".into(), editor: String::new(), editor_comando: String::new(), terminal_embaixo: true, shell: String::new(), controle_remoto: false, abrir_sessoes: "terminal".into(), pasta_atualizacoes: String::new(), tema: String::new(), rigor_python: String::new() }
    }
}

impl Global for Preferencias {}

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

    /// As sessões novas abrem na conversa nativa (e não no terminal)?
    pub fn sessoes_na_conversa(&self) -> bool {
        self.abrir_sessoes == "conversa"
    }

    pub fn global(cx: &App) -> &Preferencias {
        cx.global::<Preferencias>()
    }

    /// Muda e grava. Mudar o idioma troca o texto de todas as janelas na hora.
    pub fn mudar(cx: &mut App, f: impl FnOnce(&mut Preferencias)) {
        let mut p = cx.global::<Preferencias>().clone();
        let idioma = p.idioma.clone();
        f(&mut p);
        p.gravar();
        let mudou_idioma = p.idioma != idioma;
        cx.set_global(p);
        if mudou_idioma {
            aplicar_idioma(cx);
            cx.refresh_windows();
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
