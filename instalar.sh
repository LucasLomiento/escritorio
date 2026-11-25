#!/bin/bash
# Instala o Escritório neste computador (Linux; testado no Arch e derivados, como o CachyOS e o Omarchy).
#
#   ./instalar.sh                 confere o que falta, compila e configura (pergunta antes do serviço e dos plugins)
#   ./instalar.sh --sim           responde "sim" a tudo
#   ./instalar.sh --sem-servico   não instala o serviço do sistema (o app sobe o servidor quando abre)
#   ./instalar.sh --sem-plugins   não instala os plugins do Escritório no Claude Code
#   ./instalar.sh --sem-compilar  só configura (já compilado)
#
# Nunca roda sudo: se faltar pacote do sistema, mostra o comando e para. Não sobrescreve o que já existe em
# ~/.escritorio (os scripts de subida são seus para editar).
set -euo pipefail

RAIZ="$(cd "$(dirname "$(readlink -f "$0")")" && pwd)"
DADOS="$HOME/.escritorio"
SIM=0 SERVICO=1 PLUGINS=1 COMPILAR=1
for a in "$@"; do
  case "$a" in
    --sim) SIM=1 ;;
    --sem-servico) SERVICO=0 ;;
    --sem-plugins) PLUGINS=0 ;;
    --sem-compilar) COMPILAR=0 ;;
    -h|--help) sed -n '2,12p' "$0"; exit 0 ;;
    *) echo "opção desconhecida: $a" >&2; exit 2 ;;
  esac
done

ok()    { printf '  \033[32m✓\033[0m %s\n' "$*"; }
aviso() { printf '  \033[33m!\033[0m %s\n' "$*"; }
passo() { printf '\n\033[1m%s\033[0m\n' "$*"; }
pergunta() {
  [ "$SIM" = 1 ] && return 0
  local r; read -r -p "  $1 [S/n] " r </dev/tty || r=s
  [[ -z "$r" || "$r" =~ ^[sSyY] ]]
}

# ---------------------------------------------------------------- 1. o que precisa estar instalado
passo "1. Conferindo o que precisa estar instalado"
faltam=()
if command -v node >/dev/null 2>&1; then
  v="$(node -p 'process.versions.node')"
  if node -e 'const [a,b]=process.versions.node.split(".").map(Number);process.exit(a>22||(a===22&&b>=12)?0:1)'; then ok "Node $v"
  else aviso "Node $v é antigo (precisa do 22.12 ou mais novo)"; faltam+=(nodejs); fi
else faltam+=(nodejs); fi
command -v npm >/dev/null 2>&1 && ok "npm" || faltam+=(npm)
if command -v electron43 >/dev/null 2>&1; then ok "Electron 43"
elif command -v electron >/dev/null 2>&1; then aviso "sem o electron43; vou usar o electron do sistema ($(electron --version 2>/dev/null || echo '?'))"
else faltam+=(electron43); fi
for c in make g++ python3; do command -v "$c" >/dev/null 2>&1 || { faltam+=(base-devel python); break; }; done
[ ${#faltam[@]} -eq 0 ] || {
  echo
  aviso "Falta instalar: ${faltam[*]}"
  echo "    No Arch/CachyOS:  sudo pacman -S --needed $(printf '%s\n' "${faltam[@]}" | sort -u | tr '\n' ' ')"
  echo "    Depois rode ./instalar.sh de novo."
  exit 1
}
if command -v claude >/dev/null 2>&1; then ok "Claude Code ($(claude --version 2>/dev/null | head -1))"
else aviso "Claude Code não encontrado: o app abre, mas o terminal interativo fica desligado (https://claude.com/claude-code)"; fi

# ---------------------------------------------------------------- 2. compilar
if [ "$COMPILAR" = 1 ]; then
  passo "2. Compilando (pode levar alguns minutos)"
  cd "$RAIZ"
  npm install --no-fund --no-audit
  # o npm não roda os scripts de instalação destes dois: o binário do esbuild e o módulo nativo do terminal
  (cd node_modules/esbuild && node install.js)
  (cd node_modules/node-pty && npx --yes node-gyp rebuild >/dev/null)
  npm run build
  ok "compilado"
fi

# ---------------------------------------------------------------- 3. scripts de subida (~/.escritorio)
passo "3. Scripts de subida em $DADOS"
mkdir -p "$DADOS"
if [ -e "$DADOS/servidor.sh" ]; then ok "servidor.sh já existe (mantido)"
else
  cat > "$DADOS/servidor.sh" <<EOS
#!/bin/bash
# Sobe o servidor do Escritório ($RAIZ). Edite à vontade: contas do Claude (ESCRITORIO_CLAUDE_DIRS), idioma
# (ESCRITORIO_LANG), cores do terminal (ESCRITORIO_TERMINAL_TEMA=kitty|alacritty|ghostty|foot|konsole). Ver o README.
cd "$RAIZ" || exit 1
export ESCRITORIO_PTY=1 ESCRITORIO_LANG=pt
# o log guarda as últimas subidas (uma queda não apaga o motivo dela)
LOG="\$HOME/.escritorio/servidor.log"
[ -f "\$LOG" ] && [ "\$(stat -c %s "\$LOG")" -gt 2000000 ] && mv -f "\$LOG" "\$LOG.1"
printf '\n===== %s: subindo =====\n' "\$(date '+%F %T')" >> "\$LOG"
exec node dist/server/index.js >> "\$LOG" 2>&1
EOS
  chmod +x "$DADOS/servidor.sh"
  ok "servidor.sh criado (contas do Claude achadas sozinhas, terminal interativo ligado)"
fi
if [ -e "$DADOS/iniciar.sh" ]; then ok "iniciar.sh já existe (mantido)"
else
  cat > "$DADOS/iniciar.sh" <<'EOS'
#!/bin/bash
# Garante o servidor do Escritório no ar (o app chama isto quando não acha o servidor). Com o serviço instalado,
# pede ao systemd; sem ele, sobe direto.
if systemctl --user cat escritorio.service >/dev/null 2>&1; then
  exec systemctl --user start escritorio.service
fi
exec "$HOME/.escritorio/servidor.sh"
EOS
  chmod +x "$DADOS/iniciar.sh"
  ok "iniciar.sh criado"
fi

# ---------------------------------------------------------------- 4. atalho no menu de apps
passo "4. Atalho no menu de apps"
mkdir -p "$HOME/.local/share/applications"
cat > "$HOME/.local/share/applications/escritorio.desktop" <<EOS
[Desktop Entry]
Type=Application
Name=Escritório
Comment=Agentes do Claude Code e os projetos deles
Exec=$RAIZ/bin/escritorio
Icon=$RAIZ/client/public/assets/brand/icon-512.png
Terminal=false
Categories=Development;
StartupWMClass=escritorio
EOS
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$HOME/.local/share/applications" || true
ok "Escritório no menu de apps"

# ---------------------------------------------------------------- 5. serviço do sistema
passo "5. Serviço do sistema (sobe no login e volta sozinho se cair)"
if [ "$SERVICO" = 1 ] && command -v systemctl >/dev/null 2>&1 && pergunta "Instalar o serviço escritorio.service?"; then
  mkdir -p "$HOME/.config/systemd/user"
  cp "$RAIZ/app/escritorio.service" "$HOME/.config/systemd/user/escritorio.service"
  systemctl --user daemon-reload
  systemctl --user enable --now escritorio.service >/dev/null 2>&1 && ok "serviço ligado" || aviso "não consegui ligar o serviço (veja: systemctl --user status escritorio)"
else
  aviso "sem o serviço: o app sobe o servidor quando abre"
fi

# ---------------------------------------------------------------- 6. plugins no Claude Code
passo "6. Plugins do Escritório no Claude Code"
if [ "$PLUGINS" = 1 ] && command -v claude >/dev/null 2>&1 && pergunta "Instalar os plugins (responder pedidos e mandar mensagens pelo app)?"; then
  (cd "$RAIZ" && npm run --silent mod:install) && ok "plugins instalados" || aviso "não deu para instalar os plugins (npm run mod:install mostra o motivo)"
else
  aviso "sem os plugins: dá para instalar depois com npm run mod:install"
fi

passo "Pronto. Abra o Escritório pelo menu de apps (ou $RAIZ/bin/escritorio)."
