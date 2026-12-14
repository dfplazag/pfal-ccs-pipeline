# pgt:0.1 -- Rust CLI that reimplements the Galaxy text-processing steps (PROJ/rust).
# Build from the project root (the context must contain rust/):
#   docker build -f docker/pgt.Dockerfile -t pgt:0.1 .
# The image is built for the host platform (pgt is pure Rust; its output does not depend on the
# CPU architecture). The bio-tool images, by contrast, are linux/amd64-only BioContainers.
# docker/pgt.Dockerfile.dockerignore restricts the context to rust/{Cargo.toml,Cargo.lock,src}.

FROM rust:1.85-slim-bookworm AS build
WORKDIR /build
COPY rust/Cargo.toml rust/Cargo.lock ./
COPY rust/src ./src
RUN cargo build --release \
 && strip target/release/pgt \
 && ./target/release/pgt tools > /build/pgt-tools.txt

FROM debian:bookworm-slim
# procps: `ps`, used by Nextflow's task wrapper to collect metrics.
# bash, coreutils, grep, sed (base image): used by the pipeline's small helper scripts.
RUN apt-get update \
 && apt-get install -y --no-install-recommends procps \
 && rm -rf /var/lib/apt/lists/*
COPY --from=build /build/target/release/pgt /usr/local/bin/pgt
COPY --from=build /build/pgt-tools.txt /usr/local/share/pgt-tools.txt
# Byte-order sorting / C semantics for any shell helper run in this image.
ENV LC_ALL=C LANG=C
LABEL org.opencontainers.image.title="pgt" \
      org.opencontainers.image.version="0.1" \
      org.opencontainers.image.description="Galaxy text tools of the P. falciparum multi-antigen CCS amplicon workflows, reimplemented byte-for-byte (Rust)"
CMD ["pgt", "--help"]
