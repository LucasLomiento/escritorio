# Ambiente de compilação do pacote: Ubuntu 22.04 (glibc 2.35), para o binário rodar no Ubuntu 22.04+, Debian 12+, Fedora 36+.
FROM ubuntu:22.04
RUN export DEBIAN_FRONTEND=noninteractive && apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates curl build-essential pkg-config cmake git python3 \
      libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libwayland-dev libfontconfig1-dev libfreetype6-dev libvulkan-dev \
    && rm -rf /var/lib/apt/lists/*
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo PATH=/opt/cargo/bin:$PATH
ARG RUST=stable
RUN curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain "$RUST" \
    && chmod -R a+rwX /opt/cargo /opt/rustup
