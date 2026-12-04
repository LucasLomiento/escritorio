#!/bin/sh
# O Claude Code DE VERDADE no mundo de demonstração, falando com a API falsa (ferramentas/api-falsa.mjs) no loopback de
# um namespace de rede sem saída: sem conta, sem modelo e sem nada sair do computador. Quem chama é o Escritório
# (ESCRITORIO_CLAUDE_BIN), quando o ferramentas/demo/rodar.sh roda com CLAUDE_REAL=1. O binário é uma cópia do
# instalado, em target/teste/claude-real/claude (o /home de verdade fica escondido no namespace).
export ANTHROPIC_BASE_URL="http://127.0.0.1:${API_FALSA_PORTA:-4800}"
export ANTHROPIC_API_KEY=sk-ant-api03-falsa-0000000000000000000000000000
export DISABLE_TELEMETRY=1 DISABLE_AUTOUPDATER=1 DISABLE_ERROR_REPORTING=1 CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1
# a primeira vez da conta: sem a apresentação, a chave aceita e a pasta confiável (como quem já usa o Claude Code)
CONF="${CLAUDE_CONFIG_DIR:+$CLAUDE_CONFIG_DIR/.claude.json}"
CONF="${CONF:-$HOME/.claude.json}"
node -e '
const fs = require("fs");
const [conf, chave, cwd] = process.argv.slice(1);
let c = {};
try { c = JSON.parse(fs.readFileSync(conf, "utf8")); } catch {}
c.hasCompletedOnboarding = true;
c.theme = c.theme || "dark";
c.customApiKeyResponses = { approved: [chave.slice(-20)], rejected: [] };
c.projects = c.projects || {};
c.projects[cwd] = { ...(c.projects[cwd] || {}), hasTrustDialogAccepted: true, hasCompletedProjectOnboarding: true };
fs.writeFileSync(conf, JSON.stringify(c, null, 2));
' "$CONF" "$ANTHROPIC_API_KEY" "$PWD"
exec /mnt/repo/target/teste/claude-real/claude "$@"
